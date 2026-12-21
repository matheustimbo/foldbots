//! Each exit's decision log: what the bot asked for, where it went, and why a model call was
//! refused. Never a header, a query, or a body, since those can carry secrets.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use http::{Method, Uri};

use crate::judge::Refusal;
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
    /// Why the model call was refused, when it was: a rule and names from the exit's own tables.
    pub refusal: Option<Refusal>,
}

/// One decision's place in the log, to add its refusal once the body is judged.
#[derive(Clone, Copy)]
pub(crate) struct Entry(u64);

#[derive(Default)]
pub(crate) struct DecisionLog(Mutex<Log>);

#[derive(Default)]
struct Log {
    next: u64,
    kept: VecDeque<(u64, Decision)>,
}

impl DecisionLog {
    pub(crate) fn record(&self, route: Route, method: &Method, uri: &Uri) -> Entry {
        let decision = Decision {
            route,
            method: cut(method.as_str(), LOGGED_METHOD_LEN),
            path: cut(uri.path(), LOGGED_PATH_LEN),
            refusal: None,
        };
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if log.kept.len() == DECISIONS_KEPT {
            log.kept.pop_front();
        }
        let entry = log.next;
        log.next += 1;
        log.kept.push_back((entry, decision));
        Entry(entry)
    }

    /// Adds `refusal` to the decision at `entry`, if the log still keeps it.
    pub(crate) fn refuse(&self, entry: Entry, refusal: Refusal) {
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, decision)) = log.kept.iter_mut().rev().find(|(n, _)| *n == entry.0) {
            decision.refusal = Some(refusal);
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<Decision> {
        let log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log.kept
            .iter()
            .map(|(_, decision)| decision.clone())
            .collect()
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
