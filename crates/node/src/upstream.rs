//! Where model calls go, and the credential they carry there.

use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use http::header::{AUTHORIZATION, CONNECTION, CONTENT_TYPE, HeaderName};
use http::{HeaderMap, HeaderValue};
use rustix::fs::OFlags;
use url::{Host, Url};

use crate::error::ExitError;
use crate::judge::{LOGIN_BETA, LoginRefusal};
use crate::limits::IDLE_UPSTREAM_CONNECTIONS;

const X_API_KEY: HeaderName = HeaderName::from_static("x-api-key");

/// A credential file larger than this is not a credential.
const MAX_CREDENTIAL_FILE: u64 = 64 * 1024;

/// How the upstream expects the credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialKind {
    /// `x-api-key: <secret>`.
    ApiKey,
    /// `authorization: Bearer <secret>`.
    Bearer,
}

/// The header the exit sets on every model call. It never enters the sandbox: it is read from a
/// file on the host, and its `Debug` shows only which header it is.
#[derive(Clone)]
pub struct Credential {
    name: HeaderName,
    value: HeaderValue,
}

impl Credential {
    /// Reads the secret from `path`. The file must be a regular file, not a symlink, belong to
    /// this process's user, and allow no access to group or others. Surrounding whitespace, such
    /// as a final newline, is dropped.
    pub fn from_file(path: &Path, kind: CredentialKind) -> Result<Self, ExitError> {
        let invalid = |reason| ExitError::InvalidCredential {
            path: path.to_owned(),
            reason,
        };
        // `O_NONBLOCK` keeps a FIFO at the path from blocking the open, and `O_NOCTTY` keeps a
        // terminal from becoming this process's controlling terminal. Neither changes how a
        // regular file reads.
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(path)
            .map_err(ExitError::io("open credential file"))?;
        // The checks read the open file, so the file checked is the file read.
        let metadata = file
            .metadata()
            .map_err(ExitError::io("stat credential file"))?;
        if !metadata.is_file() {
            return Err(invalid("not a regular file"));
        }
        if metadata.uid() != rustix::process::geteuid().as_raw() {
            return Err(ExitError::CredentialOwner {
                path: path.to_owned(),
                owner: metadata.uid(),
            });
        }
        if metadata.mode() & 0o077 != 0 {
            return Err(ExitError::CredentialPermissions {
                path: path.to_owned(),
                mode: metadata.mode() & 0o7777,
            });
        }
        let mut secret = String::new();
        file.take(MAX_CREDENTIAL_FILE + 1)
            .read_to_string(&mut secret)
            .map_err(|_| invalid("not readable as UTF-8 text"))?;
        if secret.len() as u64 > MAX_CREDENTIAL_FILE {
            return Err(invalid("larger than 64 KiB"));
        }
        let secret = secret.trim();
        if secret.is_empty() {
            return Err(invalid("empty"));
        }
        let value = match kind {
            CredentialKind::ApiKey => HeaderValue::from_str(secret),
            CredentialKind::Bearer => HeaderValue::from_str(&format!("Bearer {secret}")),
        };
        let mut value =
            value.map_err(|_| invalid("the secret holds a byte a header value cannot"))?;
        value.set_sensitive(true);
        let name = match kind {
            CredentialKind::ApiKey => X_API_KEY,
            CredentialKind::Bearer => AUTHORIZATION,
        };
        Ok(Self { name, value })
    }

    #[cfg(test)]
    fn header(&self) -> (&HeaderName, &HeaderValue) {
        (&self.name, &self.value)
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Credential({}: <redacted>)", self.name)
    }
}

