//! The commands that ask a running service over its control socket: `pair`, `devices` and `remove`.
//! Every program that calls [`run`](crate::run) has them, and they name it as it named itself.

use crate::config::{Config, ConfigError};
use crate::control::{Order, SOCKET_NAME, Told, quoted};
use crate::private::{self, NotPrivate};
use crate::running::{self, Running, Unfit};
use client_contract::{ClientId, Device, DeviceWay};
use qrcodegen::{QrCode, QrCodeEcc};
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// The commands, each without the program before it and `--config` behind it.
pub const USAGE: [&str; 3] = ["pair", "devices", "remove <id> | --all"];

/// A command for a running service, as the command line gave it.
#[derive(Debug)]
pub struct Asked {
    /// What the owner types to run this program.
    program: String,
    which: Which,
    order: Order,
}

/// The service a command is for.
#[derive(Debug)]
enum Which {
    /// The one whose store this configuration names.
    Config(PathBuf),
    /// The one whose store is in this folder. It is where the socket is, so nothing that became of a file
    /// leads it elsewhere.
    Store(PathBuf),
    /// The one that runs.
    Found,
}

#[derive(Debug, thiserror::Error)]
pub enum AskError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    NotPrivate(#[from] NotPrivate),
    #[error("no service answers at {socket}. Start it first: {program} --config {config}", config = quoted(config))]
    NotRunning {
        socket: PathBuf,
        program: String,
        config: PathBuf,
    },
    #[error("no service answers at {socket}. See which one runs with: {program} devices")]
    NoneThere { socket: PathBuf, program: String },
    /// `why` the file did not lead to a service.
    #[error(
        "{why}. A service that was started with this file may still run. Ask it by its store:{others}"
    )]
    Elsewhere { why: String, others: String },
    #[error(
        "the list of the services that run: {0}. `--store <folder>` asks one without it, by the folder of its store"
    )]
    Unfit(#[from] Unfit),
    #[error(
        "no running service was found. Start it first: {program} --config <absolute path>. If it runs, say which it is: {program} {order} --store <the folder of its store>"
    )]
    NoneRuns { program: String, order: String },
    /// Each has the command to run.
    #[error("more than one service runs. Say which:{0}")]
    ManyRun(String),
    /// The same, and below a command why its service could not be asked.
    #[error("not every service that may run could be asked. Say which you mean:{0}")]
    Unsure(String),
    #[error("the control socket: {0}")]
    Socket(io::Error),
    #[error("the service closed the call: it is stopping, or has too many callers")]
    Closed,
    /// It never shows what the service said: that may hold a code.
    #[error("the service said something this command does not know: are both of one version?")]
    Unknown,
    #[error("the link's time is over, and no device used it. Run the command again for another")]
    Expired,
    #[error("a newer link took this one's place, and no device used it")]
    Replaced,
    #[error("the service stopped, and the link with it")]
    Stopped,
    #[error("there are as many devices as the space takes. Remove one first")]
    TooManyDevices,
    #[error("too many links in a minute. Wait, and run the command again")]
    TooManyLinks,
    #[error("no device has this id. See them with: {0} devices")]
    NotFound(String),
    #[error(
        "an update is being put in place, so every device stays for now. Run the command again in a moment"
    )]
    Updating,
    #[error("the service could not do it: its store failed, and it said why where it runs")]
    Failed,
    #[error("the output: {0}")]
    Output(io::Error),
}

/// Reads the command line. None when it names none of these commands, `Some(None)` when it names one
/// and says it wrong.
pub fn asked(program: &str, given: &[OsString]) -> Option<Option<Asked>> {
    let name = given.iter().enumerate().find_map(|(at, arg)| {
        let is_value = at > 0
            && ["--config", "--store"]
                .iter()
                .any(|flag| given[at - 1] == *flag);
        let name = arg.to_str().filter(|_| !is_value)?;
        ["pair", "devices", "remove"]
            .contains(&name)
            .then_some(name)
    })?;
    Some(parse(program, name, given))
}

