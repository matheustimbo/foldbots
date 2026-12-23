//! The name a request called the service by. It is judged first of all, and decides what follows: which page
//! may ask, what the cookie is, where the page may open its socket, and what a credential is there.

use crate::entry::Refused;
use crate::origin::{Address, is_loopback_host, port_of};
use client_contract::DeviceWay;
use hyper::StatusCode;
use hyper::header::{self, HeaderMap};

/// Set by Tailscale on what came from the internet, through Funnel.
const FUNNEL: &str = "tailscale-funnel-request";
/// Set by Tailscale's proxy on whatever it passes on, in place of what the caller wrote there.
const PROXIED: &str = "x-forwarded-host";

#[derive(Clone, Copy)]
pub(crate) enum Called<'a> {
    /// By a name of this computer's loopback: the `Host`, as it came.
    Here(&'a str),
    /// By the address other devices call.
    Outside(&'a Address),
}

impl<'a> Called<'a> {
    /// Judges the one `Host` of a request. A page can make a name of its own lead here, and the browser
    /// then names that host.
    ///
    /// Tailscale passes on the `Host` its caller wrote, so another device can claim to be this computer.
    /// The proxy's own header gives it away. **These headers only ever refuse**: a program of this computer
    /// can write any of them, so none lets anyone in.
    pub fn judge(headers: &'a HeaderMap, address: Option<&'a Address>) -> Result<Self, Refused> {
        let no = |why| Err((StatusCode::FORBIDDEN, why));
        if headers.contains_key(FUNNEL) {
            return no("this service is not open to the internet");
        }
        let mut hosts = headers.get_all(header::HOST).iter();
        let host = hosts.next().and_then(|host| host.to_str().ok());
        match host.filter(|_| hosts.next().is_none()) {
            Some(host) if is_loopback_host(host) => {
                if headers.contains_key(PROXIED) {
                    return no("this host is this computer's own, and a proxy passed it on");
                }
                Ok(Self::Here(host))
            }
            Some(host) => match address.filter(|address| address.is_host(host)) {
                Some(address) => Ok(Self::Outside(address)),
                None => no("this host is not the service's"),
            },
            None => no("this host is not the service's"),
        }
    }

    /// Whether `origin` is that of the page the service serves by this name.
    pub fn is_origin(self, origin: &[u8]) -> bool {
        match self {
            Self::Here(host) => origin.strip_prefix(b"http://") == Some(host.as_bytes()),
            Self::Outside(address) => origin == address.as_str().as_bytes(),
        }
    }

    /// The name of the service's cookie. A browser shares its cookies between the ports of a host, so the
    /// port is in the name: two services of one computer do not take each other's.
    pub fn cookie_name(self) -> String {
        match self {
            Self::Here(host) => format!("foldbots-{}", port_of(host).unwrap_or(80)),
            // A browser takes a cookie of this prefix only from the host itself, over TLS, for all of its
            // paths. So no other computer of the tailnet can set one for this.
            Self::Outside(address) => {
                let port = port_of(address.authority()).unwrap_or(443);
                format!("__Host-foldbots-{port}")
            }
        }
    }

    /// What a browser is told of the cookie, beside how long it lives. Safari refuses a `Secure` one from
    /// `http://localhost`.
    pub fn cookie_rules(self) -> &'static str {
        match self {
            Self::Here(_) => "Path=/; HttpOnly; SameSite=Strict",
            Self::Outside(_) => "Path=/; Secure; HttpOnly; SameSite=Strict",
        }
    }

    /// Where the page opens its socket. An IPv6 address cannot be written in a policy.
    pub fn socket(self) -> Option<String> {
        match self {
            Self::Here(host) if host.starts_with('[') => None,
            Self::Here(host) => Some(format!("ws://{host}")),
            Self::Outside(address) => Some(format!("wss://{}", address.authority())),
        }
    }

    pub fn way(self) -> DeviceWay {
        match self {
            Self::Here(_) => DeviceWay::ThisComputer,
            Self::Outside(_) => DeviceWay::Network,
        }
    }
}
