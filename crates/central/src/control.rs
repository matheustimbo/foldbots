//! The service's side of the control socket, by which its own command asks for a link and removes
//! devices. It lies in the store's folder, which is its owner's alone.
//!
//! A caller sends one line of JSON, an [`Order`], and reads one [`Told`] a line. A caller that asked
//! for a link stays, and hears how the link ended. When it leaves before that, the link ends with it.

use crate::core::{Control, Job, Lane, Shared, Updating};
use crate::devices::{NoLink, Removal};
use crate::links::Fate;
use client_contract::bounds::{DEVICE_NAME_MAX, DEVICES_MAX, SERVICE_ADDRESS_MAX};
use client_contract::{ClientId, Device, DeviceLinkCode, DeviceLinkId, List, Text};
use private_socket::SocketError;
use serde::{Deserialize, Serialize};
use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Semaphore, oneshot};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

/// The socket's file name in the store's folder.
pub(crate) const SOCKET_NAME: &str = "control.sock";

/// What the command asks.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "order", rename_all = "camelCase")]
pub(crate) enum Order {
    Pair,
    Devices,
    #[serde(rename_all = "camelCase")]
    Remove {
        client_id: ClientId,
    },
    RemoveAll,
}

/// What the service answers.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "told", rename_all = "camelCase")]
pub(crate) enum Told {
    /// The one line that ever holds a code. `at` is where this computer opens it, `address` where another
    /// device does, and `page` whether a browser finds a page there.
    #[serde(rename_all = "camelCase")]
    Link {
        at: String,
        address: Option<Text<SERVICE_ADDRESS_MAX>>,
        page: bool,
        code: DeviceLinkCode,
        life_seconds: u64,
    },
    #[serde(rename_all = "camelCase")]
    Used {
        client_id: ClientId,
        name: Text<DEVICE_NAME_MAX>,
    },
    Expired,
    Replaced,
    TooManyDevices,
    TooManyLinks,
    Devices {
        devices: List<Device, DEVICES_MAX>,
    },
    /// The devices that left.
    Removed {
        devices: List<Device, DEVICES_MAX>,
    },
    AlreadyRemoved,
    NotFound,
    /// No device is taken out while an update changes the version.
    Updating,
    /// The service could not do it: its store failed.
    Failed,
}

/// Removes the socket when the service goes.
struct Place(private_socket::Entry);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.remove();
    }
}

/// The bound socket. It is gone once this drops, whether or not anyone was served.
pub(crate) struct Socket {
    listener: UnixListener,
    _place: Place,
}

impl Socket {
    pub fn bind(folder: &Path) -> Result<Self, SocketError> {
        let bound = private_socket::bind(folder, SOCKET_NAME)?;
        Ok(Self {
            listener: bound.listener,
            _place: Place(bound.entry),
        })
    }
}

/// A path as one word of a command the owner is to paste into a shell.
pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// What the owner does about a socket that cannot be had, where there is something to do.
pub(crate) fn advice(error: &SocketError) -> String {
    match error {
        SocketError::UnsafeDir { path, reason } if *reason == private_socket::OPEN_TO_OTHERS => {
            format!(". Close it to them: chmod g-w,o-w {}", quoted(path))
        }
        SocketError::PathTooLong { .. } => {
            ". Move the store's folder to a shorter path, and change `store` in the configuration"
                .into()
        }
        _ => String::new(),
    }
}

/// Where the service listens for browsers, and whether it has a page for them.
#[derive(Clone, Copy)]
pub(crate) struct Site {
    pub addr: SocketAddr,
    pub page: bool,
}

/// Serves callers until it is dropped.
pub(crate) async fn serve(socket: Socket, site: Site, shared: Arc<Shared>) {
    let callers = Arc::new(Semaphore::new(shared.limits.control_callers));
    let mut open = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            Some(_) = open.join_next() => continue,
            accepted = socket.listener.accept() => accepted,
        };
        let Ok((stream, _)) = accepted else {
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        let own = rustix::process::geteuid().as_raw();
        if !stream.peer_cred().is_ok_and(|peer| peer.uid() == own) {
            continue;
        }
        // One caller too many is closed.
        if let Ok(place) = callers.clone().try_acquire_owned() {
            let shared = shared.clone();
            open.spawn(async move {
                let _place = place;
                // A caller that left, or sent no order, hears nothing.
                call(stream, site, &shared).await.ok();
            });
        }
    }
}