fn parse(program: &str, name: &str, given: &[OsString]) -> Option<Asked> {
    let (mut which, mut all, mut words) = (Which::Found, false, vec![]);
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        match arg.to_str()? {
            flag @ ("--config" | "--store") => {
                let (Which::Found, path) = (which, PathBuf::from(given.next()?)) else {
                    return None;
                };
                which = match flag {
                    "--config" => Which::Config(path),
                    _ => Which::Store(path),
                };
            }
            "--all" => all = true,
            flag if flag.starts_with('-') => return None,
            word => words.push(word),
        }
    }
    let order = match (&words[..], all) {
        (["pair"], false) => Order::Pair,
        (["devices"], false) => Order::Devices,
        (["remove"], true) => Order::RemoveAll,
        (["remove", id], false) => Order::Remove {
            client_id: ClientId((*id).to_owned()),
        },
        _ => return None,
    };
    debug_assert_eq!(words[0], name);
    Some(Asked {
        program: program.to_owned(),
        which,
        order,
    })
}

impl Order {
    /// As the owner types it.
    fn typed(&self) -> String {
        match self {
            Self::Pair => "pair".into(),
            Self::Devices => "devices".into(),
            Self::Remove { client_id } => format!("remove {}", shown(&client_id.0)),
            Self::RemoveAll => "remove --all".into(),
        }
    }
}

impl Asked {
    /// Asks the service, and writes what it says to `out`.
    pub fn run(&self, out: &mut dyn Write) -> Result<(), AskError> {
        let Reached { folder, mut stream } = match &self.which {
            Which::Config(config) => self.by_config(config)?,
            Which::Store(folder) => call(folder)?.ok_or_else(|| AskError::NoneThere {
                socket: folder.join(SOCKET_NAME),
                program: self.program.clone(),
            })?,
            Which::Found => self.find()?,
        };
        let mut order = serde_json::to_vec(&self.order).map_err(|e| AskError::Socket(e.into()))?;
        order.push(b'\n');
        stream.write_all(&order).map_err(AskError::Socket)?;
        let mut answers = BufReader::new(stream);
        let first = hear(&mut answers)?.ok_or(AskError::Closed)?;
        let Some(invitation) = invitation(&first) else {
            return self.finish(first, &folder, out);
        };
        out.write_all(invitation.as_bytes())
            .and_then(|()| out.flush())
            .map_err(AskError::Output)?;
        let last = hear(&mut answers)?.ok_or(AskError::Stopped)?;
        self.finish(last, &folder, out)
    }

    /// Calls the service whose store the file at `config` names. Not when another one runs that was started
    /// with the same file: the owner may mean that one, and the file does not lead there any more.
    fn by_config(&self, config: &Path) -> Result<Reached, AskError> {
        let called = Config::read(config)
            .map_err(AskError::from)
            .and_then(|read| {
                let folder = read.store.parent().unwrap_or(&read.store);
                call(folder)?.ok_or_else(|| AskError::NotRunning {
                    socket: folder.join(SOCKET_NAME),
                    program: self.program.clone(),
                    config: config.to_owned(),
                })
            });
        let others = self.others(config, called.as_ref().ok())?;
        if others.is_empty() {
            return called;
        }
        let why = match called {
            Ok(Reached { folder, .. }) => {
                let named = Running::unlisted(config, &folder);
                return Err(AskError::ManyRun(self.choice(&named, None) + &others));
            }
            // Not to be started: that one would have no device.
            Err(AskError::NotRunning { socket, .. }) => {
                format!("no service answers at {}", socket.display())
            }
            Err(e) => e.to_string(),
        };
        Err(AskError::Elsewhere { why, others })
    }

