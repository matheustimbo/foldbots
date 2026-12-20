//! The client: one WebSocket for RPC, plain HTTP for the environment, uploads, and downloads.

use std::fmt;
use std::marker::PhantomData;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_tungstenite::tungstenite;
use url::Url;

use crate::error::{Result, T3Error, decode_detail};
use crate::ids::AttachmentId;
use crate::model::{Attachment, AttachmentKind, EnvironmentDescriptor};
use crate::rpc::{AssetResource, CreateAssetUrl, CreateUploadUrl, Disposition, Rpc, StreamRpc};
use crate::secret::{SessionToken, SignedPath, WsTicket};
use crate::transport::{CallError, StreamItems, Transport};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

/// Where a T3 Code server listens, such as `http://127.0.0.1:41234`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(Url);

impl Endpoint {
    /// Only `http://` for now: the adapter carries no TLS stack yet.
    pub fn parse(text: &str) -> Result<Self> {
        let url = Url::parse(text).map_err(|error| T3Error::Http {
            context: "endpoint",
            detail: error.to_string(),
        })?;
        if url.scheme() != "http" || url.host().is_none() {
            return Err(T3Error::Http {
                context: "endpoint",
                detail: "an endpoint is an http:// URL with a host".into(),
            });
        }
        Ok(Self(url))
    }

    pub fn url(&self) -> &Url {
        &self.0
    }

    /// A path on this server. A path that leads to another origin is refused.
    fn join(&self, path: &str, context: &'static str) -> Result<Url> {
        let url = self.0.join(path).map_err(|error| T3Error::Http {
            context,
            detail: error.to_string(),
        })?;
        if url.origin() != self.0.origin() {
            return Err(T3Error::Http {
                context,
                detail: "the server sent a path to another origin".into(),
            });
        }
        Ok(url)
    }

    fn socket(&self, ticket: &WsTicket) -> Result<Url> {
        let mut url = self.join("/ws", "websocket")?;
        url.set_scheme("ws").map_err(|()| T3Error::Http {
            context: "websocket",
            detail: "cannot make a ws:// URL from the endpoint".into(),
        })?;
        url.query_pairs_mut()
            .append_pair("orchestrationProtocol", "2")
            .append_pair("clientSurface", "web")
            .append_pair("wsTicket", ticket.expose());
        Ok(url)
    }
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|error| http_error("client", error))
}

fn http_error(context: &'static str, error: reqwest::Error) -> T3Error {
    T3Error::Http {
        context,
        detail: error.without_url().to_string(),
    }
}

fn expect_success(context: &'static str, status: StatusCode) -> Result<()> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(T3Error::Auth {
            status: status.as_u16(),
        }),
        status if status.is_success() => Ok(()),
        status => Err(T3Error::Http {
            context,
            detail: format!("status {status}"),
        }),
    }
}

fn decode<T: DeserializeOwned>(tag: &'static str, value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| T3Error::Decode {
        tag,
        detail: decode_detail::<T>(&error),
    })
}

fn decode_body<T: DeserializeOwned>(tag: &'static str, body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|error| T3Error::Decode {
        tag,
        detail: decode_detail::<T>(&error),
    })
}

/// Reads the environment descriptor. It needs no session.
pub async fn environment(endpoint: &Endpoint) -> Result<EnvironmentDescriptor> {
    const CONTEXT: &str = "environment";
    let url = endpoint.join("/.well-known/t3/environment", CONTEXT)?;
    let response = http_client()?
        .get(url)
        .timeout(DEFAULT_TIMEOUT)
        .send()
        .await
        .map_err(|error| http_error(CONTEXT, error))?;
    expect_success(CONTEXT, response.status())?;
    let body = response
        .bytes()
        .await
        .map_err(|error| http_error(CONTEXT, error))?;
    decode_body(CONTEXT, &body)
}

/// A connection to one T3 Code server. Cloning shares the connection.
#[derive(Clone)]
pub struct T3Client {
    endpoint: Endpoint,
    http: reqwest::Client,
    transport: Transport,
    timeout: Duration,
}

impl fmt::Debug for T3Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("T3Client")
            .field("endpoint", &self.endpoint.0.as_str())
            .finish_non_exhaustive()
    }
}

impl T3Client {
    /// Trades the session token for a WebSocket ticket and opens the socket.
    pub async fn connect(endpoint: &Endpoint, token: &SessionToken) -> Result<Self> {
        const CONTEXT: &str = "websocket ticket";
        #[derive(Deserialize)]
        struct TicketAnswer {
            ticket: WsTicket,
        }

        let http = http_client()?;
        let response = http
            .post(endpoint.join("/api/auth/websocket-ticket/rpc", CONTEXT)?)
            .bearer_auth(token.expose())
            .timeout(DEFAULT_TIMEOUT)
            .send()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        expect_success(CONTEXT, response.status())?;
        let body = response
            .bytes()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        let TicketAnswer { ticket } = decode_body(CONTEXT, &body)?;

        let (socket, _) = tokio_tungstenite::connect_async(endpoint.socket(&ticket)?.as_str())
            .await
            .map_err(socket_error)?;
        Ok(Self {
            endpoint: endpoint.clone(),
            http,
            transport: Transport::spawn(socket),
            timeout: DEFAULT_TIMEOUT,
        })
    }

