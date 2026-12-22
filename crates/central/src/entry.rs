//! How a device gets in over HTTP: the bodies of `POST /pair` and `POST /session`, and the credential
//! in the headers. A credential is hashed as soon as it is read.

use crate::http::{Answer, json, refusal};
use crate::links::Hash;
use crate::origin::port_of;
use crate::space::digest;
use client_contract::bounds::DEVICE_TOKEN_LENGTH;
use client_contract::{EntryRefusal, EntryRefused};
use hyper::body::{Body, Incoming};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::{Response, StatusCode};
use std::future::poll_fn;
use std::pin::Pin;
use std::time::Duration;

/// What the door refuses over HTTP, and why.
pub(crate) type Refused = (StatusCode, &'static str);

const TOO_LARGE: Refused = (StatusCode::PAYLOAD_TOO_LARGE, "the body is too long");

/// Reads a body of at most `most` bytes. One that says it is longer is refused before it is read.
pub(crate) async fn read(mut body: Incoming, most: usize) -> Result<String, Refused> {
    if body.size_hint().lower() > most as u64 {
        return Err(TOO_LARGE);
    }
    let unread = (StatusCode::BAD_REQUEST, "the body did not come whole");
    let mut bytes = Vec::new();
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        // What a trailer says is not read.
        if let Ok(data) = frame.map_err(|_| unread)?.into_data() {
            if bytes.len() + data.len() > most {
                return Err(TOO_LARGE);
            }
            bytes.extend_from_slice(&data);
        }
    }
    String::from_utf8(bytes).map_err(|_| (StatusCode::BAD_REQUEST, "the body is not text"))
}

/// The answer that does not let a device in, with the status its reason has in the contract.
pub(crate) fn refuse(reason: EntryRefusal) -> Response<Answer> {
    let status = match reason {
        EntryRefusal::LinkUnknown => StatusCode::NOT_FOUND,
        EntryRefusal::LinkUsed | EntryRefusal::LinkExpired => StatusCode::GONE,
        EntryRefusal::TooManyDevices => StatusCode::CONFLICT,
        EntryRefusal::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
        EntryRefusal::Invalid | EntryRefusal::Unknown(_) => StatusCode::BAD_REQUEST,
        EntryRefusal::NotPaired | EntryRefusal::DeviceRemoved | EntryRefusal::DeviceExpired => {
            StatusCode::UNAUTHORIZED
        }
    };
    json(status, &EntryRefused { reason })
}

/// Too many requests wait, or the service could not hear this one through. It says nothing of the
/// device.
pub(crate) fn busy() -> Response<Answer> {
    let why = "the service cannot take this now: send it again";
    refusal(StatusCode::SERVICE_UNAVAILABLE, why)
}

/// A credential as a request carried it. It has no `Debug`.
pub(crate) struct Carried<'a> {
    token: &'a str,
    pub hash: Hash,
}

/// The name of the service's cookie. A browser shares its cookies between the ports of a host, so the
/// port is in the name: two services of one computer do not take each other's.
fn cookie_name(host: &str) -> String {
    format!("foldbots-{}", port_of(host))
}

/// The credentials in the headers. A cookie counts only in a request of a page, which carries an
/// `Origin` the door has judged, and `Authorization` only in one of no page: a stolen token is of no use
/// inside one. Another program of this computer can set a second cookie of that name, so each counts.
pub(crate) fn carried<'a>(headers: &'a HeaderMap, host: &str) -> Vec<Carried<'a>> {
    let read = |name| {
        let all = headers.get_all(name).iter();
        all.filter_map(|value| value.to_str().ok())
    };
    let tokens: Vec<&str> = if headers.contains_key(header::ORIGIN) {
        let name = cookie_name(host);
        read(header::COOKIE)
            .flat_map(|cookies| cookies.split(';'))
            .filter_map(|cookie| cookie.trim().split_once('='))
            .filter(|(found, _)| *found == name)
            .map(|(_, token)| token)
            .collect()
    } else {
        read(header::AUTHORIZATION)
            .filter_map(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token.trim())
            .collect()
    };
    let fits = |token: &&str| token.len() == DEVICE_TOKEN_LENGTH;
    let carried = |token: &'a str| Carried {
        token,
        hash: digest(token.as_bytes()),
    };
    tokens.into_iter().filter(fits).map(carried).collect()
}

/// Gives a browser its credential, or the same one again for its whole life. No script can read it.
pub(crate) fn set_cookie(answer: &mut Response<Answer>, host: &str, token: &str, life: Duration) {
    let (name, life) = (cookie_name(host), life.as_secs());
    let cookie = format!("{name}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={life}");
    if let Ok(mut cookie) = HeaderValue::from_str(&cookie) {
        cookie.set_sensitive(true);
        answer.headers_mut().insert(header::SET_COOKIE, cookie);
    }
}

impl Carried<'_> {
    /// Sets the same cookie again.
    pub fn renew(&self, answer: &mut Response<Answer>, host: &str, life: Duration) {
        set_cookie(answer, host, self.token, life);
    }
}