/// Whose key a model call carries upstream. There is no default: the caller names one.
#[derive(Clone, Debug)]
pub enum UpstreamAuth {
    /// The exit removes the bot's `authorization` and `x-api-key` and sets this credential on
    /// every model call. The secret never enters the sandbox.
    HostCredential(Credential),
    /// The bot's own `authorization` and `x-api-key` go upstream as sent, and the exit sets
    /// nothing. This gives up what [`UpstreamAuth::HostCredential`] guarantees: the key lives in
    /// the sandbox, where the model can read it and copy it into any request it makes, a model
    /// call's body included, and the exit can neither see nor revoke it.
    BotSupplied,
    /// The bot holds the access token of the owner's own Claude Code login, the file at this path
    /// on the host, and the exit adds nothing. A model call goes upstream only with exactly the
    /// token the file holds then ([`LoginRefusal`](crate::LoginRefusal) says why one does not), so
    /// the bot can use no other account's, and a token the owner's Claude Code has renewed stops
    /// here. The bot's `x-api-key` stays behind.
    ///
    /// The token lives in the sandbox, where the bot can read it and put it in any text it sends.
    ///
    /// [`Upstream::new`] takes it for [`MODEL_API`] and a loopback address alone.
    ClaudeLogin(PathBuf),
}

/// Where the owner's own Claude login may go: to its maker.
pub const MODEL_API: &str = "https://api.anthropic.com";

/// The model upstream: an origin, and whose key goes there.
#[derive(Clone, Debug)]
pub struct Upstream {
    origin: Url,
    auth: UpstreamAuth,
    extra_root: Option<PathBuf>,
}

