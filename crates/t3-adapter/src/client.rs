//! The client: one WebSocket for RPC, plain HTTP for the environment, uploads, and downloads. What the
//! calls need of it is a [`Connection`], which the central service has to the node's gate instead
//! ([`crate::gate`]).

use std::collections::VecDeque;
use std::fmt;
use std::marker::PhantomData;
use std::time::Duration;

use broker::Slot;

use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_tungstenite::tungstenite;
use url::Url;

use crate::error::{Result, T3Error, decode_detail};
use crate::ids::AttachmentId;
use crate::model::{Attachment, AttachmentKind, EnvironmentDescriptor, ListedProject};
use crate::rpc::{AssetResource, CreateAssetUrl, CreateUploadUrl, Disposition, Rpc, StreamRpc};
use crate::secret::{SessionToken, SignedPath, WsTicket};
use crate::transport::{CallError, Stream, Transport};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

/// The most the adapter reads of a small JSON answer, such as a ticket or the environment.
const SMALL_ANSWER_LIMIT: usize = 64 * 1024;

/// The most the adapter reads of a list of all projects.
const LIST_LIMIT: usize = 16 * 1024 * 1024;

/// Where a T3 Code server listens, such as `http://127.0.0.1:41234`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(Url);

impl Endpoint {
    /// Only `http://` for now: the adapter carries no TLS stack yet. An endpoint carries no user
    /// name or password: the session token is the only credential.
    pub fn parse(text: &str) -> Result<Self> {
        let invalid = |reason| T3Error::InvalidInput {
            what: "endpoint",
            reason,
        };
        let url = Url::parse(text).map_err(|_| invalid("not a URL"))?;
        if url.scheme() != "http" || url.host().is_none() {
            return Err(invalid("an endpoint is an http:// URL with a host"));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(invalid("an endpoint carries no user name or password"));
        }
        Ok(Self(url))
    }

    pub fn url(&self) -> &Url {
        &self.0
    }

    /// A fixed path of the API on this server.
    fn api(&self, path: &'static str) -> Url {
        let mut url = self.0.clone();
        url.set_path(path);
        url.set_query(None);
        url.set_fragment(None);
        url
    }

    /// The URL of a signed path T3 Code sent. It must be a path on this server: one leading `/`,
    /// not `//` or `/\`, which a URL parser reads as another host. The joined URL must also
    /// stay on this origin with no user name, since the parser drops tabs and newlines first,
    /// and must not resolve to the root, as `/a/..` does.
    fn signed(&self, path: &SignedPath, context: &'static str) -> Result<Url> {
        let path = path.expose();
        let server_relative =
            path.starts_with('/') && !path.starts_with("//") && !path.starts_with("/\\");
        server_relative
            .then(|| self.0.join(path).ok())
            .flatten()
            .filter(|url| {
                url.origin() == self.0.origin()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.path() != "/"
            })
            .ok_or(T3Error::ForeignPath { context })
    }

    fn socket(&self, ticket: &WsTicket) -> Result<Url> {
        let mut url = self.api("/ws");
        url.set_scheme("ws").map_err(|()| T3Error::InvalidInput {
            what: "endpoint",
            reason: "cannot make a ws:// URL from it",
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
    if error.is_timeout() {
        return T3Error::Timeout { tag: context };
    }
    T3Error::Connection {
        context,
        detail: error.without_url().to_string(),
    }
}

/// For a request that carries the session token: 401 and 403 mean T3 Code refused the session.
fn expect_session_accepted(context: &'static str, status: StatusCode) -> Result<()> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(T3Error::Auth {
            status: status.as_u16(),
        }),
        status => expect_success(context, status),
    }
}