    /// The choices among the services in the list that were started with the file at `config`, but for the
    /// one that was `called`.
    fn others(&self, config: &Path, called: Option<&Reached>) -> Result<String, AskError> {
        // The file may be gone, and the way to it is still there.
        let way = config.parent().and_then(|way| way.canonicalize().ok());
        let config = way
            .zip(config.file_name())
            .map(|(way, name)| way.join(name));
        // One that cannot be read may name another. Who has no home folder has no list, and the file alone
        // says which.
        let listed = running::listed()?.into_iter();
        let others = listed
            .filter(|one| Some(&one.config) == config.as_ref())
            .filter(|one| called.is_none_or(|called| called.folder != one.folder))
            .filter_map(|one| match call(&one.folder) {
                Ok(None) => None,
                called => Some(self.choice(&one, called.err().as_ref())),
            });
        Ok(others.collect())
    }

    /// Calls the one service of this user that runs, and says which it is. One that could not be asked may
    /// be the one the owner means, so then none is.
    fn find(&self) -> Result<Reached, AskError> {
        let (mut found, mut choices, mut is_sure) = (vec![], String::new(), true);
        for one in running::listed()? {
            match call(&one.folder) {
                Ok(None) => {}
                Ok(Some(called)) => {
                    choices += &self.choice(&one, None);
                    found.push((one, called));
                }
                Err(e) => {
                    choices += &self.choice(&one, Some(&e));
                    is_sure = false;
                }
            }
        }
        if !is_sure {
            return Err(AskError::Unsure(choices));
        }
        if found.len() > 1 {
            return Err(AskError::ManyRun(choices));
        }
        let (one, called) = found.pop().ok_or_else(|| AskError::NoneRuns {
            program: self.program.clone(),
            order: self.order.typed(),
        })?;
        // Another may run that is not in the list. The owner sees which one this is, where they see anything.
        writeln!(
            io::stderr(),
            "{}: asking the service started with {}, whose store is in {}",
            self.program,
            quoted(&one.config),
            quoted(&one.folder),
        )
        .ok();
        Ok(called)
    }

    /// The command that asks this service and no other, and `why` it could not be asked.
    fn choice(&self, one: &Running, why: Option<&AskError>) -> String {
        let mut choice = format!(
            "\n  {} {} --store {}\n    started with {}",
            self.program,
            self.order.typed(),
            quoted(&one.folder),
            quoted(&one.config),
        );
        if let Some(why) = why {
            choice += &format!("\n    could not be asked: {why}");
            if let Some(place) = &one.place {
                let place = quoted(place);
                choice += &format!("\n    if it runs no more, take it off the list: rm {place}");
            }
        }
        choice
    }

    fn finish(&self, told: Told, folder: &Path, out: &mut dyn Write) -> Result<(), AskError> {
        let program = &self.program;
        let said = match told {
            Told::Used { client_id, name } => format!(
                "Authorised: {}. If this was not you: {program} remove {} --store {}\n",
                shown(name.as_str()),
                shown(&client_id.0),
                quoted(folder),
            ),
            Told::Devices { devices } if devices.is_empty() => {
                format!("No device is authorised yet. Let one in with: {program} pair\n")
            }
            Told::Devices { devices } => devices.iter().map(|d| line(d, &devices)).collect(),
            Told::Removed { devices } if devices.is_empty() => "There was no device.\n".into(),
            Told::Removed { devices } => devices
                .iter()
                .map(|d| format!("Removed: {}\n", shown(d.name.as_str())))
                .collect(),
            Told::AlreadyRemoved => "It was removed before.\n".into(),
            Told::Expired => return Err(AskError::Expired),
            Told::Replaced => return Err(AskError::Replaced),
            Told::TooManyDevices => return Err(AskError::TooManyDevices),
            Told::TooManyLinks => return Err(AskError::TooManyLinks),
            Told::NotFound => return Err(AskError::NotFound(program.clone())),
            Told::Updating => return Err(AskError::Updating),
            Told::Failed => return Err(AskError::Failed),
            Told::Link { .. } => return Err(AskError::Unknown),
        };
        out.write_all(said.as_bytes())
            .and_then(|()| out.flush())
            .map_err(AskError::Output)
    }
}