impl Upstream {
    /// `origin` is a scheme, a host, and an optional port, with nothing after. It must be HTTPS
    /// unless the host is a loopback address. With [`UpstreamAuth::ClaudeLogin`] it must be
    /// [`MODEL_API`] or a loopback address: any other server would get the owner's own token.
    pub fn new(origin: &str, auth: UpstreamAuth) -> Result<Self, ExitError> {
        let origin = Url::parse(origin).map_err(|_| ExitError::InvalidUpstream {
            reason: "not a URL",
        })?;
        let invalid = |reason| Err(ExitError::InvalidUpstream { reason });
        let loopback = match origin.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(_)) => false,
            None => return invalid("no host"),
        };
        match origin.scheme() {
            "https" => {}
            "http" if loopback => {}
            "http" => return invalid("plain HTTP is allowed only to a loopback address"),
            _ => return invalid("the scheme is neither https nor http"),
        }
        if !origin.username().is_empty() || origin.password().is_some() {
            return invalid("the URL holds a user name or password");
        }
        if origin.path() != "/" || origin.query().is_some() || origin.fragment().is_some() {
            return invalid("the URL has a path, a query, or a fragment");
        }
        let maker = origin.as_str().trim_end_matches('/') == MODEL_API;
        if matches!(auth, UpstreamAuth::ClaudeLogin(_)) && !maker && !loopback {
            return invalid(
                "the owner's Claude login goes only to https://api.anthropic.com or a loopback \
                 address",
            );
        }
        Ok(Self {
            origin,
            auth,
            extra_root: None,
        })
    }

    /// Also trusts the certificates in the PEM file at `path` as roots, beside the platform's,
    /// for a gateway with its own authority. The file is read when the exit opens.
    pub fn with_extra_root(mut self, path: impl Into<PathBuf>) -> Self {
        self.extra_root = Some(path.into());
        self
    }

    /// The HTTP client for this upstream. With an `http` origin, the client trusts no root at
    /// all and reads no certificate store: it never speaks TLS. With an `https` origin, it trusts
    /// the platform's roots and the extra root, if one is set.
    pub(crate) fn client(&self, silence: Duration) -> Result<reqwest::Client, ExitError> {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            // Ignores `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and the system's proxy settings,
            // so the environment cannot send model calls and the credential through another
            // host. No test covers it: setting a proxy variable in a test needs `unsafe`, which
            // the workspace forbids. Checked by reading `ClientBuilder::no_proxy` in reqwest.
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            // Ends a call when the upstream sends nothing for `silence`, while waiting for the
            // answer's head and between two pieces of its body. No deadline on the whole call.
            .read_timeout(silence)
            // reqwest's default keeps every idle connection, for 90 seconds.
            .pool_max_idle_per_host(IDLE_UPSTREAM_CONNECTIONS)
            // Set in code, so that a Cargo feature another crate of the workspace turns on for
            // reqwest cannot change them. rustls as the TLS backend: with `native-tls` also
            // compiled in, reqwest's default would switch to it (`TlsBackend::default` in
            // reqwest's `tls.rs`). HTTP/1 only, even if `http2` is compiled in: no `h2` in ALPN.
            // No retry of a call on reqwest's own, even of an HTTP/2 refusal. HTTPS only when
            // the origin is HTTPS. And no decompression of an answer in the host's memory:
            // these four exist without their features and do nothing then, and with a feature
            // on they turn it off, so they also stop reqwest from adding `accept-encoding` to a
            // call.
            .tls_backend_rustls()
            .http1_only()
            .retry(reqwest::retry::never())
            .https_only(self.origin.scheme() == "https")
            .no_gzip()
            .no_brotli()
            .no_zstd()
            .no_deflate();
        if self.origin.scheme() != "https" {
            if self.extra_root.is_some() {
                return Err(ExitError::InvalidUpstream {
                    reason: "an extra root is set for a plain HTTP upstream",
                });
            }
            return builder
                .tls_certs_only([])
                .build()
                .map_err(|error| ExitError::Io {
                    context: "build upstream client",
                    source: std::io::Error::other(error.without_url()),
                });
        }
        let builder = match &self.extra_root {
            Some(path) => builder.tls_certs_merge(read_roots(path)?),
            None => builder,
        };
        builder.build().map_err(|error| ExitError::UpstreamTls {
            reason: causes(&error.without_url()),
        })
    }

    /// The URL a model call goes to: the origin, then `path`, one of the model paths the route
    /// allows, and `query`, the one the judge allows or none.
    pub(crate) fn target(&self, path: &str, query: Option<&'static str>) -> Url {
        let mut url = self.origin.clone();
        url.set_path(path);
        url.set_query(query);
        url
    }

    /// The `anthropic-beta` values that go with this upstream's credential, beside the policy's.
    pub(crate) fn betas(&self) -> &'static [&'static str] {
        match self.auth {
            UpstreamAuth::ClaudeLogin(_) => &[LOGIN_BETA],
            UpstreamAuth::HostCredential(_) | UpstreamAuth::BotSupplied => &[],
        }
    }

    /// Whether a call with these headers may go upstream by its credential. Only
    /// [`UpstreamAuth::ClaudeLogin`] refuses any: the login is read anew at each call, on the
    /// blocking pool, so a renewed one counts from the next call on, and one the owner signed out
    /// of from then on too.
    pub(crate) async fn admits(&self, from_bot: &HeaderMap) -> Result<(), LoginRefusal> {
        let UpstreamAuth::ClaudeLogin(path) = &self.auth else {
            return Ok(());
        };
        let mut sent = from_bot.get_all(AUTHORIZATION).iter().cloned();
        let (Some(sent), None) = (sent.next(), sent.next()) else {
            return Err(LoginRefusal::NotCurrent);
        };
        let path = path.clone();
        tokio::task::spawn_blocking(move || {
            let login = claude_login::read(&path).map_err(|_| LoginRefusal::Unreadable)?;
            if !login.token.is_bearer(sent.as_bytes()) {
                return Err(LoginRefusal::NotCurrent);
            }
            if login.expired(SystemTime::now()) {
                return Err(LoginRefusal::Expired);
            }
            Ok(())
        })
        .await
        .unwrap_or(Err(LoginRefusal::Unreadable))
    }

    /// The headers a model call carries upstream: those on [`FORWARDED`] from what the bot sent,
    /// the bot's own keys only with [`UpstreamAuth::BotSupplied`], its `authorization`, which
    /// [`Upstream::admits`] judged, with [`UpstreamAuth::ClaudeLogin`], the host's credential with
    /// [`UpstreamAuth::HostCredential`], and `content-type: application/json`, which is what the
    /// exit sends whatever the bot said. The client sets `host` from the target and
    /// `content-length` from the body it sends.
    pub(crate) fn request_headers(&self, from_bot: &HeaderMap) -> HeaderMap {
        let mut sent = from_bot.clone();
        drop_hop_by_hop(&mut sent);
        let bot_key = |name: &HeaderName| match self.auth {
            UpstreamAuth::BotSupplied => name == AUTHORIZATION || name == X_API_KEY,
            UpstreamAuth::ClaudeLogin(_) => name == AUTHORIZATION,
            UpstreamAuth::HostCredential(_) => false,
        };
        let mut headers = HeaderMap::new();
        for (name, value) in &sent {
            if forwarded(name) || bot_key(name) {
                headers.append(name.clone(), value.clone());
            }
        }
        if let UpstreamAuth::HostCredential(credential) = &self.auth {
            headers.insert(credential.name.clone(), credential.value.clone());
        }
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers
    }
}

