//! Which requests leave the sandbox, and where they go.

use http::header::{CONNECTION, UPGRADE};
use http::{Method, Request};

/// Where a request from the bot goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// To the model upstream.
    Model,
    /// To the tools endpoint.
    Tools,
    /// Nowhere. The bot gets 403 and an empty body.
    Refused,
}

/// The model paths, compared byte for byte with the path as the bot sent it. Nothing is decoded
/// or normalized first, so a path that only normalizes to one of these is not one of these.
const MODEL_PATHS: [&str; 2] = ["/v1/messages", "/v1/messages/count_tokens"];
/// The path of the tools endpoint, where a bot's provider finds our tool server.
pub const TOOLS_PATH: &str = "/mcp";
/// The methods of MCP's Streamable HTTP transport: a message, the server's stream, and the end of
/// a session.
const TOOLS_METHODS: [Method; 3] = [Method::POST, Method::GET, Method::DELETE];

/// Routes a request on its method, its target, and whether it asks for an upgrade. Nothing else
/// about the request matters.
pub fn route<B>(request: &Request<B>) -> Route {
    let uri = request.uri();
    let origin_form = uri.scheme().is_none() && uri.authority().is_none();
    if !origin_form || asks_for_upgrade(request) {
        return Route::Refused;
    }
    let path = uri.path();
    if request.method() == Method::POST && MODEL_PATHS.contains(&path) {
        Route::Model
    } else if path == TOOLS_PATH
        && uri.query().is_none()
        && TOOLS_METHODS.contains(request.method())
    {
        Route::Tools
    } else {
        Route::Refused
    }
}

fn asks_for_upgrade<B>(request: &Request<B>) -> bool {
    let headers = request.headers();
    headers.contains_key(UPGRADE)
        || headers.get_all(CONNECTION).iter().any(|value| {
            value
                .as_bytes()
                .split(|byte| *byte == b',')
                .any(|token| token.trim_ascii().eq_ignore_ascii_case(b"upgrade"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::Uri;

    fn request(method: &str, target: &str, headers: &[(&str, &str)]) -> Request<()> {
        let mut builder = Request::builder().method(method).uri(target);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        match builder.body(()) {
            Ok(request) => request,
            Err(error) => panic!("{method} {target} does not build: {error}"),
        }
    }

    #[test]
    fn the_table() {
        use Route::*;
        let table: &[(&str, &str, Route)] = &[
            ("POST", "/v1/messages", Model),
            ("POST", "/v1/messages/count_tokens", Model),
            ("POST", "/v1/messages?beta=true", Model),
            ("POST", "/v1/messages/count_tokens?beta=true&x=%2F", Model),
            ("POST", "/mcp", Tools),
            ("GET", "/mcp", Tools),
            ("DELETE", "/mcp", Tools),
            // Another method on the tools path.
            ("PUT", "/mcp", Refused),
            ("PATCH", "/mcp", Refused),
            ("HEAD", "/mcp", Refused),
            ("OPTIONS", "/mcp", Refused),
            ("TRACE", "/mcp", Refused),
            ("FROBNICATE", "/mcp", Refused),
            // Another method on a model path.
            ("GET", "/v1/messages", Refused),
            ("PUT", "/v1/messages", Refused),
            ("HEAD", "/v1/messages/count_tokens", Refused),
            ("OPTIONS", "/v1/messages", Refused),
            // A path that only normalizes to an allowed one.
            ("POST", "/v1/messages/", Refused),
            ("POST", "/v1//messages", Refused),
            ("POST", "/v1/messages/../x", Refused),
            ("POST", "/v1/./messages", Refused),
            ("POST", "/v1/x/../messages", Refused),
            ("POST", "/V1/messages", Refused),
            ("POST", "/v1/%6Dessages", Refused),
            ("POST", "/v1%2Fmessages", Refused),
            ("POST", "/v1/messages%2F", Refused),
            ("POST", "/v1/messages%00", Refused),
            ("POST", "/v1/messages/count_tokens/", Refused),
            ("POST", "/v1/messages/batches", Refused),
            ("POST", "/v1/complete", Refused),
            ("POST", "/mcp/", Refused),
            ("POST", "/mcp/../api/auth/websocket-ticket/rpc", Refused),
            ("POST", "/%6Dcp", Refused),
            ("POST", "/MCP", Refused),
            ("POST", "/mcp?", Refused),
            ("POST", "/mcp?session=other", Refused),
            ("GET", "/api/auth/session", Refused),
            ("GET", "/.well-known/t3/environment", Refused),
            ("GET", "/", Refused),
            ("OPTIONS", "*", Refused),
            // Absolute-form and authority-form targets.
            ("POST", "http://127.0.0.1:8444/v1/messages", Refused),
            ("POST", "https://api.example.com/v1/messages", Refused),
            ("POST", "http://127.0.0.1/mcp", Refused),
            ("CONNECT", "api.example.com:443", Refused),
            ("CONNECT", "/v1/messages", Refused),
            ("CONNECT", "/mcp", Refused),
        ];
        let mut wrong = Vec::new();
        for (method, target, expected) in table {
            let actual = route(&request(method, target, &[]));
            if actual != *expected {
                wrong.push(format!(
                    "{method} {target}: {actual:?}, expected {expected:?}"
                ));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_double_slash_target_is_refused() {
        // `//v1/messages` reads as a scheme-relative reference in some parsers. Each target either
        // does not parse at all, so hyper answers 400 before any route, or parses and is refused.
        for (method, target) in [
            ("POST", "//v1/messages"),
            ("POST", "//mcp"),
            ("GET", "//mcp"),
        ] {
            match target.parse::<Uri>() {
                Err(_) => {}
                Ok(uri) => {
                    let mut request = Request::new(());
                    *request.method_mut() = method.parse().expect("method");
                    *request.uri_mut() = uri;
                    assert_eq!(route(&request), Route::Refused, "{method} {target}");
                }
            }
        }
    }

    #[test]
    fn an_upgrade_request_is_refused_on_every_allowed_path() {
        let upgrades: &[&[(&str, &str)]] = &[
            &[("upgrade", "websocket"), ("connection", "upgrade")],
            &[
                ("upgrade", "h2c"),
                ("connection", "Upgrade, HTTP2-Settings"),
            ],
            &[("upgrade", "websocket")],
            &[("connection", "keep-alive, Upgrade")],
        ];
        for headers in upgrades {
            for (method, target) in [("POST", "/v1/messages"), ("GET", "/mcp"), ("POST", "/mcp")] {
                assert_eq!(
                    route(&request(method, target, headers)),
                    Route::Refused,
                    "{method} {target} {headers:?}"
                );
            }
        }
    }

    #[test]
    fn other_headers_do_not_change_the_route() {
        let headers = [
            ("host", "api.example.com"),
            ("x-bot", "other"),
            ("authorization", "Bearer other"),
            ("connection", "keep-alive"),
        ];
        assert_eq!(
            route(&request("POST", "/v1/messages", &headers)),
            Route::Model
        );
        assert_eq!(route(&request("POST", "/mcp", &headers)), Route::Tools);
    }
}
