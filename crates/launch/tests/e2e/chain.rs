//! What passes along the launcher's chain of processes (the launcher, its namespace's
//! bubblewrap, its inner half, the filter, the jail's bubblewrap, the entry) and what must not:
//! the provider's standard input and output pass; descriptors, command lines and environments
//! of the chain do not reach the provider.

use std::fs;
use std::time::Duration;

use crate::lab::{Lab, finish, nonce, text};

/// The provider reads the launcher's standard input and writes to its standard output and
/// error, as a provider that talks over stdio does. The jail's filter goes to bubblewrap on a
/// descriptor of its own.
pub fn stdio_passes_through() {
    let lab = Lab::new();
    let input = lab.root.join("tmp/input");
    let payload = format!("{{\"jsonrpc\":\"2.0\",\"id\":\"{}\"}}\n", nonce());
    fs::write(&input, &payload).expect("the input");
    let mut command = lab.launch(&["-c", "cat; echo end; echo to-stderr >&2"]);
    command.stdin(fs::File::open(&input).expect("the input"));
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        out.stdout == format!("{payload}end\n").as_bytes(),
        "the provider's output is its input and `end`"
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("to-stderr"),
        "the provider's standard error reaches the launcher's"
    );
}
