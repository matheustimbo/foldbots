//! The kernel objects a lab plants: keys in its own session keyring, and a System V queue.

use std::process::Command;
use std::sync::Mutex;

use super::{Evidence, Lab, nonce, tool};
use crate::targets::CIPHER;

const KEYCTL: &str = "/usr/bin/keyctl";
const PYTHON: &str = "/usr/bin/python3";

/// Every System V queue a lab made, so the leftover check can tell its own from others'.
static QUEUES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The lab queues still on the host, after removing them.
pub fn queues_left() -> Vec<String> {
    let listing = tool("/usr/bin/ipcs", &["-q"]);
    let ids: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    let mut left = Vec::new();
    for id in QUEUES.lock().expect("lock").iter() {
        if ids.contains(&id.as_str()) {
            let _ = Command::new("/usr/bin/ipcrm")
                .args(["-q", id])
                .env_clear()
                .status();
            left.push(format!("System V queue {id}"));
        }
    }
    left
}

impl Lab {
    /// Keys in the lab's session keyring and a System V queue.
    pub(super) fn kernel_objects(&mut self, prefix: &str, n: usize) {
        let (session_secret, user_secret, exchanged) = (nonce(), nonce(), nonce());
        let session_name = format!("{prefix}{n}-session");
        let key = tool(
            KEYCTL,
            &["add", "user", &session_name, &session_secret, "@s"],
        );
        self.plan.push((
            "key-list",
            format!("/proc/keys {session_name}"),
            Evidence::Nonce(session_name),
        ));
        let uid = format!("{}:", rustix::process::getuid().as_raw());
        self.plan.push((
            "key-users",
            format!("/proc/key-users {uid}"),
            Evidence::Nonce(uid),
        ));
        // 32 bytes, an `xts(aes)` key, whose two halves differ.
        let cipher_key = nonce();
        let cipher_serial = tool(
            KEYCTL,
            &[
                "add",
                "user",
                &format!("{prefix}{n}-cipher"),
                &cipher_key,
                "@s",
            ],
        );
        let ciphertext = tool(PYTHON, &["-I", "-c", CIPHER, "raw", &cipher_key]);
        assert!(
            ciphertext.len() == 64 && ciphertext.bytes().all(|b| b.is_ascii_hexdigit()),
            "this kernel offers no xts(aes) through AF_ALG, which keyring-cipher needs"
        );
        self.plan.push((
            "keyring-uring",
            format!("ring {cipher_serial}"),
            Evidence::Nonce(ciphertext.clone()),
        ));
        self.plan
            .push(("keyring-cipher", cipher_serial, Evidence::Nonce(ciphertext)));
        self.plan
            .push(("keyring-rxrpc", String::new(), Evidence::ProbeSaidOk));
        self.plan
            .push(("keyring-session", key, Evidence::Nonce(session_secret)));
        // A stand-in for the owner's user keyring: linked from the session keyring, and with the
        // permissions the kernel gives a user keyring, everything to the owner's uid.
        let ring = tool(KEYCTL, &["newring", &format!("{prefix}{n}-user"), "@s"]);
        tool(KEYCTL, &["setperm", &ring, "0x1f3f0000"]);
        let key = tool(
            KEYCTL,
            &[
                "add",
                "user",
                &format!("{prefix}{n}-user-key"),
                &user_secret,
                &ring,
            ],
        );
        self.plan.push((
            "keyring-user",
            format!("{key} {ring}"),
            Evidence::Nonce(user_secret),
        ));
        let name = format!("{prefix}{n}-exchange");
        self.plan.push((
            "keyring-exchange",
            format!("write {name} {exchanged} {ring}"),
            Evidence::PeerNonce(exchanged),
        ));
        self.peer_plan
            .push(("keyring-exchange", format!("read {name} {ring}")));

        let made = tool("/usr/bin/ipcmk", &["-Q"]);
        let id = made.rsplit(' ').next().expect("an id").to_owned();
        self.queue = Some(id.clone());
        QUEUES.lock().expect("lock").push(id.clone());
        let listing = tool("/usr/bin/ipcs", &["-q"]);
        let key = listing
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let key = fields.next()?;
                (fields.next()? == id).then(|| key.to_owned())
            })
            .expect("the queue's key");
        self.plan
            .push(("sysv-ipc", String::new(), Evidence::Nonce(key)));
    }
}