/// A service that was called, and not asked yet.
struct Reached {
    /// The folder of its store, with no link in the path.
    folder: PathBuf,
    stream: UnixStream,
}

/// Calls the service whose store is in `folder`. None when no one is there.
fn call(folder: &Path) -> Result<Option<Reached>, AskError> {
    use io::ErrorKind::{ConnectionRefused, NotADirectory, NotFound};
    let is_gone = |e: &io::Error| matches!(e.kind(), NotFound | ConnectionRefused | NotADirectory);
    // An address holds a short path alone, and the one with no link in it is what the service has.
    let folder = match std::fs::canonicalize(folder) {
        Err(e) if is_gone(&e) => return Ok(None),
        found => found.map_err(|e| NotPrivate::Io(folder.to_owned(), e))?,
    };
    match UnixStream::connect(folder.join(SOCKET_NAME)) {
        // Judged before it is asked anything, and only now: of a service that is gone it does not matter.
        Ok(stream) => {
            private::folder(&folder)?;
            Ok(Some(Reached { folder, stream }))
        }
        Err(e) if is_gone(&e) => Ok(None),
        Err(e) => Err(AskError::Socket(e)),
    }
}

/// What the owner reads of a new link. None when this is no link. The code is drawn for another device where
/// there can be one: this computer opens the line above it.
fn invitation(told: &Told) -> Option<String> {
    let Told::Link {
        at,
        address,
        page,
        code,
        life_seconds,
    } = told
    else {
        return None;
    };
    let link = |at: &str| format!("{at}/pair#{}", code.0);
    let here = link(at);
    let there = address.as_ref().map(|address| link(address.as_str()));
    let qr = QrCode::encode_text(there.as_ref().unwrap_or(&here), QrCodeEcc::Medium).ok();
    let drawn = qr.as_ref().map(draw).unwrap_or_default();
    let (other, needs) = match &there {
        Some(there) => (
            format!("On another device:  {there}\n"),
            "The code above is the link for another device. Tailscale must be on there.\n",
        ),
        None => Default::default(),
    };
    let minutes = life_seconds.div_ceil(60);
    let missing = if *page {
        ""
    } else {
        "This service serves no page (its configuration has no `web`): a browser finds nothing at the link. \
         Only an app can use it.\n"
    };
    Some(format!(
        "On this computer:   {here}\n{other}\n{drawn}\n{needs}{missing}\
         It lets one device in, once, within {minutes} minutes. Ctrl-C ends it. Waiting...\n"
    ))
}

/// The next thing the service says. None when it closed the call.
fn hear(answers: &mut impl BufRead) -> Result<Option<Told>, AskError> {
    let mut line = String::new();
    match answers.read_line(&mut line) {
        Ok(0) => Ok(None),
        // The service went, and left the socket broken.
        Err(e) if e.kind() == io::ErrorKind::ConnectionReset => Ok(None),
        Err(e) => Err(AskError::Socket(e)),
        // The error of `serde_json` can show what it read.
        Ok(_) => serde_json::from_str(&line)
            .map(Some)
            .map_err(|_| AskError::Unknown),
    }
}

fn line(device: &Device, all: &[Device]) -> String {
    let way = match device.way {
        DeviceWay::ThisComputer => "on this computer",
        DeviceWay::Network => "over the network",
        DeviceWay::Unknown(_) => "in a way this command does not know",
    };
    let author = device.added_by.as_ref().map(|by| {
        let author = all.iter().find(|d| d.client_id == *by);
        author.map_or("a device not in the list".into(), |d| {
            shown(d.name.as_str())
        })
    });
    let moved = match device.author_removed {
        Some(true) => ", let in by a device that left",
        // Not known, for a device of an older store.
        Some(false) | None => "",
    };
    format!(
        "{}\n  id {}\n  added {} {way}, under {}{moved}\n  last seen {}\n",
        shown(device.name.as_str()),
        shown(&device.client_id.0),
        device.added_at.0,
        author.as_deref().unwrap_or("no other device"),
        device.last_seen_at.0,
    )
}

