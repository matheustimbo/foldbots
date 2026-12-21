//! The launcher's chain of processes as a local user on the host sees it: each process by its
//! role, and whether its command line or environment holds a needle. Nothing read is printed or
//! kept: only booleans leave this module.

use std::fs;
use std::path::PathBuf;

/// What a process of the chain is, from its name and its parent's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Launcher,
    /// The bubblewrap that makes the launcher's namespace, and its first process there.
    NamespaceBwrap,
    InnerHalf,
    Filter,
    /// `fusermount3`, which the filter starts to mount and which stays to unmount.
    FuseHelper,
    /// The jail's bubblewrap.
    JailBwrap,
    Entry,
    /// The provider and whatever it starts.
    Provider,
    Unknown,
}

pub const ROLES: [Role; 8] = [
    Role::Launcher,
    Role::NamespaceBwrap,
    Role::InnerHalf,
    Role::Filter,
    Role::FuseHelper,
    Role::JailBwrap,
    Role::Entry,
    Role::Provider,
];

fn role(name: &str, parent: Role) -> Role {
    match (parent, name) {
        (Role::Launcher | Role::NamespaceBwrap, "bwrap") => Role::NamespaceBwrap,
        (Role::NamespaceBwrap, "foldbots-launch") => Role::InnerHalf,
        (Role::InnerHalf, "foldbots-gitfil") => Role::Filter,
        (Role::Filter, "fusermount3") => Role::FuseHelper,
        (Role::InnerHalf | Role::JailBwrap, "bwrap") => Role::JailBwrap,
        (Role::JailBwrap, "jail-entry") => Role::Entry,
        (Role::Entry | Role::Provider, _) => Role::Provider,
        _ => Role::Unknown,
    }
}

pub struct Process {
    pub pid: u32,
    pub role: Role,
}

fn parent_and_name(pid: u32) -> Option<(u32, String)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (head, after) = stat.rsplit_once(')')?;
    let name = head.split_once('(')?.1.to_owned();
    let parent = after.split_whitespace().nth(1)?.parse().ok()?;
    Some((parent, name))
}

/// The launcher at `launcher` and every process below it, each with its role.
pub fn chain(launcher: u32) -> Vec<Process> {
    let mut found = vec![Process {
        pid: launcher,
        role: Role::Launcher,
    }];
    let mut grew = true;
    while grew {
        grew = false;
        for entry in fs::read_dir("/proc").expect("/proc").flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            if found.iter().any(|p| p.pid == pid) {
                continue;
            }
            let Some((parent, name)) = parent_and_name(pid) else {
                continue;
            };
            if let Some(parent) = found.iter().find(|p| p.pid == parent).map(|p| p.role) {
                found.push(Process {
                    pid,
                    role: role(&name, parent),
                });
                grew = true;
            }
        }
    }
    found
}

/// What one process shows of each needle: in its command line, and in its environment when the
/// host can read it (`None` when it cannot).
pub struct Seen {
    pub role: Role,
    pub cmdline: Vec<bool>,
    pub environ: Option<Vec<bool>>,
}

fn holds(text: &[u8], needle: &str) -> bool {
    text.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// Reads the command line and environment of every process of `chain`, and keeps only whether
/// each needle is there.
pub fn seen(chain: &[Process], needles: &[String]) -> Vec<Seen> {
    chain
        .iter()
        .map(|process| {
            let dir = PathBuf::from(format!("/proc/{}", process.pid));
            let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
            let environ = fs::read(dir.join("environ")).ok();
            Seen {
                role: process.role,
                cmdline: needles.iter().map(|n| holds(&cmdline, n)).collect(),
                environ: environ.map(|e| needles.iter().map(|n| holds(&e, n)).collect()),
            }
        })
        .collect()
}
