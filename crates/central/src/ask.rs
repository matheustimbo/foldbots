//! The commands that ask a running service over its control socket: `pair`, `devices` and `remove`.
//! Every program that calls [`run`](crate::run) has them, and they name it as it named itself.

use crate::config::{Config, ConfigError};
use crate::control::{Order, SOCKET_NAME, Told, quoted};
use crate::private::{self, NotPrivate};
use client_contract::{ClientId, Device, DeviceWay};
use qrcodegen::{QrCode, QrCodeEcc};
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

/// The commands, each without the program before it and `--config` behind it.
pub const USAGE: [&str; 3] = ["pair", "devices", "remove <id> | --all"];

/// A command for a running service, as the command line gave it.
#[derive(Debug)]
pub struct Asked {
    /// What the owner types to run this program.
    program: String,
    config: PathBuf,
    order: Order,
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
    #[error("the service could not do it: its store failed, and it said why where it runs")]
    Failed,
    #[error("the output: {0}")]
    Output(io::Error),
}

/// Reads the command line. None when it names none of these commands, `Some(None)` when it names one
/// and says it wrong.
pub fn asked(program: &str, given: &[OsString]) -> Option<Option<Asked>> {
    let name = given.iter().enumerate().find_map(|(at, arg)| {
        let is_value = at > 0 && given[at - 1] == "--config";
        let name = arg.to_str().filter(|_| !is_value)?;
        ["pair", "devices", "remove"]
            .contains(&name)
            .then_some(name)
    })?;
    Some(parse(program, name, given))
}

fn parse(program: &str, name: &str, given: &[OsString]) -> Option<Asked> {
    let (mut config, mut all, mut words) = (None, false, vec![]);
    let mut given = given.iter();
    while let Some(arg) = given.next() {
        match arg.to_str()? {
            "--config" => config = Some(PathBuf::from(given.next()?)),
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
        config: config?,
        order,
    })
}

impl Asked {
    /// Asks the service, and writes what it says to `out`.
    pub fn run(&self, out: &mut dyn Write) -> Result<(), AskError> {
        let store = Config::read(&self.config)?.store;
        let folder = store.parent().unwrap_or(&store);
        let socket = match private::within(folder, OsStr::new(SOCKET_NAME)) {
            Err(NotPrivate::Io(_, e)) if e.kind() == io::ErrorKind::NotFound => {
                return Err(self.not_running(folder.join(SOCKET_NAME)));
            }
            found => found?,
        };
        let mut stream = UnixStream::connect(&socket).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => self.not_running(socket),
            _ => AskError::Socket(e),
        })?;
        let mut order = serde_json::to_vec(&self.order).map_err(|e| AskError::Socket(e.into()))?;
        order.push(b'\n');
        stream.write_all(&order).map_err(AskError::Socket)?;
        let mut answers = BufReader::new(stream);
        let first = hear(&mut answers)?.ok_or(AskError::Closed)?;
        let Some(invitation) = invitation(&first) else {
            return self.finish(first, out);
        };
        out.write_all(invitation.as_bytes())
            .and_then(|()| out.flush())
            .map_err(AskError::Output)?;
        let last = hear(&mut answers)?.ok_or(AskError::Stopped)?;
        self.finish(last, out)
    }

    fn not_running(&self, socket: PathBuf) -> AskError {
        AskError::NotRunning {
            socket,
            program: self.program.clone(),
            config: self.config.clone(),
        }
    }

    fn finish(&self, told: Told, out: &mut dyn Write) -> Result<(), AskError> {
        let program = &self.program;
        let said = match told {
            Told::Used { client_id, name } => format!(
                "Authorised: {}. If this was not you: {program} remove {} --config {}\n",
                shown(name.as_str()),
                shown(&client_id.0),
                quoted(&self.config),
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
            Told::Failed => return Err(AskError::Failed),
            Told::Link { .. } => return Err(AskError::Unknown),
        };
        out.write_all(said.as_bytes())
            .and_then(|()| out.flush())
            .map_err(AskError::Output)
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
    format!(
        "{}\n  id {}\n  added {} {way}, under {}\n  last seen {}\n",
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
        for wrong in [
            "pair",
            "pair --config",
            "pair now --config /c",
            "pair --all --config /c",
            "remove --config /c",
            "remove a b --config /c",
            "remove a --all --config /c",
            "pair --lab --config /c",
        ] {
            assert_eq!(order(wrong), Some(None), "{wrong}");
        }
        // The service itself, even when its configuration is called so.
        for service in ["--config /c", "--config pair", "--config /c --lab"] {
            assert_eq!(order(service), None, "{service}");
        }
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
