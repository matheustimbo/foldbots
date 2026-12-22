//! Memory: what the launcher's filter of each bot's provider may take, held back before a bot runs.
//!
//! The launcher reads the engine's lines for a provider and judges them whole, outside the jail, so
//! a line the engine sends costs the host memory: at most [`PER_BOT`] for one provider process, the
//! longest line included. The filter keeps itself to that by the length of a line and of what it
//! remembers ([`launch::input`]), and `launch`'s own tests hold it there. A bot has one session at
//! a time, by the lock in its folder, so one such process.
//!
//! The service adds up those worst cases at start: it runs a bot only while the memory the kernel
//! says is available ([`room`]) holds one more, two bots about 352 MiB. The memory itself is
//! taken by the launchers, which the engine starts, not by this process.
//!
//! Not held back: a start that runs no turn, which may come beside a session and reads lines of
//! 1 MiB at most ([`launch::input::Filter::longest`]); what the provider itself takes in its jail;
//! and memory another program takes after the start.

/// One bot's worst case: one provider process's filter.
pub const PER_BOT: u64 = launch::input::RESERVED as u64;

/// The memory available for bots now, in bytes: what the kernel says a new program can take without
/// swapping. Zero when it cannot be read, so no bot runs.
pub fn room() -> u64 {
    left(std::fs::read_to_string("/proc/meminfo"))
}

fn left(meminfo: std::io::Result<String>) -> u64 {
    meminfo.ok().and_then(|text| available(&text)).unwrap_or(0)
}

/// `MemAvailable` of a `meminfo` text, in bytes.
fn available(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    let kib: u64 = line.trim().strip_suffix(" kB")?.trim().parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_available_memory_is_read_in_bytes_and_nothing_else_is_taken_for_it() {
        let text = "MemTotal:       10 kB\nMemFree:  5 kB\nMemAvailable:    7 kB\nCached: 1 kB\n";
        assert_eq!(super::available(text), Some(7 * 1024));
        for bad in [
            "",
            "MemFree: 5 kB\n",
            "MemAvailable: 7\n",
            "MemAvailable: x kB\n",
        ] {
            assert_eq!(super::available(bad), None, "{bad}");
            assert_eq!(super::left(Ok(bad.into())), 0, "{bad}: room for a bot");
        }
        let unread = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(super::left(Err(unread)), 0, "unread: room for a bot");
        assert!(super::room() > 0, "this host's");
    }

    /// The owner's number: 176 MiB for each provider process, about 352 for two bots.
    #[test]
    fn two_bots_hold_back_352_mib() {
        assert_eq!(2 * super::PER_BOT, 352 << 20);
    }
}
