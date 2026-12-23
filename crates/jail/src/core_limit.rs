//! What becomes of a process of a jail, or of what starts it, that crashes.
//!
//! The kernel hands it to what `kernel.core_pattern` names, outside the jail and past its end:
//! the environment, the command line and the memory. How far a core limit stops that depends on
//! the pattern's first byte (`fs/coredump.c`). Each row was run on Linux 7.3.6 in a virtual machine
//! of its own, with limits of 0, 1 and none:
//!
//! | `core_pattern` | limit 1 | limit 0 |
//! |---|---|---|
//! | `\|program` (systemd-coredump, apport) | nothing | **the whole process** |
//! | `@/socket`, `@@/socket` (systemd-coredumpd) | **the whole process** | **the whole process** |
//! | a file's name, relative or absolute, or empty | nothing | nothing |
//!
//! `%` fields only fill in a name. So the limit is 1 byte wherever it can be, and whether that is
//! enough on this host is a question of its own, for whoever gives a jail a secret.
//!
//! In every row the kernel's own log may get a line with the crashed program's name, which the
//! program chooses: 15 bytes of it, at any limit.

use std::io;
use std::path::Path;

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// What the kernel does with a process that crashes, one line. Anyone may read it.
const PATTERN: &str = "/proc/sys/kernel/core_pattern";

/// Sets this process's core limit, which every process it starts inherits, to 1 byte, soft and
/// hard, and reads it back. One whose hard limit is 0 already cannot raise it and stays there.
/// Neither is a promise that a crash leaves nothing: [`crashes_leave_nothing`] says that.
///
/// It changes the calling process for good, not only what it starts.
pub fn lower_core_limit() -> io::Result<()> {
    let to = |bytes| Rlimit {
        current: Some(bytes),
        maximum: Some(bytes),
    };
    // Inside the jail the filter answers without setting anything, so what is read back counts.
    let set = setrlimit(Resource::Core, to(1));
    let now = getrlimit(Resource::Core);
    if now == to(1) || now == to(0) {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the core limit is {now:?} and cannot be lowered to 1 byte{}",
        set.err().map_or(String::new(), |e| format!(": {e}")),
    )))
}

/// Whether, on this host as it is now, a process with the limit [`lower_core_limit`] can reach
/// from here hands nothing of itself to anyone when it crashes. If not, the error says what the
/// owner can change.
pub fn crashes_leave_nothing() -> Result<(), String> {
    judge(
        &read(Path::new(PATTERN))?,
        getrlimit(Resource::Core).maximum,
    )
}

fn read(at: &Path) -> Result<Vec<u8>, String> {
    let mut pattern = std::fs::read(at).map_err(|e| {
        let at = at.display();
        format!("cannot read {at}, which says what becomes of a program that crashes: {e}")
    })?;
    pattern.pop_if(|last| *last == b'\n');
    Ok(pattern)
}

/// `hard` is the most the core limit can be, `None` for no bound.
fn judge(pattern: &[u8], hard: Option<u64>) -> Result<(), String> {
    let why = match pattern.first() {
        None | Some(b'/' | b'%' | b'.' | b'_' | b'-' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z') => {
            return Ok(());
        }
        Some(b'|') if hard != Some(0) => return Ok(()),
        Some(b'|') => {
            "to that program unless its core limit is 1 byte, and the hard limit here is 0, which \
             it cannot raise. In a system unit, set LimitCORE=1. For a user's unit, which cannot \
             raise it, or a login, raise the core line in /etc/security/limits.conf or limits.d \
             or, with none there, set LimitCORE=infinity in a drop-in of user@.service. Then \
             restart the user's manager, user@UID.service, or the computer"
        }
        Some(b'@') => {
            "over that socket whatever its core limit. If systemd set it, turn that off with \
             `sudo systemctl disable --now systemd-coredumpd.service`; if not, turn off what did. \
             It must then start with | or name a file"
        }
        // Linux 7.3.6 takes it for a file's name, as an older one took `@`.
        Some(_) => {
            "in a way this program does not know, so it counts as unsafe. Set it to a program, \
             with | first, or to a file's name"
        }
    };
    Err(format!(
        "a crash would leave the bot's environment and memory outside its jail: {PATTERN} is \
         `{}`, and the kernel hands a crashed program {why}",
        pattern.escape_ascii()
    ))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::{judge, read};

    const SAFE: &str = "";
    const LIMIT: &str = "In a system unit, set LimitCORE=1. For a user's unit";
    const SOCKET: &str = "systemctl disable --now systemd-coredumpd.service";
    const UNKNOWN: &str = "does not know";

    #[test]
    fn each_form_of_the_pattern_is_judged_with_the_limit() {
        // The pattern, then what is said with a hard limit of 1 or more, and with one of 0.
        let forms = [
            ("|/usr/lib/systemd/systemd-coredump %P %u", SAFE, LIMIT),
            ("|/usr/share/apport/apport -p%p", SAFE, LIMIT),
            ("|", SAFE, LIMIT),
            ("@@/run/systemd/coredumpd/kernel", SOCKET, SOCKET),
            ("@/run/crashes", SOCKET, SOCKET),
            ("@/run/crashes.%p", SOCKET, SOCKET),
            ("@", SOCKET, SOCKET),
            ("@@@relative", SOCKET, SOCKET),
            ("", SAFE, SAFE),
            ("core", SAFE, SAFE),
            ("core.%e.%p", SAFE, SAFE),
            ("%e.core", SAFE, SAFE),
            ("/var/crash/core.%p", SAFE, SAFE),
            ("./core", SAFE, SAFE),
            ("core|@", SAFE, SAFE),
            (" |/usr/bin/handler", UNKNOWN, UNKNOWN),
            ("!later", UNKNOWN, UNKNOWN),
            ("\u{e9}", UNKNOWN, UNKNOWN),
        ];
        for (pattern, lowered, stuck_at_0) in forms {
            for (hard, expected) in [
                (None, lowered),
                (Some(4096), lowered),
                (Some(1), lowered),
                (Some(0), stuck_at_0),
            ] {
                let said = judge(pattern.as_bytes(), hard).err().unwrap_or_default();
                assert_eq!(said.is_empty(), expected.is_empty(), "{pattern:?} {hard:?}");
                assert!(said.contains(expected), "{pattern:?} {hard:?}: {said}");
            }
        }
    }

    #[test]
    fn a_pattern_that_cannot_be_read_is_an_error() {
        let file = std::env::temp_dir().join(format!("jail-pattern-{}", std::process::id()));
        std::fs::write(&file, "core\n").expect("write");
        let readable = read(&file);
        let closed = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(&file, closed).expect("chmod");
        let closed = read(&file);
        std::fs::remove_file(&file).expect("remove");
        assert_eq!(readable.as_deref(), Ok(b"core".as_slice()));
        // Root reads a file of any mode.
        if !rustix::process::geteuid().is_root() {
            let why = closed.expect_err("mode 000");
            assert!(why.contains("cannot read"), "{why}");
        }
        assert!(read(&file).is_err(), "a file that is not there");
    }
}
