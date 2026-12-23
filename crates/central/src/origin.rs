//! What a browser says about where a page comes from, and what it calls this service.

use client_contract::Text;
use client_contract::bounds::SERVICE_ADDRESS_MAX;
use serde::Deserialize;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

/// A web origin exactly as a browser sends it, such as `http://127.0.0.1:5173`.
///
/// One a browser never sends would only look like it lets a page in, so it is not taken: another
/// scheme than `http` and `https`, a final slash or dot, a capital, the scheme's own port. `null`
/// is every sandboxed page's, so it names no one.
///
/// The one of the configuration is the service's [`Address`] outside this computer. That of its page on this
/// computer the service knows from `Host`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Origin(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "not an origin: write http://host or https://host, with :port when it is not the scheme's own, and nothing after"
)]
pub struct NotAnOrigin;

impl Origin {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Origin {
    type Err = NotAnOrigin;
    fn from_str(text: &str) -> Result<Self, NotAnOrigin> {
        let host_and_port = |(scheme, rest): (&str, &str)| {
            let own_port = match scheme {
                "http" => 80,
                "https" => 443,
                _ => return None,
            };
            let (host, port) = split_port(rest)?;
            (port != Some(own_port) && is_browsers_host(host)).then_some(())
        };
        text.split_once("://")
            .and_then(host_and_port)
            .map(|()| Self(text.to_owned()))
            .ok_or(NotAnOrigin)
    }
}

impl TryFrom<String> for Origin {
    type Error = NotAnOrigin;
    fn try_from(text: String) -> Result<Self, NotAnOrigin> {
        text.parse()
    }
}

/// The one name by which other devices call the service: `https://machine.example-tailnet.ts.net`.
///
/// It is an [`Origin`], and more: over `https`, and a whole name. An IP address, a name with no dot and the
/// loopback's are none, since other devices never get in by one of those.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Address(Text<SERVICE_ADDRESS_MAX>);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "`address` is not the address other devices call: write https:// and the computer's whole name in small letters, as in https://machine.example-tailnet.ts.net, with :port only when it is not 443, and nothing after"
)]
pub struct NotAnAddress;

impl Address {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub(crate) fn text(&self) -> &Text<SERVICE_ADDRESS_MAX> {
        &self.0
    }

    /// The host, and the port when it is not 443: what a browser sends as `Host`.
    pub(crate) fn authority(&self) -> &str {
        self.as_str().trim_start_matches("https://")
    }

    /// Whether a request's `Host` is this one. A browser leaves port 443 out, and another client may not.
    pub(crate) fn is_host(&self, host: &str) -> bool {
        let own = self.authority();
        host == own || (port_of(own).is_none() && host.strip_suffix(":443") == Some(own))
    }
}

impl FromStr for Address {
    type Err = NotAnAddress;
    fn from_str(text: &str) -> Result<Self, NotAnAddress> {
        let origin: Origin = text.parse().map_err(|_| NotAnAddress)?;
        let host = origin
            .as_str()
            .strip_prefix("https://")
            .and_then(split_port)
            .map(|(host, _)| host);
        let is_name = |host: &str| {
            host.contains('.') && !host.starts_with('[') && host.parse::<Ipv4Addr>().is_err()
        };
        if !host.is_some_and(is_name) {
            return Err(NotAnAddress);
        }
        Text::new(text).map(Self).map_err(|_| NotAnAddress)
    }
}

impl TryFrom<String> for Address {
    type Error = NotAnAddress;
    fn try_from(text: String) -> Result<Self, NotAnAddress> {
        text.parse()
    }
}

/// The host, and the port when one is written, as a browser writes it: digits, no zero before.
fn split_port(text: &str) -> Option<(&str, Option<u16>)> {
    // An IPv6 address holds colons of its own, inside its brackets.
    match text
        .rsplit_once(':')
        .filter(|(_, port)| !port.ends_with(']'))
    {
        None => Some((text, None)),
        Some((host, written)) => {
            let port: u16 = written.parse().ok()?;
            (port > 0 && port.to_string() == written).then_some((host, Some(port)))
        }
    }
}

/// The port written in a `Host`. None when a browser called the scheme's own.
pub(crate) fn port_of(host: &str) -> Option<u16> {
    split_port(host).and_then(|(_, port)| port)
}

fn ipv6(host: &str) -> Option<Ipv6Addr> {
    host.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
}

fn is_browsers_host(host: &str) -> bool {
    if host.starts_with('[') {
        return ipv6(host).is_some_and(|ip| format!("[{ip}]") == host);
    }
    let last = host.rsplit('.').next().unwrap_or_default();
    if !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()) {
        return host.parse::<Ipv4Addr>().is_ok();
    }
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    host.split('.')
        .all(|label| !label.is_empty() && label.bytes().all(plain))
}

/// Whether a request's `Host` names this machine's loopback: `localhost`, or a loopback address.
pub(crate) fn is_loopback_host(text: &str) -> bool {
    split_port(text).is_some_and(|(host, _)| {
        host.eq_ignore_ascii_case("localhost")
            || ipv6(host).is_some_and(|ip| ip.is_loopback())
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_taken_only_as_a_browser_writes_it() {
        for good in [
            "http://127.0.0.1:5173",
            "http://localhost",
            "https://app.example:8443",
            "http://[::1]:5173",
            "https://xn--caf-dma.example",
        ] {
            assert_eq!(good.parse::<Origin>().expect("an origin").as_str(), good);
        }
        for bad in [
            "",
            "null",
            "*",
            "http://*",
            "http://",
            "foo://bar",
            "file://",
            "HTTP://a",
            "http://A",
            "http://a/",
            "http://a?b",
            "http://a@b",
            "http://a b",
            "http://a.",
            "http://a..b",
            "http://:80",
            "http://:5173",
            "http://a:",
            "http://a:80",
            "https://a:443",
            "http://a:0",
            "http://a:080",
            "http://a:+81",
            "http://a:65536",
            "http://1.2.3",
            "http://[::1",
            "http://[0:0::1]",
            "http://[::1]5173",
        ] {
            assert!(bad.parse::<Origin>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn only_a_name_of_the_loopback_is_the_services_host() {
        for good in [
            "127.0.0.1:4100",
            "127.0.0.1",
            "127.1.2.3:1",
            "localhost:4100",
            "LocalHost",
            "[::1]:4100",
        ] {
            assert!(is_loopback_host(good), "{good}");
        }
        for bad in [
            "",
            "evil.example:4100",
            "localhost.evil.example",
            "127.0.0.1.evil.example",
            "192.168.0.1:4100",
            "0.0.0.0:4100",
            "user@localhost",
            "localhost:x",
            "[::2]:4100",
            "::1",
        ] {
            assert!(!is_loopback_host(bad), "{bad}");
        }
    }
}