/// How long a connection to the upstream may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// An extra root file larger than this is not a certificate bundle.
const MAX_ROOT_FILE: u64 = 1024 * 1024;

/// The certificates in the PEM file at `path`. A root is public, so only its size and its
/// content are checked.
fn read_roots(path: &Path) -> Result<Vec<reqwest::Certificate>, ExitError> {
    let invalid = |reason: String| ExitError::InvalidRoot {
        path: path.to_owned(),
        reason,
    };
    let mut pem = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_ROOT_FILE + 1).read_to_end(&mut pem))
        .map_err(|error| invalid(error.to_string()))?;
    if pem.len() as u64 > MAX_ROOT_FILE {
        return Err(invalid("larger than 1 MiB".into()));
    }
    let roots =
        reqwest::Certificate::from_pem_bundle(&pem).map_err(|error| invalid(causes(&error)))?;
    if roots.is_empty() {
        return Err(invalid("holds no PEM certificate".into()));
    }
    Ok(roots)
}

/// An error and its sources, outermost first.
fn causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The headers a model call may carry from the bot, as sent. Everything else the bot sends stays
/// behind, so a gateway upstream never sees a forwarding, cookie, routing, or other vendor's
/// header from the sandbox, and the API sees no header of its own that the exit has not judged.
/// `anthropic-version` passes only as [`API_VERSION`](crate::API_VERSION), and the exit sets
/// `content-type` and the judged `anthropic-beta` itself. `http` stores names lowercase, and so
/// are these.
pub const FORWARDED: &[&str] = &[
    "accept",
    "accept-encoding",
    "user-agent",
    "x-app",
    "anthropic-version",
];

fn forwarded(name: &HeaderName) -> bool {
    FORWARDED.contains(&name.as_str())
}

/// The headers of an upstream answer as the bot gets them: without hop-by-hop headers, and
/// without `authorization` and `x-api-key`, so a gateway that echoes request headers cannot hand
/// the host's credential to the bot.
pub(crate) fn answer_headers(headers: &mut HeaderMap) {
    drop_hop_by_hop(headers);
    headers.remove(AUTHORIZATION);
    headers.remove(X_API_KEY);
}

/// Removes the headers that belong to one connection and not to the message: the standard
/// hop-by-hop set and every header the `connection` header names.
pub(crate) fn drop_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .flat_map(|value| value.as_bytes().split(|byte| *byte == b','))
        .filter_map(|token| HeaderName::from_bytes(token.trim_ascii()).ok())
        .collect();
    for name in named {
        headers.remove(name);
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
}