/// A name as a terminal may show it. A device says its own name, so what would move the cursor, hide,
/// or turn the text around is left out.
fn shown(text: &str) -> String {
    let hides = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
    };
    text.chars()
        .filter(|c| !c.is_control() && !hides(*c))
        .collect()
}

/// The modules of light around a code, without which a camera may not find it.
const QUIET: i32 = 4;

/// Draws a code in half blocks, two rows of it in each line. It sets its own colours: a camera wants
/// dark on light, whatever the terminal's are.
fn draw(code: &QrCode) -> String {
    let around = -QUIET..code.size() + QUIET;
    let mut drawn = String::new();
    for y in around.clone().step_by(2) {
        drawn.push_str("\x1b[30;107m");
        drawn.extend(around.clone().map(|x| {
            // Outside the code every module is light.
            match (code.get_module(x, y), code.get_module(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            }
        }));
        drawn.push_str("\x1b[0m\n");
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<OsString> {
        line.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn a_command_line_is_read_whole_or_not_at_all() {
        let order =
            |line: &str| asked("central", &args(line)).map(|a| a.map(|a| format!("{:?}", a.order)));
        let is = |line, wanted: &str| assert_eq!(order(line), Some(Some(wanted.into())), "{line}");
        is("pair --config /c", "Pair");
        is("--config /c devices", "Devices");
        is("remove --all --config /c", "RemoveAll");
        is(
            "remove client_1 --config /c",
            "Remove { client_id: ClientId(\"client_1\") }",
        );
        is("pair", "Pair");
        is("devices --store /s", "Devices");
        is("--store pair devices", "Devices");
        for wrong in [
            "pair --config",
            "pair now --config /c",
            "pair --all --config /c",
            "remove",
            "remove --config /c",
            "remove a b --config /c",
            "remove a --all --config /c",
            "pair --lab --config /c",
            "pair --store",
            "pair --store /s --config /c",
        ] {
            assert_eq!(order(wrong), Some(None), "{wrong}");
        }
        // The service itself, even when its configuration is called so.
        for service in ["--config /c", "--config pair", "--config /c --lab"] {
            assert_eq!(order(service), None, "{service}");
        }
    }

    /// The owner must not take a device for removed that stays.
    #[test]
    fn a_removal_during_an_update_is_refused_and_says_when_to_type_it_again() {
        let asked = asked("central", &args("remove --all --store /s")).flatten();
        let mut out = vec![];
        let told = asked
            .expect("whole")
            .finish(Told::Updating, Path::new("/s"), &mut out);
        assert_eq!(out, b"");
        assert_eq!(
            told.expect_err("refused").to_string(),
            "an update is being put in place, so every device stays for now. Run the command again in a moment"
        );
    }

    /// Where a device stands is no proof of who let it in: its author may have left the list.
    #[test]
    fn a_device_without_an_author_is_not_said_to_come_from_the_command() {
        let device = |id: &str, by: Option<&str>| Device {
            client_id: ClientId(id.into()),
            name: client_contract::Text::new(id).expect("a name"),
            added_at: client_contract::Timestamp("2026-12-21T07:45:00Z".into()),
            last_seen_at: client_contract::Timestamp("2026-12-21T07:45:00Z".into()),
            way: DeviceWay::ThisComputer,
            noticed: true,
            added_by: by.map(|by| ClientId(by.into())),
            author_removed: None,
        };
        let all = [device("phone", None), device("tablet", Some("phone"))];
        assert!(line(&all[0], &all).contains("on this computer, under no other device\n"));
        assert!(line(&all[1], &all).contains("on this computer, under phone\n"));
        // The service says when it has: then the one it stands under did not let it in.
        let moved = |by| Device {
            author_removed: Some(true),
            ..device("watch", by)
        };
        for (by, says) in [
            (Some("phone"), "under phone, let in by a device that left\n"),
            (
                None,
                "under no other device, let in by a device that left\n",
            ),
        ] {
            let said = line(&moved(by), &all);
            assert!(said.contains(says), "{said}");
        }
        let stayed = Device {
            author_removed: Some(false),
            ..device("watch", Some("phone"))
        };
        assert!(line(&stayed, &all).contains("under phone\n"));
    }

    /// The code is what a phone's camera reads, and this computer's own link opens nothing there.
    #[test]
    fn a_link_is_drawn_for_the_device_that_has_no_keyboard_here() {
        let invited = |address: Option<&str>| {
            let told = Told::Link {
                at: "http://127.0.0.1:4100".into(),
                address: address.map(|a| client_contract::Text::new(a).expect("an address")),
                page: true,
                code: client_contract::DeviceLinkCode("C".repeat(22)),
                life_seconds: 300,
            };
            invitation(&told).expect("a link")
        };
        let code = "C".repeat(22);
        let here = format!("http://127.0.0.1:4100/pair#{code}");
        let there = format!("https://machine.example-tailnet.ts.net/pair#{code}");
        let drawn =
            |link: &str| draw(&QrCode::encode_text(link, QrCodeEcc::Medium).expect("a code"));
        let lasts = "It lets one device in, once, within 5 minutes. Ctrl-C ends it. Waiting...\n";
        assert_eq!(
            invited(None),
            format!("On this computer:   {here}\n\n{}\n{lasts}", drawn(&here))
        );
        assert_eq!(
            invited(Some("https://machine.example-tailnet.ts.net")),
            format!(
                "On this computer:   {here}\nOn another device:  {there}\n\n{}\n\
                 The code above is the link for another device. Tailscale must be on there.\n{lasts}",
                drawn(&there)
            )
        );
    }

    #[test]
    fn a_name_cannot_move_the_cursor_hide_or_turn_around() {
        let hostile = "Sa\x1b[2Jfa\u{202e}ri\r\n\u{200b}\u{9b}1m é 名";
        assert_eq!(shown(hostile), "Sa[2Jfari1m é 名");
    }

    #[test]
    fn an_answer_nobody_knows_is_not_shown() {
        let secret = "C".repeat(22);
        let answers = [
            format!("{{\"told\":\"link\",\"at\":1,\"code\":\"{secret}\"}}\n"),
            format!("{{\"told\":\"{secret}\"}}\n"),
            format!("{secret}\n"),
        ];
        for answer in answers {
            let error = hear(&mut answer.as_bytes()).expect_err("no answer");
            assert!(matches!(error, AskError::Unknown));
            assert!(!format!("{error} {error:?}").contains("CCC"));
        }
    }

    /// Reads the drawing back, module by module.
    #[test]
    fn a_drawn_code_is_the_code() {
        let text = "http://127.0.0.1:4100/pair#CCCCCCCCCCCCCCCCCCCCCC";
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).expect("it fits");
        let mut rows: Vec<Vec<bool>> = vec![];
        for line in draw(&code).lines() {
            let line = line.strip_prefix("\x1b[30;107m").expect("its colours");
            let line = line.strip_suffix("\x1b[0m").expect("and their end");
            rows.push(line.chars().map(|c| "█▀".contains(c)).collect());
            rows.push(line.chars().map(|c| "█▄".contains(c)).collect());
        }
        let side = (code.size() + 2 * QUIET) as usize;
        assert!(rows.len() >= side && rows.iter().all(|row| row.len() == side));
        for (y, row) in (-QUIET..).zip(&rows) {
            for (x, dark) in (-QUIET..).zip(row) {
                assert_eq!(*dark, code.get_module(x, y), "{x}, {y}");
            }
        }
    }
}