/// For any other request, such as a signed URL, whose refusal says nothing about the session.
fn expect_success(context: &'static str, status: StatusCode) -> Result<()> {
    if status.is_success() {
        Ok(())
    } else {
        Err(T3Error::Status {
            context,
            status: status.as_u16(),
        })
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

/// Reads a small JSON answer, and fails once it grows past `SMALL_ANSWER_LIMIT`.
async fn read_small(context: &'static str, response: reqwest::Response) -> Result<Vec<u8>> {
    read_within(context, response, SMALL_ANSWER_LIMIT).await
}

async fn read_within(
    context: &'static str,
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>> {
    let too_large = || T3Error::Decode {
        tag: context,
        detail: format!("the answer is larger than {limit} bytes"),
    };
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| http_error(context, error))?
    {
        if body.len() + chunk.len() > limit {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Reads the environment descriptor. It needs no session.
pub async fn environment(endpoint: &Endpoint) -> Result<EnvironmentDescriptor> {
    const CONTEXT: &str = "environment";
    let response = http_client()?
        .get(endpoint.api("/.well-known/t3/environment"))
        .timeout(DEFAULT_TIMEOUT)
        .send()
        .await
        .map_err(|error| http_error(CONTEXT, error))?;
    expect_success(CONTEXT, response.status())?;
    decode_body(CONTEXT, &read_small(CONTEXT, response).await?)
}

/// Every project of the server, those deleted too.
pub async fn projects(endpoint: &Endpoint, token: &SessionToken) -> Result<Vec<ListedProject>> {
    #[derive(Deserialize)]
    struct Snapshot {
        projects: Vec<ListedProject>,
    }
    const CONTEXT: &str = "projects";
    let listed: Snapshot = ask(endpoint, token, CONTEXT, "/api/projects", LIST_LIMIT).await?;
    Ok(listed.projects)
}

/// A JSON answer to a request that carries the session token.
async fn ask<T: DeserializeOwned>(
    endpoint: &Endpoint,
    token: &SessionToken,
    context: &'static str,
    path: &'static str,
    limit: usize,
) -> Result<T> {
    let response = http_client()?
        .get(endpoint.api(path))
        .bearer_auth(token.expose())
        .timeout(DEFAULT_TIMEOUT)
        .send()
        .await
        .map_err(|error| http_error(context, error))?;
    expect_session_accepted(context, response.status())?;
    decode_body(context, &read_within(context, response, limit).await?)
}

/// A socket that takes T3 Code's calls: T3 Code's own, or the node's gate. Cloning shares it.
#[derive(Clone)]
pub(crate) struct Connection {
    pub(crate) transport: Transport,
    timeout: Duration,
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection").finish_non_exhaustive()
    }
}

impl Connection {
    pub(crate) fn new(transport: Transport, timeout: Duration) -> Self {
        Self { transport, timeout }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.transport.is_open()
    }

    pub(crate) async fn call<R: Rpc>(&self, request: R) -> Result<R::Response> {
        self.call_holding(request, Slot::untracked()).await
    }

    async fn call_holding<R: Rpc>(&self, request: R, slot: Slot) -> Result<R::Response> {
        let payload = payload(R::TAG, &request)?;
        let call = self.transport.unary(R::TAG, payload, slot);
        let answer = tokio::time::timeout(self.timeout, call)
            .await
            .map_err(|_| T3Error::Timeout { tag: R::TAG })?
            .map_err(|error| call_error(R::TAG, error))?;
        decode(R::TAG, answer)
    }

    pub(crate) async fn subscribe<R: StreamRpc>(
        &self,
        request: R,
    ) -> Result<Subscription<R::Item>> {
        self.subscribe_holding(request, None).await
    }

    async fn subscribe_holding<R: StreamRpc>(
        &self,
        request: R,
        slot: Option<Slot>,
    ) -> Result<Subscription<R::Item>> {
        let mut subscription = Subscription {
            tag: R::TAG,
            buffered: VecDeque::new(),
            ended: false,
            stream: self
                .transport
                .stream(R::TAG, payload(R::TAG, &request)?, slot),
            item: PhantomData,
        };
        tokio::time::timeout(self.timeout, subscription.fill())
            .await
            .map_err(|_| T3Error::Timeout { tag: R::TAG })??;
        Ok(subscription)
    }
}

/// A connection to one T3 Code server. Cloning shares the connection.
#[derive(Clone)]
pub struct T3Client {
    endpoint: Endpoint,
    http: reqwest::Client,
    pub(crate) connection: Connection,
}

impl fmt::Debug for T3Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("T3Client")
            .field("endpoint", &self.endpoint.0.as_str())
            .finish_non_exhaustive()
    }
}

impl T3Client {
    /// Trades the session token for a WebSocket ticket and opens the socket, with the default
    /// timeout of twenty seconds.
    pub async fn connect(endpoint: &Endpoint, token: &SessionToken) -> Result<Self> {
        Self::connect_with_timeout(endpoint, token, DEFAULT_TIMEOUT).await
    }

    /// Like [`T3Client::connect`]. `timeout` bounds the ticket request, the WebSocket handshake,
    /// and then each call.
    pub async fn connect_with_timeout(
        endpoint: &Endpoint,
        token: &SessionToken,
        timeout: Duration,
    ) -> Result<Self> {
        const CONTEXT: &str = "websocket ticket";
        #[derive(Deserialize)]
        struct TicketAnswer {
            ticket: WsTicket,
        }

        let http = http_client()?;
        let response = http
            .post(endpoint.api("/api/auth/websocket-ticket/rpc"))
            .bearer_auth(token.expose())
            .timeout(timeout)
            .send()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        expect_session_accepted(CONTEXT, response.status())?;
        let TicketAnswer { ticket } = decode_body(CONTEXT, &read_small(CONTEXT, response).await?)?;

        let url = endpoint.socket(&ticket)?;
        let handshake = tokio_tungstenite::connect_async(url.as_str());
        let (socket, _) = tokio::time::timeout(timeout, handshake)
            .await
            .map_err(|_| T3Error::Timeout { tag: "websocket" })?
            .map_err(socket_error)?;
        Ok(Self {
            endpoint: endpoint.clone(),
            http,
            connection: Connection::new(Transport::spawn(socket), timeout),
        })
    }

    /// Whether the socket is still open. One that is not never opens again: connect anew.
    pub fn is_open(&self) -> bool {
        self.connection.is_open()
    }

    /// The environment descriptor of this client's server, read now.
    pub async fn environment(&self) -> Result<EnvironmentDescriptor> {
        environment(&self.endpoint).await
    }

    /// How long a call may wait for its answer. Twenty seconds by default.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.connection.timeout = timeout;
        self
    }

    /// How long a call this client dropped or timed out keeps its slot while T3 Code has not
    /// answered the interrupt. Ten seconds by default; see [`T3Client::unanswered_interrupts`].
    pub fn with_interrupt_grace(mut self, grace: Duration) -> Self {
        self.connection.transport.grace = grace;
        self
    }

    /// Calls interrupted on this connection whose answer never came within the interrupt grace.
    /// Each gave its slot back while T3 Code may still have been working on it. Above zero, T3
    /// Code lost requests or stopped answering, and the bound on a bot's engine calls held less
    /// than it says.
    pub fn unanswered_interrupts(&self) -> u64 {
        self.connection.transport.unanswered_interrupts()
    }

    pub async fn call<R: Rpc>(&self, request: R) -> Result<R::Response> {
        self.connection.call(request).await
    }

    /// [`T3Client::call`] holding `slot` until T3 Code has ended its work for the request, also
    /// when this future is dropped first.
    pub(crate) async fn call_holding<R: Rpc>(&self, request: R, slot: Slot) -> Result<R::Response> {
        self.connection.call_holding(request, slot).await
    }

    /// Opens a stream and waits for its first item, so a refusal fails here and not on `next`.
    /// A stream that sends nothing within the timeout is interrupted.
    pub async fn subscribe<R: StreamRpc>(&self, request: R) -> Result<Subscription<R::Item>> {
        self.connection.subscribe(request).await
    }

    /// [`T3Client::subscribe`] holding `slot` until T3 Code has ended its work for the stream, also
    /// when the subscription, or this future, is dropped first.
    pub(crate) async fn subscribe_holding<R: StreamRpc>(
        &self,
        request: R,
        slot: Slot,
    ) -> Result<Subscription<R::Item>> {
        self.connection.subscribe_holding(request, Some(slot)).await
    }

    /// Uploads a file the way T3 Code's own clients do. The answer goes on a message's
    /// `attachments`. T3 Code gives the stored file a new id.
    pub async fn upload_attachment(
        &self,
        name: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> Result<Attachment> {
        let kind = if mime_type.starts_with("image/")
            && central::picture::read(&bytes).is_ok_and(|p| p.media_type.as_str() == mime_type)
        {
            AttachmentKind::Image
        } else {
            AttachmentKind::File
        };
        const CONTEXT: &str = "attachment upload";
        let size_bytes = bytes.len() as u64;
        let upload = self
            .call(CreateUploadUrl {
                kind: kind.clone(),
                name: name.into(),
                mime_type: mime_type.into(),
                size_bytes,
            })
            .await?;
        let response = self
            .http
            .post(self.endpoint.signed(&upload.relative_url, CONTEXT)?)
            .header(CONTENT_TYPE, mime_type)
            .body(bytes)
            .timeout(self.connection.timeout)
            .send()
            .await
            .map_err(|error| http_error(CONTEXT, error))?;
        expect_success(CONTEXT, response.status())?;
        Ok(Attachment {
            kind,
            id: upload.attachment_id,
            name: name.into(),
            mime_type: mime_type.into(),
            size_bytes,
        })
    }

    /// Downloads a stored attachment by the id its message carries.
    ///
    /// It reads the whole body into memory, with no size limit yet. Bounding it, or streaming it
    /// to the caller, is a follow-up.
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
            .get(self.endpoint.signed(&asset.relative_url, CONTEXT)?)
            .timeout(self.connection.timeout)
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
}

/// A request as JSON. It fails, and never panics, on a value JSON cannot hold, such as a path that
/// is not UTF-8.
fn payload<T: serde::Serialize>(tag: &'static str, request: &T) -> Result<Value> {
    serde_json::to_value(request).map_err(|_| T3Error::InvalidInput {
        what: tag,
        reason: "the request cannot be written as JSON",
    })
}

fn call_error(tag: &'static str, error: CallError) -> T3Error {
    match error {
        CallError::Disconnected => T3Error::Disconnected,
        CallError::Failure(cause) => T3Error::Rejected { tag, cause },
        CallError::Defect(defect) => T3Error::Defect { tag, defect },
        CallError::Protocol(detail) => T3Error::Decode { tag, detail },
    }
}

/// Describes a failed WebSocket handshake without the URL, which holds the ticket.
fn socket_error(error: tungstenite::Error) -> T3Error {
    const CONTEXT: &str = "websocket";
    match error {
        tungstenite::Error::Http(response) => match response.status().as_u16() {
            status @ (401 | 403) => T3Error::Auth { status },
            status => T3Error::Status {
                context: CONTEXT,
                status,
            },
        },
        tungstenite::Error::Io(error) => T3Error::Connection {
            context: CONTEXT,
            detail: error.kind().to_string(),
        },
        _ => T3Error::Connection {
            context: CONTEXT,
            detail: "handshake failed".into(),
        },
    }
}

/// The items of one stream call, in order. After an error it ends.
///
/// Each chunk T3 Code sends is acked when `next` takes it, so a consumer that stops reading
/// pauses the stream on the server. Until the stream ends, the subscription keeps the connection
/// open, even after its `T3Client` is dropped. Dropping it before then tells T3 Code to stop the
/// stream.
pub struct Subscription<T> {
    tag: &'static str,
    buffered: VecDeque<Value>,
    ended: bool,
    stream: Stream,
    item: PhantomData<fn() -> T>,
}

impl<T> Subscription<T> {
    /// Waits until an item is buffered or the stream has ended. An error ends the stream.
    async fn fill(&mut self) -> Result<()> {
        while self.buffered.is_empty() && !self.ended {
            match self.stream.next_chunk().await {
                Some(Ok(values)) => self.buffered.extend(values),
                Some(Err(error)) => {
                    self.ended = true;
                    return Err(call_error(self.tag, error));
                }
                None => self.ended = true,
            }
        }
        Ok(())
    }
}

impl<T: DeserializeOwned> Subscription<T> {
    pub async fn next(&mut self) -> Option<Result<T>> {
        if let Err(error) = self.fill().await {
            return Some(Err(error));
        }
        self.buffered
            .pop_front()
            .map(|value| decode(self.tag, value))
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
    use crate::command::ModelSelection;
    use crate::ids::{CommandId, ProjectId, ProviderInstanceId};
    use crate::rpc::CreateProject;
    use crate::secret::from_answer;

    #[test]
    fn an_endpoint_with_a_user_name_or_password_is_refused() {
        for text in [
            "http://user:pass@127.0.0.1:4000",
            "http://user@127.0.0.1:4000",
            "http://:pass@127.0.0.1:4000",
        ] {
            assert!(
                matches!(
                    Endpoint::parse(text),
                    Err(T3Error::InvalidInput {
                        what: "endpoint",
                        ..
                    })
                ),
                "{text} was accepted"
            );
        }
        assert!(Endpoint::parse("http://127.0.0.1:4000").is_ok());
    }

    #[test]
    fn a_signed_path_must_be_a_path_on_the_server() {
        let endpoint = Endpoint::parse("http://127.0.0.1:4000").expect("endpoint");
        let refused = [
            "",
            "?x=1",
            "api/assets/x",
            "//evil.example/x",
            "/\\evil.example/x",
            "http://evil.example/x",
            "http://127.0.0.1:4000@evil.example/x",
            "http://u:p@127.0.0.1:4000/x",
            "http://127.0.0.1:4000/x",
            // A URL parser drops tabs and newlines, which turns these into `//...`.
            "/\t/evil.example/x",
            "/\n/u:p@127.0.0.1:4000/x",
            // These resolve to the root of the server.
            "/",
            "/.",
            "/..",
            "/a/..",
            "/%2e",
            "/?x=1",
            "/#x",
            "/\t/127.0.0.1:4000/",
        ];
        let accepted: Vec<_> = refused
            .into_iter()
            .filter(|path| {
                !matches!(
                    endpoint.signed(&from_answer(path), "test"),
                    Err(T3Error::ForeignPath { context: "test" })
                )
            })
            .collect();
        assert!(accepted.is_empty(), "accepted {accepted:?}");
        let accepted = endpoint
            .signed(&from_answer("/api/assets/abc?sig=1"), "test")
            .map(|url| url.to_string());
        assert_eq!(
            accepted.ok().as_deref(),
            Some("http://127.0.0.1:4000/api/assets/abc?sig=1")
        );
    }

    #[test]
    fn a_request_json_cannot_hold_fails_instead_of_panicking() {
        use std::os::unix::ffi::OsStrExt;
        let request = CreateProject {
            project_id: ProjectId::new("p"),
            command_id: CommandId::new("c"),
            title: "t".into(),
            workspace_root: std::ffi::OsStr::from_bytes(b"/tmp/not-utf8-\xff").into(),
            create_workspace_root_if_missing: true,
            default_model_selection: ModelSelection {
                instance_id: ProviderInstanceId::new("codex"),
                model: "m".into(),
            },
        };
        assert!(matches!(
            payload("projects.mutate", &request),
            Err(T3Error::InvalidInput {
                what: "projects.mutate",
                ..
            })
        ));
    }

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
