//! Each exit's decision log: what the bot asked for and where it went. Never a header, a query, or
//! a body, since those can carry secrets.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use http::{Method, Uri};

use crate::route::Route;

/// A logged path is cut to this many bytes.
pub const LOGGED_PATH_LEN: usize = 80;
const LOGGED_METHOD_LEN: usize = 16;
/// The log keeps this many decisions, the newest last.
pub const DECISIONS_KEPT: usize = 1024;

/// One request and where it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub route: Route,
    pub method: String,
    /// The path without its query, cut to [`LOGGED_PATH_LEN`] bytes.
    pub path: String,
}

#[derive(Default)]
pub(crate) struct DecisionLog(Mutex<VecDeque<Decision>>);

impl DecisionLog {
    pub(crate) fn record(&self, route: Route, method: &Method, uri: &Uri) {
        let decision = Decision {
            route,
            method: cut(method.as_str(), LOGGED_METHOD_LEN),
            path: cut(uri.path(), LOGGED_PATH_LEN),
        };
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if log.len() == DECISIONS_KEPT {
            log.pop_front();
        }
        log.push_back(decision);
    }

    pub(crate) fn snapshot(&self) -> Vec<Decision> {
        let log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log.iter().cloned().collect()
    }
}

/// The first `len` bytes of `text`, ending on a character boundary.
fn cut(text: &str, len: usize) -> String {
    let mut end = text.len().min(len);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}