async fn call(stream: UnixStream, site: Site, shared: &Shared) -> io::Result<()> {
    let limits = &shared.limits;
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read.take(limits.control_line as u64));
    let mut line = Vec::new();
    timeout(limits.control_within, read.read_until(b'\n', &mut line)).await??;
    let order = line.strip_suffix(b"\n");
    let Some(order) = order.and_then(|line| serde_json::from_slice(line).ok()) else {
        return Ok(());
    };
    let told = match order {
        Order::Pair => {
            let Some(made) = ask(shared, Control::Link).await else {
                return say(&mut write, limits.control_within, &Told::Failed).await;
            };
            let link = match made {
                Ok(link) => link,
                Err(NoLink::TooManyDevices) => {
                    return say(&mut write, limits.control_within, &Told::TooManyDevices).await;
                }
                Err(NoLink::Busy) => {
                    return say(&mut write, limits.control_within, &Told::TooManyLinks).await;
                }
            };
            let _ends = Ends {
                link: link.id.clone(),
                shared,
            };
            let told = Told::Link {
                at: format!("http://{}", site.addr),
                address: shared.address.as_ref().map(|a| a.text().clone()),
                page: site.page,
                code: link.code,
                life_seconds: limits.link_life.as_secs(),
            };
            say(&mut write, limits.control_within, &told).await?;
            // The caller says nothing more, so what comes from it is its end.
            let mut more = [0];
            let fate = tokio::select! {
                fate = shared.roll.ended(&link.id) => fate,
                _ = read.read(&mut more) => return Ok(()),
            };
            match fate {
                Fate::Used(guest) => Told::Used {
                    client_id: guest.client,
                    name: guest.name,
                },
                Fate::Expired => Told::Expired,
                Fate::Replaced | Fate::Cancelled => Told::Replaced,
            }
        }
        Order::Devices => match ask(shared, Control::Devices).await {
            Some(devices) => Told::Devices { devices },
            None => Told::Failed,
        },
        Order::Remove { client_id } => {
            match ask(shared, |answer| Control::Remove(client_id, answer)).await {
                Some(Ok((Removal::Done, devices))) => Told::Removed { devices },
                Some(Ok((Removal::Already, _))) => Told::AlreadyRemoved,
                Some(Ok((Removal::NotFound, _))) => Told::NotFound,
                Some(Err(Updating)) => Told::Updating,
                None => Told::Failed,
            }
        }
        Order::RemoveAll => match ask(shared, Control::RemoveAll).await {
            Some(Ok(devices)) => Told::Removed { devices },
            Some(Err(Updating)) => Told::Updating,
            None => Told::Failed,
        },
    };
    say(&mut write, limits.control_within, &told).await
}

/// Asks the core. None when it could not do it, or is stopping.
async fn ask<T>(shared: &Shared, order: impl FnOnce(oneshot::Sender<T>) -> Control) -> Option<T> {
    let (answer, answered) = oneshot::channel();
    let job = Job::Control(order(answer));
    shared.queue.push(Lane::Control, job).ok()?;
    answered.await.ok()
}

/// Ends the link of a caller that is gone. For a link that ended this does nothing.
struct Ends<'a> {
    link: DeviceLinkId,
    shared: &'a Shared,
}

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        let job = Job::Control(Control::DropLink(self.link.clone()));
        // A closed queue means that the service stops, and its links with it.
        self.shared.queue.push(Lane::Control, job).ok();
    }
}

async fn say(
    write: &mut (impl AsyncWriteExt + Unpin),
    within: Duration,
    told: &Told,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(told)?;
    line.push(b'\n');
    timeout(within, write.write_all(&line)).await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{NewLink, Paired};
    use client_contract::{DeviceToken, Timestamp};

    /// A stop right after the start drops the task before its first turn.
    #[tokio::test]
    async fn the_socket_goes_with_a_service_that_never_had_its_turn() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let socket = Socket::bind(folder.path()).expect("bound");
        let place = folder.path().join(SOCKET_NAME);
        assert!(place.exists());
        let addr = ([127, 0, 0, 1], 1).into();
        let site = Site { addr, page: true };
        drop(serve(socket, site, crate::courier::tests::shared()));
        assert!(!place.exists(), "the socket stays behind");
    }

    #[test]
    fn what_holds_a_code_or_a_token_shows_neither() {
        let code = || DeviceLinkCode("C".repeat(22));
        let told = Told::Link {
            at: "http://127.0.0.1:1".into(),
            address: None,
            page: true,
            code: code(),
            life_seconds: 300,
        };
        let link = NewLink {
            id: DeviceLinkId("link_1".into()),
            code: code(),
            ends_at: Timestamp("2026-12-21T07:50:00Z".into()),
        };
        let paired = Paired {
            client: ClientId("client_1".into()),
            token: DeviceToken("T".repeat(43)),
        };
        let shown = format!("{told:?} {link:?} {paired:?}");
        assert!(shown.contains("link_1") && shown.contains("client_1"));
        assert!(!shown.contains("CCC") && !shown.contains("TTT"), "{shown}");
    }
}