    /// How long a call may wait for its answer. Twenty seconds by default.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub async fn call<R: Rpc>(&self, request: R) -> Result<R::Response> {
        let payload = payload(&request);
        let answer = tokio::time::timeout(self.timeout, self.transport.unary(R::TAG, payload))
            .await
            .map_err(|_| T3Error::Timeout { tag: R::TAG })?
            .map_err(|error| call_error(R::TAG, error))?;
        decode(R::TAG, answer)
    }

    /// Opens a stream and waits for its first item, so a refusal fails here and not on `next`.
    pub async fn subscribe<R: StreamRpc>(&self, request: R) -> Result<Subscription<R::Item>> {
        let mut items = self.transport.stream(R::TAG, payload(&request));
        let first = tokio::time::timeout(self.timeout, items.recv())
            .await
            .map_err(|_| T3Error::Timeout { tag: R::TAG })?
            .transpose()
            .map_err(|error| call_error(R::TAG, error))?;
        Ok(Subscription {
            tag: R::TAG,
            first,
            ended: false,
            items,
            item: PhantomData,
        })
    }

    /// Uploads a file the way T3 Code's own clients do. The answer goes on a message's
    /// `attachments`. T3 Code gives the stored file a new id.
    pub async fn upload_attachment(
        &self,
        name: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> Result<Attachment> {
        const CONTEXT: &str = "attachment upload";
        let size_bytes = bytes.len() as u64;
        let upload = self
            .call(CreateUploadUrl {
                kind: AttachmentKind::File,
                name: name.into(),
                mime_type: mime_type.into(),
                size_bytes,
            })
            .await?;
        let response = self
            .http
            .post(self.signed(&upload.relative_url, CONTEXT)?)
            .header(CONTENT_TYPE, mime_type)
            .body(bytes)
            .timeout(self.timeout)
            .send()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        expect_success(CONTEXT, response.status())?;
        Ok(Attachment {
            kind: AttachmentKind::File,
            id: upload.attachment_id,
            name: name.into(),
            mime_type: mime_type.into(),
            size_bytes,
        })
    }

    /// Downloads a stored attachment by the id its message carries.
    pub async fn download_asset(&self, attachment_id: &AttachmentId) -> Result<Vec<u8>> {
        const CONTEXT: &str = "asset download";
        let asset = self
            .call(CreateAssetUrl {
                resource: AssetResource::Attachment {
                    attachment_id: attachment_id.clone(),
                    disposition: Disposition::Attachment,
                },
            })
            .await?;
        let response = self
            .http
            .get(self.signed(&asset.relative_url, CONTEXT)?)
            .timeout(self.timeout)
            .send()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        expect_success(CONTEXT, response.status())?;
        let body = response
            .bytes()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        Ok(body.to_vec())
    }

    fn signed(&self, path: &SignedPath, context: &'static str) -> Result<Url> {
        self.endpoint.join(path.expose(), context)
    }
}

fn payload<T: serde::Serialize>(request: &T) -> Value {
    serde_json::to_value(request).expect("RPC payload types always serialize")
}

fn call_error(tag: &'static str, error: CallError) -> T3Error {
    match error {
        CallError::Disconnected => T3Error::Disconnected,
        CallError::Failure(cause) => T3Error::Rejected { tag, cause },
    }
}

/// Describes a failed WebSocket handshake without the URL, which holds the ticket.
fn socket_error(error: tungstenite::Error) -> T3Error {
    match error {
        tungstenite::Error::Http(response) => match response.status().as_u16() {
            status @ (401 | 403) => T3Error::Auth { status },
            status => T3Error::Http {
                context: "websocket",
                detail: format!("status {status}"),
            },
        },
        tungstenite::Error::Io(error) => T3Error::Http {
            context: "websocket",
            detail: error.kind().to_string(),
        },
        _ => T3Error::Http {
            context: "websocket",
            detail: "handshake failed".into(),
        },
    }
}

/// The items of one stream call, in order. After `Disconnected` or a rejection it ends.
pub struct Subscription<T> {
    tag: &'static str,
    first: Option<Value>,
    ended: bool,
    items: StreamItems,
    item: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned> Subscription<T> {
    pub async fn next(&mut self) -> Option<Result<T>> {
        if self.ended {
            return None;
        }
        let next = match self.first.take() {
            Some(value) => Ok(value),
            None => self.items.recv().await?,
        };
        Some(match next {
            Ok(value) => decode(self.tag, value),
            Err(error) => {
                self.ended = true;
                Err(call_error(self.tag, error))
            }
        })
    }
}

impl<T> fmt::Debug for Subscription<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription")
            .field("tag", &self.tag)
            .field("ended", &self.ended)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that encodes the ticket answer twice sends a JSON string that holds the ticket.
    #[test]
    fn a_double_encoded_ticket_answer_fails_without_the_ticket() {
        #[derive(Debug, Deserialize)]
        struct TicketAnswer {
            #[allow(dead_code)]
            ticket: WsTicket,
        }
        let body = br#""{\"ticket\":\"tic-real-secret-123\"}""#;
        let error = decode_body::<TicketAnswer>("websocket ticket", body).err();
        let shown = format!(
            "{error:?} {}",
            error.as_ref().map(ToString::to_string).unwrap_or_default()
        );
        assert!(matches!(error, Some(T3Error::Decode { .. })), "{shown}");
        assert!(!shown.contains("tic-real-secret-123"), "{shown}");
    }
}
