//! `foldbots-gitfilter --project DIR --bot-git DIR --mount DIR [--protect PATH]...
//! [--entry-ttl SECS] [--attr-ttl SECS]`, or `foldbots-gitfilter --args-on-stdin` with the same
//! arguments on standard input ([`gitfilter::ARGS_ON_STDIN`]).
//!
//! Serves the project at the mount point through the filter, with the bot's git directory as its
//! `.git`. Prints `ready <mount point>` once the mount is live, runs until SIGTERM, SIGINT or
//! SIGHUP, then unmounts and exits 0. A stop signal that arrives while mounting ends the daemon
//! the same way, without the ready line. After a stop signal every request fails, and the daemon
//! ends within [`gitfilter::limits::STOP_DEADLINE`] even while a process holds the mount. Any
//! failure exits 1 with one plain line on stderr.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gitfilter::limits::STOP_DEADLINE;
use gitfilter::policy::ProjectPath;
use gitfilter::{ARGS_END, ARGS_ON_STDIN};
use gitfilter::{Settings, mount};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

fn main() -> ExitCode {
    // A panic must never leave the mount served without the policy: the process ends at once,
    // and the mount helper's watcher removes the mount.
    std::panic::set_hook(Box::new(|info| {
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        eprintln!("foldbots-gitfilter: internal error{at}");
        std::process::abort();
    }));
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("foldbots-gitfilter: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut settings = parse(arguments()?.into_iter())?;
    let mut signals = Signals::new([SIGTERM, SIGINT, SIGHUP])
        .map_err(|err| format!("cannot watch signals: {err}"))?;
    // The owner's umask, read once. The daemon itself keeps none, and takes the owner's from
    // every mode the bot asks for.
    settings.umask = rustix::process::umask(rustix::fs::Mode::empty()).bits();
    let stopping = Arc::new(AtomicBool::new(false));
    let mut session = mount(&settings, Arc::clone(&stopping)).map_err(|err| err.to_string())?;
    if signals.pending().next().is_some() {
        // Stopped while mounting: the session unmounts as it goes.
        drop(session);
        return Ok(());
    }
    let mut unmounter = session.unmount_callable();
    let stopping_seen = Arc::clone(&stopping);
    std::thread::Builder::new()
        .name("signals".to_string())
        .spawn(move || {
            if signals.forever().next().is_none() {
                return;
            }
            stopping.store(true, Ordering::SeqCst);
            // A process that holds a file or folder on the mount keeps the session open after
            // the lazy unmount. The deadline ends the daemon then, which ends every request.
            let _ = std::thread::Builder::new()
                .name("deadline".to_string())
                .spawn(|| {
                    std::thread::sleep(STOP_DEADLINE);
                    std::process::exit(0);
                });
            if let Err(err) = unmounter.unmount() {
                eprintln!("foldbots-gitfilter: cannot unmount: {err}");
                std::process::exit(1);
            }
        })
        .map_err(|err| format!("cannot start the signal thread: {err}"))?;
    // A stop signal may have come since the check above: then the mount is going, and saying it
    // is ready would be wrong.
    if !stopping_seen.load(Ordering::SeqCst) {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "ready {}", settings.mountpoint.display());
        let _ = out.flush();
    }
    session
        .run()
        .map_err(|err| format!("the filesystem stopped: {err}"))
}

/// The daemon's arguments: its command line's, or with [`ARGS_ON_STDIN`] alone there, those on
/// its standard input, which is `/dev/null` once they are read.
fn arguments() -> Result<Vec<OsString>, String> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args != [OsStr::new(ARGS_ON_STDIN)] {
        return Ok(args);
    }
    let mut list = Vec::new();
    std::io::stdin()
        .lock()
        .read_to_end(&mut list)
        .map_err(|err| format!("cannot read the arguments on standard input: {err}"))?;
    let null = std::fs::File::open("/dev/null").map_err(|err| format!("/dev/null: {err}"))?;
    rustix::stdio::dup2_stdin(&null)
        .map_err(|err| format!("cannot put /dev/null on standard input: {err}"))?;
    from_list(&list)
}

/// The arguments in `list`, each followed by a NUL, the last one [`ARGS_END`].
fn from_list(list: &[u8]) -> Result<Vec<OsString>, String> {
    let cut = || format!("the arguments on standard input do not end with {ARGS_END}: cut short");
    let body = list.strip_suffix(&[0]).ok_or_else(cut)?;
    let mut args: Vec<OsString> = body
        .split(|byte| *byte == 0)
        .map(|arg| OsString::from_vec(arg.to_vec()))
        .collect();
    if args.pop().as_deref() != Some(OsStr::new(ARGS_END)) {
        return Err(cut());
    }
    Ok(args)
}

const USAGE: &str = "usage: foldbots-gitfilter --project DIR --bot-git DIR --mount DIR [--protect PATH]... [--entry-ttl SECS] [--attr-ttl SECS]";

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Settings, String> {
    let mut project = None;
    let mut bot_git = None;
    let mut mountpoint = None;
    let mut protected = Vec::new();
    let mut entry_ttl = Duration::from_secs(1);
    let mut attr_ttl = Duration::from_secs(1);
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{} needs a value. {USAGE}", flag.to_string_lossy()))
        };
        match flag.to_str() {
            Some("--project") => project = Some(PathBuf::from(value()?)),
            Some("--bot-git") => bot_git = Some(PathBuf::from(value()?)),
            Some("--mount") => mountpoint = Some(PathBuf::from(value()?)),
            Some("--protect") => {
                let path = value()?;
                protected.push(ProjectPath::parse(&path).ok_or_else(|| {
                    format!(
                        "--protect takes a plain path relative to the project, not {}",
                        path.to_string_lossy()
                    )
                })?);
            }
            Some("--entry-ttl") => entry_ttl = seconds(&value()?)?,
            Some("--attr-ttl") => attr_ttl = seconds(&value()?)?,
            _ => {
                return Err(format!(
                    "unknown argument {}. {USAGE}",
                    flag.to_string_lossy()
                ));
            }
        }
    }
    Ok(Settings {
        project: project.ok_or_else(|| format!("--project is required. {USAGE}"))?,
        bot_git: bot_git.ok_or_else(|| format!("--bot-git is required. {USAGE}"))?,
        mountpoint: mountpoint.ok_or_else(|| format!("--mount is required. {USAGE}"))?,
        protected,
        entry_ttl,
        attr_ttl,
        umask: 0o022,
    })
}

fn seconds(value: &OsString) -> Result<Duration, String> {
    value
        .to_str()
        .and_then(|text| text.parse::<f64>().ok())
        .and_then(|secs| Duration::try_from_secs_f64(secs).ok())
        .filter(|ttl| *ttl <= Duration::from_secs(3600))
        .ok_or_else(|| {
            format!(
                "a cache time is seconds from 0 to 3600, not {}",
                value.to_string_lossy()
            )
        })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::from_list;

    #[test]
    fn arguments_on_standard_input_end_with_the_end_mark_or_are_refused() {
        let whole = b"--project\0/p\0--protect\0t.json\0--end\0";
        assert_eq!(
            from_list(whole).expect("whole"),
            ["--project", "/p", "--protect", "t.json"].map(OsString::from)
        );
        for at in 0..whole.len() {
            assert!(from_list(&whole[..at]).is_err(), "cut at {at}");
        }
        assert_eq!(from_list(b"--end\0").expect("none"), Vec::<OsString>::new());
        assert!(
            from_list(b"--project\0--end\0/p\0").is_err(),
            "end mark not last"
        );
    }
}