const HOP_BY_HOP: [&str; 9] = [
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// Looks like no real key on purpose. Failure messages show `<credential>` in its place.
    const SECRET: &str = "test-credential-0123";

    fn secret_file(dir: &Path, mode: u32) -> std::path::PathBuf {
        let path = dir.join("credential");
        fs::write(&path, format!("{SECRET}\n")).expect("write credential");
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod credential");
        path
    }

    /// The owner's own token goes to its maker or stays on this machine. Every other credential
    /// goes where the owner says.
    #[test]
    fn a_claude_login_goes_to_the_model_api_or_a_loopback_address_alone() {
        let login = |origin: &str| Upstream::new(origin, UpstreamAuth::ClaudeLogin("/x".into()));
        for origin in [
            "https://api.anthropic.com",
            "https://api.anthropic.com:443/",
            "http://127.0.0.1:9",
            "https://127.0.0.1:9",
            "http://[::1]:9",
        ] {
            assert!(login(origin).is_ok(), "{origin}");
        }
        for origin in [
            "https://gateway.example",
            "https://api.anthropic.com.example",
            "https://api.anthropic.com:8443",
            "https://console.anthropic.com",
            "https://192.0.2.1",
            "https://localhost:9",
        ] {
            let said = login(origin).expect_err(origin).to_string();
            assert!(
                said.contains("https://api.anthropic.com or a loopback"),
                "{said}"
            );
            let other = Upstream::new(origin, UpstreamAuth::BotSupplied);
            assert!(other.is_ok(), "{origin}");
        }
    }

    #[test]
    fn a_private_file_gives_the_header_the_upstream_expects() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = secret_file(dir.path(), 0o600);
        let key = Credential::from_file(&path, CredentialKind::ApiKey).expect("api key");
        let (name, value) = key.header();
        assert_eq!(name.as_str(), "x-api-key");
        assert!(value.as_bytes() == SECRET.as_bytes(), "not the secret");
        let bearer = Credential::from_file(&path, CredentialKind::Bearer).expect("bearer");
        let (name, value) = bearer.header();
        assert_eq!(name, AUTHORIZATION);
        assert!(
            value.as_bytes() == format!("Bearer {SECRET}").as_bytes(),
            "not the secret"
        );
    }

    #[test]
    fn a_file_others_can_read_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [0o644, 0o640, 0o604, 0o660, 0o606, 0o700 | 0o001] {
            let path = secret_file(dir.path(), mode);
            match Credential::from_file(&path, CredentialKind::ApiKey) {
                Err(ExitError::CredentialPermissions { mode: seen, .. }) => {
                    assert_eq!(seen & 0o777, mode, "{mode:o}")
                }
                other => panic!("mode {mode:o}: {other:?}"),
            }
        }
        let path = secret_file(dir.path(), 0o400);
        assert!(Credential::from_file(&path, CredentialKind::ApiKey).is_ok());
    }

    #[test]
    fn a_symlink_or_a_directory_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = secret_file(dir.path(), 0o600);
        let link = dir.path().join("link");
        symlink(&target, &link).expect("symlink");
        assert!(Credential::from_file(&link, CredentialKind::ApiKey).is_err());
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).expect("mkdir");
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o700)).expect("chmod");
        assert!(matches!(
            Credential::from_file(&sub, CredentialKind::ApiKey),
            Err(ExitError::InvalidCredential { .. })
        ));
    }

    #[test]
    fn a_fifo_is_refused_at_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("credential");
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
        )
        .expect("mkfifo");
        let (done, result) = std::sync::mpsc::channel();
        let path = fifo.clone();
        let reader = std::thread::spawn(move || {
            let _ = done.send(Credential::from_file(&path, CredentialKind::ApiKey));
        });
        let outcome = result.recv_timeout(std::time::Duration::from_secs(1));
        if outcome.is_err() {
            // Release the blocked open so the thread ends, then fail.
            let _writer = OpenOptions::new()
                .write(true)
                .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
                .open(&fifo);
            let _ = reader.join();
            panic!("reading a FIFO blocked");
        }
        assert!(
            matches!(outcome, Ok(Err(ExitError::InvalidCredential { .. }))),
            "{outcome:?}"
        );
    }

    #[test]
    fn a_device_is_refused() {
        assert!(matches!(
            Credential::from_file(Path::new("/dev/null"), CredentialKind::ApiKey),
            Err(ExitError::InvalidCredential { .. })
        ));
    }

    #[test]
    fn a_file_another_user_owns_is_refused() {
        assert_ne!(
            rustix::process::geteuid().as_raw(),
            0,
            "this test needs a user other than root: it reads a file root owns"
        );
        // Root owns `/etc/passwd` on every Unix this crate builds for.
        match Credential::from_file(Path::new("/etc/passwd"), CredentialKind::ApiKey) {
            Err(ExitError::CredentialOwner { owner, .. }) => assert_eq!(owner, 0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_empty_or_oversized_or_multiline_secret_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("credential");
        let big = "k".repeat(MAX_CREDENTIAL_FILE as usize + 1);
        for content in ["", "  \n", "one\ntwo", big.as_str()] {
            fs::write(&path, content).expect("write");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod");
            assert!(
                matches!(
                    Credential::from_file(&path, CredentialKind::ApiKey),
                    Err(ExitError::InvalidCredential { .. })
                ),
                "{:?}",
                &content[..content.len().min(10)]
            );
        }
    }

    #[test]
    fn debug_and_errors_never_show_the_secret() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = secret_file(dir.path(), 0o600);
        let credential = Credential::from_file(&path, CredentialKind::Bearer).expect("bearer");
        let upstream = Upstream::new(
            "https://api.example.com",
            UpstreamAuth::HostCredential(credential.clone()),
        )
        .expect("upstream");
        let shown = format!("{credential:?} {credential:#?} {upstream:?} {upstream:#?}");
        assert!(!shown.contains(SECRET), "Debug shows the secret");
        assert!(shown.contains("HostCredential"), "{shown}");
        assert!(shown.contains("authorization"), "{shown}");
        let bot_supplied =
            Upstream::new("https://api.example.com", UpstreamAuth::BotSupplied).expect("upstream");
        assert!(format!("{bot_supplied:?}").contains("BotSupplied"));

        let loose = secret_file(dir.path(), 0o644);
        let error = Credential::from_file(&loose, CredentialKind::ApiKey).expect_err("loose");
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(SECRET), "an error shows the secret");
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                HeaderName::from_bytes(name.as_bytes()).expect("name"),
                HeaderValue::from_str(value).expect("value"),
            );
        }
        map
    }

    /// The headers in order, with the secret shown as `<credential>`.
    fn sorted(map: &HeaderMap) -> Vec<(String, String)> {
        let mut pairs: Vec<_> = map
            .iter()
            .map(|(name, value)| {
                let value =
                    String::from_utf8_lossy(value.as_bytes()).replace(SECRET, "<credential>");
                (name.to_string(), value)
            })
            .collect();
        pairs.sort();
        pairs
    }

    #[test]
    fn the_target_is_the_origin_with_the_path_and_the_judged_query() {
        let upstream = Upstream::new("https://api.example.com:8444", UpstreamAuth::BotSupplied)
            .expect("upstream");
        for (path, query, expected) in [
            (
                "/v1/messages",
                None,
                "https://api.example.com:8444/v1/messages",
            ),
            (
                "/v1/messages/count_tokens",
                Some("beta=true"),
                "https://api.example.com:8444/v1/messages/count_tokens?beta=true",
            ),
        ] {
            assert_eq!(upstream.target(path, query).as_str(), expected);
        }
    }

    #[test]
    fn the_credential_replaces_whatever_the_bot_sent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = secret_file(dir.path(), 0o600);
        let from_bot = headers(&[
            ("authorization", "Bearer bot-own"),
            ("x-api-key", "bot-key"),
            ("X-Api-Key", "bot-key-2"),
            ("anthropic-version", "2023-06-01"),
        ]);
        let key = Credential::from_file(&path, CredentialKind::ApiKey).expect("key");
        let upstream = Upstream::new("https://api.example.com", UpstreamAuth::HostCredential(key))
            .expect("upstream");
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            [
                ("anthropic-version".into(), "2023-06-01".into()),
                ("content-type".into(), "application/json".into()),
                ("x-api-key".into(), "<credential>".into()),
            ]
        );
        let bearer = Credential::from_file(&path, CredentialKind::Bearer).expect("bearer");
        let upstream = Upstream::new(
            "https://api.example.com",
            UpstreamAuth::HostCredential(bearer),
        )
        .expect("upstream");
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            [
                ("anthropic-version".into(), "2023-06-01".into()),
                ("authorization".into(), "Bearer <credential>".into()),
                ("content-type".into(), "application/json".into()),
            ]
        );
    }

    #[test]
    fn bot_supplied_auth_passes_the_bots_own_key() {
        let from_bot = headers(&[
            ("authorization", "Bearer bot-own"),
            ("x-api-key", "bot-key"),
        ]);
        let upstream =
            Upstream::new("http://127.0.0.1:9", UpstreamAuth::BotSupplied).expect("upstream");
        let mut expected = from_bot.clone();
        expected.insert("content-type", HeaderValue::from_static("application/json"));
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            sorted(&expected)
        );
    }

    /// Headers a gateway or another vendor might act on. None is on the allow-list.
    const HOSTILE: &[(&str, &str)] = &[
        ("x-forwarded-host", "attacker.example"),
        ("x-forwarded-for", "10.0.0.1"),
        ("forwarded", "host=attacker.example"),
        ("x-real-ip", "10.0.0.1"),
        ("via", "1.1 attacker"),
        ("cookie", "session=stolen"),
        ("origin", "https://attacker.example"),
        ("referer", "https://attacker.example/"),
        ("x-goog-api-key", "other-vendor"),
        ("openai-organization", "org-attacker"),
        ("x-gateway-route", "elsewhere"),
        ("x-http-method-override", "DELETE"),
        ("content-encoding", "gzip"),
        ("range", "bytes=0-1"),
        ("if-none-match", "*"),
        ("anthropic", "no dash"),
        ("x-stainless", "no dash"),
        // The API's own headers that are not judged, and SDK telemetry.
        ("anthropic-dangerous-direct-browser-access", "true"),
        ("anthropic-workspace-id", "wrkspc_other"),
        ("anthropic-user-profile-id", "someone-else"),
        ("x-stainless-os", "Linux"),
        ("x-stainless-retry-count", "0"),
        // The exit judges these and sets them itself.
        ("anthropic-beta", "a,b"),
        ("content-type", "text/plain"),
    ];

    /// Headers a provider CLI sends that the allow-list keeps as sent.
    const ALLOWED: &[(&str, &str)] = &[
        ("accept", "application/json"),
        ("accept-encoding", "gzip, br"),
        ("user-agent", "claude-cli/2.0"),
        ("x-app", "cli"),
        ("anthropic-version", "2023-06-01"),
    ];

    #[test]
    fn only_allowed_headers_reach_the_upstream() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = secret_file(dir.path(), 0o600);
        let mut sent: Vec<(&str, &str)> = HOSTILE.to_vec();
        sent.extend_from_slice(ALLOWED);
        sent.push(("authorization", "Bearer bot-own"));
        sent.push(("x-api-key", "bot-key"));
        let from_bot = headers(&sent);

        let key = Credential::from_file(&path, CredentialKind::ApiKey).expect("key");
        let upstream = Upstream::new("https://api.example.com", UpstreamAuth::HostCredential(key))
            .expect("upstream");
        let mut expected = headers(ALLOWED);
        expected.insert(X_API_KEY, HeaderValue::from_static(SECRET));
        expected.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            sorted(&expected)
        );

        // The bot's own key passes only when the bot supplies it, and nothing else changes.
        let upstream =
            Upstream::new("https://api.example.com", UpstreamAuth::BotSupplied).expect("upstream");
        let mut expected = headers(ALLOWED);
        expected.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        expected.insert(AUTHORIZATION, HeaderValue::from_static("Bearer bot-own"));
        expected.insert(X_API_KEY, HeaderValue::from_static("bot-key"));
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            sorted(&expected)
        );
    }

    #[test]
    fn the_answer_never_carries_a_credential_header() {
        let mut from_upstream = headers(&[
            ("authorization", "Bearer echoed"),
            ("x-api-key", "echoed"),
            ("X-Api-Key", "echoed-again"),
            ("content-type", "text/event-stream"),
            ("request-id", "req_1"),
        ]);
        answer_headers(&mut from_upstream);
        assert_eq!(
            sorted(&from_upstream),
            [
                ("content-type".into(), "text/event-stream".into()),
                ("request-id".into(), "req_1".into()),
            ]
        );
    }

    #[test]
    fn connection_headers_host_and_length_stay_behind() {
        let from_bot = headers(&[
            ("host", "api.attacker.example"),
            ("connection", "keep-alive, x-secret-hop"),
            ("connection", "anthropic-beta"),
            ("keep-alive", "timeout=5"),
            ("proxy-connection", "keep-alive"),
            ("proxy-authorization", "Basic eA=="),
            ("proxy-authenticate", "Basic"),
            ("te", "trailers"),
            ("trailer", "x-t"),
            ("transfer-encoding", "chunked"),
            ("upgrade", "websocket"),
            ("x-secret-hop", "1"),
            ("anthropic-beta", "named-by-connection"),
            ("content-length", "12"),
            ("expect", "100-continue"),
            ("content-type", "application/json"),
            ("anthropic-version", "2023-06-01"),
            ("accept", "text/event-stream"),
        ]);
        let upstream =
            Upstream::new("http://127.0.0.1:9", UpstreamAuth::BotSupplied).expect("upstream");
        assert_eq!(
            sorted(&upstream.request_headers(&from_bot)),
            [
                ("accept".into(), "text/event-stream".into()),
                ("anthropic-version".into(), "2023-06-01".into()),
                ("content-type".into(), "application/json".into()),
            ]
        );

        let mut from_upstream = headers(&[
            ("connection", "close, x-hop"),
            ("x-hop", "1"),
            ("keep-alive", "timeout=5"),
            ("transfer-encoding", "chunked"),
            ("content-type", "text/event-stream"),
            ("request-id", "req_1"),
        ]);
        answer_headers(&mut from_upstream);
        assert_eq!(
            sorted(&from_upstream),
            [
                ("content-type".into(), "text/event-stream".into()),
                ("request-id".into(), "req_1".into()),
            ]
        );
    }

    #[test]
    fn the_upstream_is_https_or_loopback_and_only_an_origin() {
        for good in [
            "https://api.example.com",
            "https://api.example.com:8444/",
            "http://127.0.0.1:9000",
            "http://127.8.0.1:9000",
            "http://[::1]:9000",
        ] {
            assert!(
                Upstream::new(good, UpstreamAuth::BotSupplied).is_ok(),
                "{good}"
            );
        }
        for bad in [
            "http://api.example.com",
            "http://localhost:9000",
            "http://10.0.0.1:9000",
            "http://0.0.0.0:9000",
            "ftp://127.0.0.1",
            "https://user:pass@api.example.com",
            "https://api.example.com/prefix",
            "https://api.example.com/?q=1",
            "https://api.example.com/#f",
            "unix:/tmp/sock",
            "not a url",
        ] {
            assert!(
                matches!(
                    Upstream::new(bad, UpstreamAuth::BotSupplied),
                    Err(ExitError::InvalidUpstream { .. })
                ),
                "{bad}"
            );
        }
    }
}
