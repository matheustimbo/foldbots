//! Bringing a newer version from a device: what each device is told, what the updater is asked for, and what
//! holds when anything stops in between. The updater is one the test plays (`support/updater.rs`), behind the
//! trait or behind the two real files. Every frame of every connection is checked against the contract's rules
//! on an update (`support/client.rs`), and holds no name of a version as git has it.

use crate::support;

use central::computer::State;
use central::updater::{Order, OrderAnswer, Word};
use central::{Limits, Step, UPDATES_VERSION};
use client_contract::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;
use support::client::*;
use support::computer::{Question, Tower};
use support::device::order;
use support::updater::{Desk, asked, commit, lay, offer, running, written};
use support::*;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MINUTE: Duration = Duration::from_secs(60);

fn start(offer: &UpdateOfferId) -> Command {
    Command::StartUpdate(StartUpdate {
        offer_id: offer.clone(),
    })
}

fn leave(run: &UpdateRunId) -> Command {
    Command::LeaveUpdate(LeaveUpdate {
        run_id: run.clone(),
    })
}

fn dismiss(notice: &UpdateNoticeId) -> Command {
    Command::DismissUpdateNotice(DismissUpdateNotice {
        notice_id: notice.clone(),
    })
}

fn remove(device: &ClientId) -> Command {
    Command::RemoveDevice(RemoveDevice {
        client_id: device.clone(),
    })
}

/// Starts the offer there is, and gives the run.
async fn starts(client: &mut Client) -> UpdateRunId {
    let offer = client.update().await.offer.expect("an offer").offer_id;
    assert_eq!(soon(client.ask(start(&offer))).await, ACCEPTED);
    run_of(client)
}

/// The run the client was last told of.
fn run_of(client: &Client) -> UpdateRunId {
    let update = client.held.update.as_ref().expect("an update");
    update.run.as_ref().expect("a run").run_id.clone()
}

async fn phase(client: &mut Client, phase: UpdatePhase) -> Update {
    client.until(|update| update.phase == phase).await
}

/// Starts the offer and leaves it.
async fn starts_and_leaves(client: &mut Client) -> UpdateRunId {
    let run = starts(client).await;
    assert_eq!(client.ask(leave(&run)).await, ACCEPTED);
    if client.held.update.as_ref().expect("one").phase != UpdatePhase::Idle {
        phase(client, UpdatePhase::Idle).await;
    }
    run
}

fn needs(update: &Update) -> Option<NeedsComputer> {
    needs_of(&update.offer)
}

fn needs_of(offer: &Option<UpdateOffer>) -> Option<NeedsComputer> {
    offer.as_ref()?.needs_computer.clone()
}

/// The numbers and the first words of the orders.
fn words(orders: &[Order]) -> Vec<(u64, &'static str)> {
    let word = |order: &Order| match order.word {
        Word::Look => "look",
        Word::Start(_) => "start",
        Word::Leave(_) => "leave",
    };
    orders.iter().map(|o| (o.number, word(o))).collect()
}

async fn world() -> (World, Desk) {
    World::with_desk(Limits::default()).await
}

// ---------- without the section ----------

#[tokio::test]
async fn a_service_without_an_updater_says_nothing_of_updates_and_knows_none_of_the_commands() {
    let world = World::new().await;
    let mut client = world.stranger("web").await;
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    let Reply::Welcome(welcome) = client.ask(hello).await else {
        panic!("not welcomed");
    };
    assert_eq!(welcome.contract_version, 5);
    let state = client.state().await;
    assert_eq!(state.update, None);
    assert_eq!(
        state.abilities.expect("there").to_vec(),
        [Ability::Attachments]
    );
    let commands = commands_added_by(6, 4);
    for command in commands {
        let unknown = rejected(CommandRejection::UnknownCommand);
        assert_eq!(client.ask(command).await, unknown);
    }
}

// ---------- one update ----------

#[tokio::test]
async fn an_update_goes_from_the_yes_to_the_new_version() {
    let (mut world, desk) = world().await;
    let mut web = world.stranger("web").await;
    let hello = Command::Hello(Hello {
        contract_version: CONTRACT_VERSION,
    });
    let Reply::Welcome(welcome) = web.ask(hello).await else {
        panic!("not welcomed");
    };
    assert_eq!(welcome.contract_version, UPDATES_VERSION);
    let state = web.state().await;
    assert!(state.abilities.expect("there").contains(&Ability::Updates));
    let idle = *state.update.expect("an update");
    assert_eq!((&idle.phase, &idle.run), (&UpdatePhase::Idle, &None));

    let mut phone = world.client("phone").await;
    phone.state().await;
    world.pass(MINUTE);
    let began = desk.now();
    let run = starts(&mut web).await;
    assert_eq!(words(&desk.orders()), [(1, "start")]);
    assert_eq!(desk.orders()[0].word, Word::Start(commit("28")));

    // Each phase has a `since` of its own, and the run keeps its `at`.
    let mut last = began.clone();
    for next in [UpdatePhase::Building, UpdatePhase::Changing] {
        world.pass(3 * MINUTE);
        desk.goes(next.clone());
        for client in [&mut web, &mut phone] {
            let update = phase(client, next.clone()).await;
            assert_eq!(update.since, desk.now());
            assert!(update.since.0 > last.0);
            let told = update.run.expect("a run");
            assert_eq!((told.run_id, told.at), (run.clone(), began.clone()));
            let by = told.by.expect("a device");
            assert_eq!(by.client_id, ClientId("client_web".into()));
        }
        last = desk.now();
    }
    world.stop().await;
    world.pass(MINUTE);
    desk.updated();
    world.start().await;

    for name in ["web", "phone"] {
        let mut client = world.client(name).await;
        let after = client.update().await;
        assert_ne!(after.running, idle.running);
        assert_eq!((&after.phase, &after.run), (&UpdatePhase::Idle, &None));
        assert_eq!((&after.offer, &after.left), (&None, &None));
        let ended = after.last.expect("an end");
        assert_eq!(ended.run.run_id, run);
        assert_eq!((ended.run.at, ended.at), (began.clone(), desk.now()));
        assert_eq!((ended.result, ended.problem), (UpdateResult::Updated, None));
        assert_eq!(after.notices.len(), 1);
        let shown = client.held.recorded_update()["notice"]["device"].clone();
        // Whoever began it is told nothing of it.
        let expected = if name == "web" { None } else { Some("web") };
        assert_eq!(shown.as_str(), expected);
    }
    assert_eq!(desk.begun(), [commit("28")]);
    assert_eq!(desk.orders().len(), 1);
}

/// What the app shows of a phase comes from the store and not from the memory of the service.
#[tokio::test]
async fn a_service_that_starts_again_says_the_same_of_an_update_under_way() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    starts(&mut web).await;
    world.pass(MINUTE);
    desk.goes(UpdatePhase::Building);
    let before = phase(&mut web, UpdatePhase::Building).await;
    world.stop().await;
    world.pass(20 * MINUTE);
    world.start().await;
    assert_eq!(world.client("web").await.update().await, before);
}

/// The updater says that it changes the version, and stops the service at once. A page that did not hear it
/// would tell the owner of a lost connection.
#[tokio::test]
async fn a_service_that_is_stopped_for_the_change_tells_it_first() {
    let mut world = World::new().await;
    world.stop().await;
    let desk = Desk::new(&world.now);
    world.desk = Some(desk.clone());
    world.start().await;
    let mut web = world.client("web").await;
    starts(&mut web).await;
    // It is heard once a second here, as in a real run.
    desk.goes(UpdatePhase::Changing);
    world.stop().await;
    assert_eq!(web.closed().await, going_away());
    let told = web.held.update.as_ref().expect("the updates");
    assert_eq!(told.phase, UpdatePhase::Changing);
}

#[tokio::test]
async fn of_two_devices_that_start_at_once_one_does() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let (one, two) = tokio::join!(web.ask(start(&offer)), phone.ask(start(&offer)));
    let open = rejected(CommandRejection::UpdateOpen);
    let (winner, loser) = if one == ACCEPTED {
        assert_eq!(two, open);
        ("client_web", phone)
    } else {
        assert_eq!((one, two), (open.clone(), ACCEPTED));
        ("client_phone", web)
    };
    // The other one is told whose it is before it hears no.
    let told = loser.held.update.as_ref().expect("told").run.clone();
    let by = told.expect("a run").by.expect("a device");
    assert_eq!(by.client_id.0, winner);
    let mut client = world.client("third").await;
    assert_eq!(client.update().await.notices.len(), 1);
    assert_eq!(client.ask(Command::LookForUpdate).await, open);
    assert_eq!(desk.begun().len(), 1);
    assert_eq!(desk.orders().len(), 1);
}

#[tokio::test]
async fn a_yes_to_an_offer_that_is_no_more_brings_nothing() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let old = web.update().await.offer.expect("one").offer_id;
    desk.says(|state| state.offer = Some(offer("29")));
    let gone = rejected(CommandRejection::OfferGone);
    assert_eq!(web.ask(start(&old)).await, gone);
    let now = web.held.update.clone().expect("told");
    assert_ne!(now.offer.expect("the newer one").offer_id, old);
    let made_up = UpdateOfferId(commit("29").0);
    assert_eq!(web.ask(start(&made_up)).await, gone);
    let after = web.update().await;
    assert!(after.notices.is_empty() && after.run.is_none());
    assert_eq!(desk.orders(), []);
}

#[tokio::test]
async fn the_same_command_again_starts_nothing_before_and_after_the_change() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let yes = envelope(start(&offer));
    assert_eq!(web.ask_with(&yes).await, ACCEPTED);
    assert_eq!(web.ask_with(&yes).await, ALREADY);
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    desk.goes_back();
    world.start().await;
    // The same offer is there again, and nothing is under way.
    let mut web = world.client("web").await;
    let back = web.update().await;
    assert_eq!(back.offer.expect("one").offer_id, offer);
    assert_eq!(web.ask_with(&yes).await, ALREADY);
    assert_eq!(web.update().await.phase, UpdatePhase::Idle);
    assert_eq!(desk.begun().len(), 1);
    assert_eq!(desk.orders().len(), 1);
}

/// What cannot be known when it comes again is not begun.
#[tokio::test]
async fn a_client_whose_memory_is_full_begins_no_update_and_still_leaves_one() {
    let limits = Limits {
        commands_remembered: 2,
        ..Limits::default()
    };
    let (world, desk) = World::with_desk(limits).await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let first = starts_and_leaves(&mut web).await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let busy = rejected(CommandRejection::Busy);
    assert_eq!(web.ask(start(&offer)).await, busy);
    assert_eq!(desk.begun().len(), 1);
    let second = starts(&mut phone).await;
    assert_ne!(first, second);
    assert_eq!(web.ask(leave(&second)).await, ACCEPTED);
}

/// The answer of a leave comes later than those of other commands, and is as good when it is sent again.
#[tokio::test]
async fn a_leave_sent_again_hears_the_same_after_other_updates() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    let left = envelope(leave(&run));
    assert_eq!(web.ask_with(&left).await, ACCEPTED);
    phase(&mut web, UpdatePhase::Idle).await;
    let run = starts(&mut web).await;
    let late = envelope(leave(&run));
    desk.is_quick(false);
    web.send(&late).await;
    desk.until_ordered(4).await;
    desk.goes(UpdatePhase::Changing);
    desk.reads();
    let changing = rejected(CommandRejection::UpdateChanging);
    assert_eq!(soon(web.reply_to(&late.command_id)).await, changing);
    desk.is_quick(true);
    desk.fails(UpdateProblem::CannotBuild);
    phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(web.ask_with(&left).await, ALREADY);
    assert_eq!(web.ask_with(&late).await, changing);
    assert_eq!(desk.orders().len(), 4);
}

// ---------- the notices ----------

/// The oldest that another device left is what each device sees: its own hold back none of them.
#[tokio::test]
async fn each_device_sees_the_oldest_notice_that_is_not_its_own() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let mut third = world.client("third").await;
    let shown = |client: &Client| {
        let held = client.held.recorded_update();
        let device = held["notice"]["device"].as_str().map(str::to_owned);
        device.map(|device| {
            (
                device,
                held["notice"]["waiting"].as_u64().expect("a number"),
            )
        })
    };
    starts_and_leaves(&mut web).await;
    desk.says(|state| state.offer = Some(offer("29")));
    starts_and_leaves(&mut web).await;
    // Two of this device's own, and nobody else's.
    let own = web.update().await;
    assert_eq!((own.notices.len(), own.notices[0].waiting), (1, 1));
    assert_eq!(shown(&web), None);
    // The newest one is another's, and it is there for this device.
    starts_and_leaves(&mut phone).await;
    for client in [&mut web, &mut phone, &mut third] {
        let update = client.update().await;
        let waiting: Vec<u32> = update.notices.iter().map(|n| n.waiting).collect();
        assert_eq!(waiting, [2, 0]);
    }
    assert_eq!(shown(&web), Some(("phone".into(), 0)));
    assert_eq!(shown(&phone), Some(("web".into(), 2)));
    assert_eq!(shown(&third), Some(("web".into(), 2)));
    // A third device's is counted, and not shown: two are in the state, however many wait.
    starts_and_leaves(&mut third).await;
    let update = web.update().await;
    let told: Vec<(&str, u32)> = update
        .notices
        .iter()
        .map(|n| (n.device_name.as_str(), n.waiting))
        .collect();
    assert_eq!(told, [("web", 3), ("phone", 1)]);
}

#[tokio::test]
async fn a_device_dismisses_what_it_sees_and_nothing_else() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let mut third = world.client("third").await;
    starts_and_leaves(&mut web).await;
    starts_and_leaves(&mut phone).await;
    let ids: Vec<UpdateNoticeId> = {
        let update = third.update().await;
        update.notices.iter().map(|n| n.notice_id.clone()).collect()
    };
    let [first, second] = &ids[..] else {
        panic!("two notices");
    };
    assert_eq!(
        web.ask(dismiss(first)).await,
        rejected(CommandRejection::Invalid)
    );
    // It waits behind the one this device sees.
    assert_eq!(third.ask(dismiss(second)).await, ALREADY);
    assert_eq!(third.update().await.notices.len(), 2);
    assert_eq!(third.ask(dismiss(first)).await, ACCEPTED);
    assert_eq!(third.ask(dismiss(first)).await, ALREADY);
    let left = web.update().await;
    assert_eq!(
        (left.notices.len(), &left.notices[0].notice_id),
        (1, second)
    );
    assert_eq!(web.ask(dismiss(second)).await, ACCEPTED);
    assert!(web.update().await.notices.is_empty());
    assert_eq!(desk.begun().len(), 2);
}

/// A device can begin an update and leave. The others still hear of it.
#[tokio::test]
async fn a_notice_outlives_its_device_and_the_change_and_goes_after_thirty_days() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    starts(&mut phone).await;
    let removed = web.ask(remove(&ClientId("client_phone".into()))).await;
    assert!(matches!(removed, Reply::DevicesRemoved(_)), "{removed:?}");
    world.stop().await;
    desk.updated();
    world.start().await;
    world.pass(29 * DAY);
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(update.notices[0].device_name.as_str(), "phone");
    let last = update.last.expect("an end").run.by.expect("a device");
    assert_eq!(last.device_name.as_str(), "phone");
    world.pass(DAY);
    let update = web.until(|update| update.notices.is_empty()).await;
    assert!(update.last.is_some(), "only the notice goes");
}

/// Without a device that is new, the update stops at the same store that holds who left.
#[tokio::test]
async fn a_removed_device_stays_out_across_an_update_and_across_going_back() {
    let (mut world, desk) = world().await;
    let phone = world.let_in("tablet").await;
    let mut web = world.client("web").await;
    let removed = web.ask(remove(&phone.id)).await;
    assert!(matches!(removed, Reply::DevicesRemoved(_)), "{removed:?}");
    let run = starts(&mut web).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    // The script copies the store once the service ended. The new version runs on it, and then does not hold.
    let before = Copied::of(&world.path());
    world.start().await;
    let refused = phone.refused(world.addr()).await;
    assert_eq!(refused, Some(EntryRefusal::DeviceRemoved));
    world.stop().await;
    before.back(&world.path());
    desk.goes_back();
    world.start().await;
    let refused = phone.refused(world.addr()).await;
    assert_eq!(refused, Some(EntryRefusal::DeviceRemoved));
    let update = world.client("web").await.update().await;
    let last = update.last.expect("an end");
    assert_eq!(
        (last.run.run_id, last.result),
        (run, UpdateResult::WentBack)
    );
    assert_eq!(update.notices.len(), 1);
}

/// A store as it was, with all of its files.
struct Copied(Vec<(PathBuf, Vec<u8>)>);

impl Copied {
    fn of(store: &Path) -> Self {
        let name = store.file_name().expect("a name").to_string_lossy();
        let folder = std::fs::read_dir(store.parent().expect("a folder")).expect("read");
        let files = folder.map(|entry| entry.expect("a file").path());
        let of_it = |path: &PathBuf| {
            let file = path.file_name().expect("a name").to_string_lossy();
            file.starts_with(&*name) && path.is_file()
        };
        let read = |path: PathBuf| (path.clone(), std::fs::read(path).expect("read"));
        Self(files.filter(of_it).map(read).collect())
    }

    /// Lays it at another place, whose name ends the same.
    fn to(&self, store: &Path) {
        for (path, bytes) in &self.0 {
            let name = path.file_name().expect("a name");
            std::fs::write(store.with_file_name(name), bytes).expect("written");
        }
    }

    fn back(&self, store: &Path) {
        for more in ["-wal", "-shm"] {
            let mut name = store.as_os_str().to_owned();
            name.push(more);
            std::fs::remove_file(PathBuf::from(name)).ok();
        }
        for (path, bytes) in &self.0 {
            std::fs::write(path, bytes).expect("written");
        }
    }
}

/// `back`, typed at the computer days later, brings the store of before the change.
#[tokio::test]
async fn an_older_store_that_comes_back_says_what_was_true_then() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let first = starts_and_leaves(&mut web).await;
    let mut phone = world.client("phone").await;
    let run = starts(&mut phone).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    let before = Copied::of(&world.path());
    desk.updated();
    world.start().await;
    // On the new version a day passes, and the updater is asked for more.
    let mut web = world.client("web").await;
    let after = web.update().await;
    assert_eq!(after.last.expect("an end").run.run_id, run);
    world.pass(DAY);
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    desk.found(Some(offer("29")));
    phase(&mut web, UpdatePhase::Idle).await;
    let later = starts_and_leaves(&mut web).await;
    let highest = desk.orders().last().expect("orders").number;
    world.stop().await;

    before.back(&world.path());
    // The offer and the result go, and the count of the orders does not.
    let now = desk.now();
    desk.says(|state| {
        (state.running, state.offer, state.ended) = (running("23"), None, None);
        (state.phase, state.since) = (UpdatePhase::Idle, now);
        (state.run, state.left, state.looked) = (None, None, None);
    });
    world.start().await;
    for name in ["web", "phone", "third"] {
        let update = world.client(name).await.update().await;
        assert_eq!((&update.phase, &update.run), (&UpdatePhase::Idle, &None));
        assert_eq!((&update.offer, &update.last), (&None, &None), "{name}");
        // Of the update that brought the version that is no more, this store knows no end, and says none.
        assert_eq!(update.left.expect("one").run.run_id, first);
        let from: Vec<&str> = update
            .notices
            .iter()
            .map(|n| n.device_name.as_str())
            .collect();
        assert_eq!(from, ["web", "phone"]);
    }
    // What is asked now is newer than all that was asked of the version that is gone.
    let mut web = world.client("web").await;
    world.pass(DAY);
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    assert!(desk.orders().last().expect("an order").number > highest);
    desk.found(Some(offer("28")));
    phase(&mut web, UpdatePhase::Idle).await;
    let again = starts(&mut web).await;
    let all = BTreeSet::from([first.0, run.0.clone(), later.0, again.0.clone()]);
    assert_eq!(all.len(), 4, "a run came again");
    // A leave of the run of before is late, and does not touch this one.
    assert_eq!(
        web.ask(leave(&run)).await,
        rejected(CommandRejection::NotFound)
    );
    assert_eq!(run_of(&web), again);
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
}

/// The new version runs before anybody knows that it will stay. When it does not, its store is thrown away, so
/// it takes nothing that would go with it: the client keeps it, and sends it again.
#[tokio::test]
async fn nothing_is_taken_that_would_be_lost_if_the_new_version_goes_back() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    let known = envelope(post("ch_bento", "Antes"));
    assert_eq!(web.ask_with(&known).await, ACCEPTED);
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    let old = Copied::of(&world.path());
    world.start().await;

    let mut web = world.client("web").await;
    let busy = rejected(CommandRejection::Busy);
    let said = envelope(post("ch_bento", "Durante"));
    assert_eq!(web.ask_with(&said).await, busy);
    let picture = crate::files::png(2, 2, 100);
    let upload = async |world: &World| crate::files::upload(world, "web", &picture).await.status;
    assert_eq!(upload(&world).await, 503);
    let offer = web.update().await.offer.expect("one").offer_id;
    let mut phone = world.client("phone").await;
    let notice = phone.update().await.notices[0].notice_id.clone();
    assert_eq!(phone.ask(dismiss(&notice)).await, busy);
    // What was taken before is, and what says how the update is goes on being said.
    assert_eq!(web.ask_with(&known).await, ALREADY);
    let changing = rejected(CommandRejection::UpdateChanging);
    assert_eq!(web.ask(leave(&run)).await, changing);
    let open = rejected(CommandRejection::UpdateOpen);
    assert_eq!(web.ask(start(&offer)).await, open);
    assert_eq!(web.ask(Command::LookForUpdate).await, open);

    world.stop().await;
    old.back(&world.path());
    desk.goes_back();
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.ask_with(&said).await, ACCEPTED);
    assert_eq!(upload(&world).await, 200);
    // No update is under way while the updater puts things right, and nobody waits for one that is gone.
    desk.repairs();
    assert_eq!(web.update().await.phase, UpdatePhase::Idle);
    assert_eq!(web.ask(post("ch_bento", "Depois")).await, ACCEPTED);
    desk.idles();
    starts(&mut web).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    assert_eq!(web.ask(post("ch_bento", "Durante")).await, busy);
    desk.comes(false);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    assert_eq!(web.ask(post("ch_bento", "Sem ninguém")).await, ACCEPTED);
}

/// The store that goes back has every space of the owner in it, so none is made, renamed or removed meanwhile.
#[tokio::test]
async fn the_spaces_stay_as_they_are_while_the_version_changes() {
    let (mut world, desk) = world().await;
    world.stop().await;
    world.tower = Some(Tower::default());
    world.start().await;
    let mut web = world.client("web").await;
    let abilities = web.state().await.abilities.expect("there");
    assert!(abilities.contains(&Ability::Spaces) && abilities.contains(&Ability::Updates));
    let make = |name| Command::MakeSpace(MakeSpace { name: text(name) });
    let Reply::SpaceMade(work) = web.ask(make("Trabalho")).await else {
        panic!("no space");
    };
    let before = web.state().await.spaces.expect("a list");
    starts(&mut web).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    let old = Copied::of(&world.path());
    world.start().await;

    let mut web = world.client("web").await;
    let space_id = work.space_id;
    let commands = [
        make("Casa de praia"),
        Command::RenameSpace(RenameSpace {
            space_id: space_id.clone(),
            name: text("Oficina"),
        }),
        Command::RemoveSpace(RemoveSpace { space_id }),
    ];
    let commands = commands.map(envelope);
    for command in &commands {
        let busy = rejected(CommandRejection::Busy);
        assert_eq!(web.ask_with(command).await, busy, "{command:?}");
    }
    assert_eq!(web.state().await.spaces.as_ref(), Some(&before));

    world.stop().await;
    old.back(&world.path());
    desk.goes_back();
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.state().await.spaces, Some(before));
    let [made, renamed, removed] = &commands;
    assert!(matches!(web.ask_with(made).await, Reply::SpaceMade(_)));
    assert_eq!(web.ask_with(renamed).await, ACCEPTED);
    assert_eq!(web.ask_with(removed).await, ACCEPTED);
}

/// A world with an updater and a computer, and these bots, which the computer keeps.
async fn with_bots(tower: &Tower, names: &[&str]) -> (World, Desk, Vec<BotMade>) {
    let (mut world, desk) = world().await;
    world.stop().await;
    world.tower = Some(tower.clone());
    world.timing.retry = Duration::from_millis(5);
    world.timing.computer = HANG * 2;
    world.start().await;
    let mut web = world.client("web").await;
    let space = web.state().await.spaces.expect("a list")[0]
        .space_id
        .clone();
    let mut bots = vec![];
    for name in names {
        let make = MakeBot {
            space_id: space.clone(),
            name: text(name),
            job: text("Convites"),
            look: a_bot("b", "b", BotActivity::Idle).look,
            folder: FolderChoice::Fresh(FreshFolder {
                name: NewFolderName((*name).into()),
            }),
            acts: Acts::Directly,
            publishes: Publishes::AsksToSend,
            strength: Strength::Fastest,
            role: None,
        };
        let Reply::BotMade(made) = web.ask(Command::MakeBot(make)).await else {
            panic!("no bot");
        };
        until_state(tower, &made.bot_id, Some(State::Kept)).await;
        bots.push(made);
    }
    (world, desk, bots)
}

async fn until_state(tower: &Tower, bot: &BotId, state: Option<State>) {
    let has = || {
        let bots = tower.bots().into_iter();
        let mut own = bots.filter(|has| has.at.bot == *bot);
        own.next().map(|has| has.state)
    };
    soon(async {
        while has() != state {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

fn edit(bot: &BotId, name: Option<&str>, publishes: Option<Publishes>) -> Command {
    Command::EditBot(EditBot {
        bot_id: bot.clone(),
        name: name.map(text),
        job: None,
        look: None,
        folder: None,
        acts: None,
        publishes,
        strength: None,
    })
}

/// Nor does a bot change: its pause or its removal would be undone with the store, after the computer did its
/// part of it for good.
#[tokio::test]
async fn no_bot_changes_while_the_version_does() {
    let tower = Tower::whole();
    let (mut world, desk, bots) = with_bots(&tower, &["Pipa", "Bia"]).await;
    let [pipa, bia] = [&bots[0].bot_id, &bots[1].bot_id];
    let mut web = world.client("web").await;
    let of = |bot: &BotId| bot.clone();
    let pause = |bot| Command::PauseBot(PauseBot { bot_id: of(bot) });
    assert_eq!(web.ask(pause(bia)).await, ACCEPTED);
    until_state(&tower, bia, Some(State::Leaving)).await;
    starts(&mut web).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    let old = Copied::of(&world.path());
    world.start().await;

    let mut web = world.client("web").await;
    let before = web.state().await.bots;
    let met = tower.asked();
    let told = world.hand.told().len();
    let commands = [
        pause(pipa),
        Command::ResumeBot(ResumeBot { bot_id: of(bia) }),
        edit(pipa, Some("Nina"), None),
        edit(bia, None, Some(Publishes::AsksAlways)),
        Command::RemoveBot(RemoveBot { bot_id: of(pipa) }),
    ];
    let commands = commands.map(envelope);
    for command in &commands {
        let busy = rejected(CommandRejection::Busy);
        assert_eq!(web.ask_with(command).await, busy, "{command:?}");
    }
    assert_eq!(web.state().await.bots, before);
    let more = tower.asked().split_off(met.len());
    assert!(more.iter().all(|q| *q == Question::List), "{more:?}");
    assert_eq!(world.hand.told().len(), told);

    world.stop().await;
    old.back(&world.path());
    desk.goes_back();
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.state().await.bots, before);
    // The client sends each again by itself, under the same id.
    for command in &commands {
        assert_eq!(web.ask_with(command).await, ACCEPTED, "{command:?}");
    }
    let state = web.state().await;
    assert!(state.bots.iter().all(|b| b.bot_id != *pipa));
    let resumed = state.bots.iter().find(|b| b.bot_id == *bia);
    assert_eq!(resumed.expect("there").paused, Some(false));
    let removed = state.removed_bots.expect("a list");
    assert_eq!((removed.len(), removed[0].name.as_str()), (1, "Nina"));
}

/// The owner asked for an edit and a removal just before the version changed. The new version ends both, with
/// what the computer does for good, and then goes back: the version before ends them the same.
#[tokio::test]
async fn what_a_computer_was_asked_of_a_bot_ends_the_same_in_the_version_before() {
    let tower = Tower::whole();
    let (mut world, desk, bots) = with_bots(&tower, &["Pipa", "Bia"]).await;
    let [pipa, bia] = [&bots[0].bot_id, &bots[1].bot_id];
    let gone = envelope(Command::RemoveBot(RemoveBot {
        bot_id: pipa.clone(),
    }));
    let edits = envelope(edit(bia, Some("Nina"), Some(Publishes::AsksAlways)));
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    starts(&mut web).await;
    tower.settles(false);
    phone.send(&gone).await;
    phone.send(&edits).await;
    tower.until_asked(&Question::Stop(pipa.clone()), 1).await;
    tower.until_asked(&Question::Change(bia.clone()), 1).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    drop((web, phone));
    world.stop().await;
    let old = Copied::of(&world.path());
    tower.settles(true);

    for goes_back in [false, true] {
        if goes_back {
            world.stop().await;
            old.back(&world.path());
            desk.goes_back();
        }
        world.start().await;
        let mut phone = world.client("phone").await;
        for command in [&gone, &edits] {
            // It waits for the computer's answer again, or that came before.
            let reply = phone.ask_with(command).await;
            assert!(reply == ACCEPTED || reply == ALREADY, "{reply:?}");
        }
        until_state(&tower, pipa, None).await;
        until_state(&tower, bia, Some(State::Kept)).await;
        let state = phone.state().await;
        assert!(state.bots.iter().all(|b| b.bot_id != *pipa));
        let edited = state.bots.iter().find(|b| b.bot_id == *bia);
        assert_eq!(edited.expect("there").name.as_str(), "Nina");
        let removed = state.removed_bots.expect("a list");
        assert_eq!((removed.len(), &removed[0].bot_id), (1, pipa));
        let own = |has: &support::computer::Resident| has.at.bot == *bia;
        let has = tower.bots().into_iter().find(own).expect("kept");
        assert_eq!(has.publishes, Some(Publishes::AsksAlways));
    }
    world.stop().await;
    assert_eq!(world.count("SELECT count(*) FROM changes"), 0);
}

/// The same holds for who takes a device out at the terminal: one taken for removed would be in again. It holds
/// too for an update that was typed there.
#[tokio::test]
async fn nothing_is_removed_at_the_terminal_that_would_come_back_with_the_version_before() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let devices = json!({ "order": "devices" });
    let before = order(&world.socket(), devices.clone()).await;
    for typed_there in [false, true] {
        if !typed_there {
            starts(&mut web).await;
        }
        desk.goes(UpdatePhase::Changing);
        let changing = phase(&mut web, UpdatePhase::Changing).await;
        assert_eq!(changing.run.expect("a run").by.is_none(), typed_there);
        for remove in removals() {
            let told = order(&world.socket(), remove.clone()).await;
            assert_eq!(told, json!({ "told": "updating" }), "{remove}");
        }
        assert_eq!(order(&world.socket(), devices.clone()).await, before);
        let busy = rejected(CommandRejection::Busy);
        assert_eq!(phone.ask(post("ch_bento", "Durante")).await, busy);
        desk.goes_back();
        phase(&mut web, UpdatePhase::Idle).await;
    }
    for remove in removals() {
        assert_eq!(order(&world.socket(), remove).await["told"], "removed");
    }
}

/// A `back` typed on the computer runs `remove --all` against the version it brings, in a `changing` that is no
/// update. Refused, it could not take the devices out, and would undo itself.
#[tokio::test]
async fn a_back_takes_the_devices_out_while_it_changes_the_version() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    desk.repairs();
    // Whoever asks hears what the updater says now, so the service has heard it.
    assert_eq!(web.update().await.run, None);
    for remove in removals() {
        assert_eq!(order(&world.socket(), remove).await["told"], "removed");
    }
    let left = order(&world.socket(), json!({ "order": "devices" })).await;
    assert_eq!(left["devices"], json!([]));
}

/// The two orders of the terminal that take devices out: one, and all.
fn removals() -> [serde_json::Value; 2] {
    let one = json!({ "order": "remove", "clientId": "client_phone" });
    [one, json!({ "order": "removeAll" })]
}

// ---------- to leave ----------

#[tokio::test]
async fn a_leave_names_one_run_and_never_touches_the_next() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let first = starts_and_leaves(&mut web).await;
    let left = web.held.update.clone().expect("told").left.expect("one");
    assert_eq!((&left.run.run_id, left.by.is_some()), (&first, true));
    let second = starts(&mut web).await;
    assert_ne!(first, second);
    // It was left already. The one that is open goes on.
    assert_eq!(web.ask(leave(&first)).await, ALREADY);
    assert_eq!(web.update().await.run.expect("open").run_id, second);
    desk.fails(UpdateProblem::NetworkLost);
    phase(&mut web, UpdatePhase::Idle).await;
    world.stop().await;
    world.start().await;
    let mut web = world.client("web").await;
    let third = starts(&mut web).await;
    let not_found = rejected(CommandRejection::NotFound);
    for late in [&first, &second, &UpdateRunId("update_none".into())] {
        assert_eq!(web.ask(leave(late)).await, not_found, "{late:?}");
    }
    assert_eq!(web.update().await.run.expect("open").run_id, third);
    assert_eq!(BTreeSet::from([first.0, second.0, third.0]).len(), 3);
    let begun = words(&desk.orders());
    assert_eq!(begun.iter().filter(|(_, word)| *word == "leave").count(), 1);
}

/// What the updater says of the one before stays in its file, and it is told once.
#[tokio::test]
async fn an_end_that_stays_in_the_state_is_no_end_of_the_next_update() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let first = starts(&mut web).await;
    desk.fails(UpdateProblem::NetworkLost);
    phase(&mut web, UpdatePhase::Idle).await;
    let second = starts_and_leaves(&mut web).await;
    world.stop().await;
    world.start().await;
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(update.last.expect("an end").run.run_id, first);
    assert_eq!(update.left.expect("one").run.run_id, second);
    let third = starts(&mut web).await;
    let update = web.held.update.clone().expect("told");
    assert_eq!(update.last.expect("an end").run.run_id, first);
    world.pass(MINUTE);
    desk.fails(UpdateProblem::NetworkLost);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(update.last.expect("an end").run.run_id, third);
    assert_eq!(update.left, None);
}

/// Only the updater knows whether the change began.
#[tokio::test]
async fn a_leave_is_answered_by_what_the_updater_says() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    phone.state().await;
    let run = starts(&mut web).await;
    desk.goes(UpdatePhase::Building);
    phase(&mut web, UpdatePhase::Building).await;
    desk.is_quick(false);
    let asked = envelope(leave(&run));
    web.send(&asked).await;
    desk.until_ordered(2).await;
    desk.until_heard(3).await;
    // Nobody is told that it is being left while it may be too late.
    assert_eq!(phone.update().await.phase, UpdatePhase::Building);
    // Another device asks for the same, and it is one order.
    let too = envelope(leave(&run));
    phone.send(&too).await;
    desk.until_heard(3).await;
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
    world.pass(MINUTE / 2);
    desk.answers(OrderAnswer::Taken);
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, ACCEPTED);
    assert_eq!(soon(phone.reply_to(&too.command_id)).await, ALREADY);
    assert_eq!(
        web.held.update.as_ref().expect("told").phase,
        UpdatePhase::Leaving
    );
    // Whatever the updater says then, what was left does not go on to the change.
    desk.goes(UpdatePhase::Changing);
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
    desk.leaves(Some(2));
    let after = phase(&mut web, UpdatePhase::Idle).await;
    let left = after.left.expect("one");
    assert_eq!(left.by.expect("a device").device_name.as_str(), "web");
    assert_eq!(web.ask_with(&asked).await, ALREADY);
    let phases: Vec<UpdatePhase> = web
        .frames
        .iter()
        .filter_map(update_in)
        .map(|update| update.phase.clone())
        .collect();
    assert!(!phases.contains(&UpdatePhase::Changing), "{phases:?}");
}

#[tokio::test]
async fn a_leave_that_comes_too_late_changes_nothing() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.is_quick(false);
    let asked = envelope(leave(&run));
    web.send(&asked).await;
    desk.until_ordered(2).await;
    desk.goes(UpdatePhase::Changing);
    desk.reads();
    let too_late = rejected(CommandRejection::UpdateChanging);
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, too_late);
    assert_eq!(
        web.held.update.as_ref().expect("told").phase,
        UpdatePhase::Changing
    );
    assert_eq!(web.ask(leave(&run)).await, too_late);
    assert_eq!(desk.orders().len(), 2, "it was asked once");
    world.stop().await;
    desk.updated();
    world.start().await;
    let update = world.client("web").await.update().await;
    assert_eq!(update.last.expect("an end").run.run_id, run);
    assert_eq!(update.left, None);
}

/// A slow fetch keeps the updater from its orders. The device hears that nobody answers, and the order holds.
#[tokio::test]
async fn a_leave_without_an_answer_is_never_busy_and_still_holds() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.is_quick(false);
    let asked = envelope(leave(&run));
    web.send(&asked).await;
    desk.until_ordered(2).await;
    // The service counts the minute only once the order is out. It hears the updater after that.
    desk.until_heard(1).await;
    world.pass(MINUTE - Duration::from_secs(1));
    desk.until_heard(3).await;
    let waiting = web.update().await;
    assert_eq!(waiting.phase, UpdatePhase::Fetching);
    assert!(!web.held.commands.contains_key(&asked.command_id.0));
    world.pass(Duration::from_secs(1));
    let unreachable = rejected(CommandRejection::ComputerUnreachable);
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, unreachable);
    // The order stands. The same command, and another for the same, go on waiting for what comes of it.
    let too = envelope(leave(&run));
    web.send(&asked).await;
    web.send(&too).await;
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
    assert!(!web.held.commands.contains_key(&too.command_id.0));
    // The updater is not taken to be gone for that.
    let state = web.state().await;
    assert!(state.abilities.expect("there").contains(&Ability::Updates));
    desk.reads();
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, ACCEPTED);
    assert_eq!(soon(web.reply_to(&too.command_id)).await, ALREADY);
    let after = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(after.left.expect("one").run.run_id, run);
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
}

/// Whoever hears `busy` sends the same again by itself, maybe once the change began. So a leave never hears it:
/// not when its device has too much in flight, nor when the store fails, nor when the device is slow to read.
#[tokio::test]
async fn a_leave_never_hears_that_the_service_is_busy() {
    let limits = Limits {
        commands_in_flight: 40,
        busy_past_bytes: 4_000,
        ..Limits::default()
    };
    let (mut world, desk) = World::with_desk(limits).await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    let busy = rejected(CommandRejection::Busy);
    let unreachable = rejected(CommandRejection::ComputerUnreachable);
    let reads: Vec<_> = (0..40).map(|_| envelope(Command::ReadState)).collect();
    let asked = envelope(leave(&run));

    world.gate.freeze();
    for read in &reads {
        web.send(read).await;
    }
    web.send(&asked).await;
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, unreachable);
    // The service writes to a client on this thread, which stands still until the core is through.
    let last = envelope(leave(&UpdateRunId("update_none".into())));
    world.gate.thaw();
    for read in &reads {
        soon(web.reply_to(&read.command_id)).await;
    }
    world.gate.freeze();
    for read in &reads[..38] {
        web.send(read).await;
    }
    web.send(&last).await;
    // The core is through with the leave once it has this one.
    web.send(&envelope(Command::Ping)).await;
    soon(async {
        while world.queued().1 < 39 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    world.gate.thaw();
    while world.queued().1 > 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut heard = vec![];
    for read in &reads[..38] {
        heard.push(soon(web.reply_to(&read.command_id)).await);
    }
    assert!(heard.contains(&busy), "the device was never behind");
    let not_found = rejected(CommandRejection::NotFound);
    assert_eq!(soon(web.reply_to(&last.command_id)).await, not_found);

    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    let trigger = "CREATE TRIGGER fails BEFORE UPDATE ON update_run
                   BEGIN SELECT RAISE(ABORT, 'no'); END;";
    sql.execute_batch(trigger).expect("a trigger");
    drop(sql);
    world.start().await;
    let mut web = world.client("web").await;
    assert_eq!(web.ask_with(&asked).await, unreachable);
    world.stop().await;
    let sql = rusqlite::Connection::open(world.path()).expect("the store");
    sql.execute_batch("DROP TRIGGER fails").expect("dropped");
    drop(sql);
    world.start().await;
    // Nothing of it was done or remembered, so the same command does it now.
    let mut web = world.client("web").await;
    assert_eq!(web.ask_with(&asked).await, ACCEPTED);
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
}

/// It was too late, and the first answer did not say so. The same command says it.
#[tokio::test]
async fn a_leave_that_heard_no_answer_hears_later_that_it_was_too_late() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.is_quick(false);
    let asked = envelope(leave(&run));
    web.send(&asked).await;
    desk.until_ordered(2).await;
    // The service counts the minute only once the order is out. It hears the updater after that.
    desk.until_heard(1).await;
    world.pass(MINUTE);
    let unreachable = rejected(CommandRejection::ComputerUnreachable);
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, unreachable);
    desk.goes(UpdatePhase::Changing);
    desk.reads();
    let changing = rejected(CommandRejection::UpdateChanging);
    assert_eq!(web.ask_with(&asked).await, changing);
}

/// A device that is gone waits for nothing. The next that asks for the same is the first.
#[tokio::test]
async fn a_leave_whose_device_went_is_answered_to_nobody() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    phone.state().await;
    let run = starts(&mut web).await;
    desk.is_quick(false);
    web.send(&envelope(leave(&run))).await;
    desk.until_ordered(2).await;
    web.drop_connection().await;
    soon(async {
        while world.connected() > 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let asked = envelope(leave(&run));
    phone.send(&asked).await;
    desk.until_heard(3).await;
    desk.reads();
    assert_eq!(soon(phone.reply_to(&asked.command_id)).await, ACCEPTED);
    let update = phase(&mut phone, UpdatePhase::Idle).await;
    let by = update.left.expect("one").by.expect("a device");
    assert_eq!(by.device_name.as_str(), "web");
}

// ---------- a yes that the updater did not read ----------

/// Somebody who comes back after the updater went, before it read the order to begin.
async fn unread() -> (World, Desk, Client, UpdateRunId) {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    desk.is_quick(false);
    let run = starts(&mut web).await;
    desk.comes(false);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
    (world, desk, web, run)
}

#[tokio::test]
async fn a_yes_that_nobody_read_is_taken_back_while_the_updater_is_away() {
    let (world, desk, mut web, run) = unread().await;
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
    assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
    // The order to leave stands in the place of the one to begin.
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
    desk.until_heard(3).await;
    world.pass(MINUTE - Duration::from_secs(1));
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
    world.pass(Duration::from_secs(1));
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let left = update.left.expect("one");
    assert_eq!((left.run.run_id, left.at), (run.clone(), desk.now()));
    assert_eq!(left.by.expect("a device").device_name.as_str(), "web");
    assert_eq!((update.last, needs_of(&update.offer)), (None, None));
    assert_eq!(web.ask(leave(&run)).await, ALREADY);
    desk.comes(true);
    assert_eq!(web.closed().await, going_away());
    desk.reads();
    let mut web = world.client("web").await;
    assert_eq!(web.update().await.phase, UpdatePhase::Idle);
    assert_eq!(desk.begun(), []);
}

/// The updater read the order just before another took its place, and says so when it is back.
#[tokio::test]
async fn an_update_that_did_begin_is_told_as_one_whoever_took_the_yes_back() {
    let (world, desk, mut web, run) = unread().await;
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
    desk.comes(true);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    desk.read(1);
    desk.until_heard(3).await;
    world.pass(5 * MINUTE);
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
    desk.reads();
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let left = update.left.expect("one");
    assert_eq!((left.run.run_id, left.by.is_some()), (run, true));
    // Another time it is too late, whatever was told before.
    let run = starts(&mut web).await;
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
    desk.read(3);
    desk.goes(UpdatePhase::Changing);
    desk.reads();
    phase(&mut web, UpdatePhase::Changing).await;
    desk.goes_back();
    let last = phase(&mut web, UpdatePhase::Idle).await.last.expect("one");
    assert_eq!(
        (last.run.run_id, last.result),
        (run, UpdateResult::WentBack)
    );
}

#[tokio::test]
async fn a_yes_that_nobody_reads_in_ten_minutes_fails_and_begins_nothing_later() {
    let (world, desk, mut web, run) = unread().await;
    world.pass(10 * MINUTE - Duration::from_secs(1));
    desk.until_heard(3).await;
    assert_eq!(desk.orders().len(), 1);
    world.pass(Duration::from_secs(1));
    let orders = desk.until_ordered(2).await;
    assert_eq!(words(&orders), [(1, "start"), (2, "leave")]);
    desk.until_heard(3).await;
    // The updater may have read it just before, so nobody hears yet that it came to nothing.
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
    world.pass(MINUTE);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let last = update.last.expect("an end");
    assert_eq!(
        (last.run.run_id, last.problem),
        (run, Some(UpdateProblem::Interrupted))
    );
    assert_eq!((update.left, needs_of(&update.offer)), (None, None));
    desk.comes(true);
    assert_eq!(web.closed().await, going_away());
    desk.reads();
    assert_eq!(desk.begun(), []);
    let mut web = world.client("web").await;
    starts(&mut web).await;
    desk.reads();
    assert_eq!(desk.begun().len(), 1);
}

/// The same when the updater did read it, at the last moment: it is an update like any other from there.
#[tokio::test]
async fn an_update_that_began_after_all_goes_on_or_ends_as_one() {
    for too_late in [true, false] {
        let (world, desk, mut web, run) = unread().await;
        world.pass(10 * MINUTE);
        desk.until_ordered(2).await;
        desk.comes(true);
        assert_eq!(web.closed().await, going_away());
        desk.read(1);
        let mut web = world.client("web").await;
        let result = if too_late {
            desk.goes(UpdatePhase::Changing);
            phase(&mut web, UpdatePhase::Changing).await;
            desk.reads();
            desk.updated();
            (UpdateResult::Updated, None)
        } else {
            // Nobody left it but the service.
            desk.reads();
            (UpdateResult::Failed, Some(UpdateProblem::Interrupted))
        };
        let update = phase(&mut web, UpdatePhase::Idle).await;
        let last = update.last.expect("an end");
        assert_eq!((last.run.run_id, update.left), (run, None));
        assert_eq!((last.result, last.problem), result);
    }
}

#[tokio::test]
async fn an_old_wish_is_not_given_again_when_the_service_starts() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    desk.is_quick(false);
    let run = starts(&mut web).await;
    world.stop().await;
    world.pass(DAY);
    world.start().await;
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
    desk.reads();
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(update.phase, UpdatePhase::Idle);
    assert_eq!(update.last.expect("an end").run.run_id, run);
    assert_eq!(desk.begun(), []);
}

/// The folder is not to be written, before the order to begin or after it.
#[tokio::test]
async fn a_yes_is_taken_back_while_no_order_can_be_given() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    desk.is_quick(false);
    desk.shuts(true);
    let run = starts(&mut web).await;
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
    desk.until_heard(3).await;
    world.pass(MINUTE);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(update.left.expect("one").run.run_id, run);
    desk.shuts(false);
    let run = starts(&mut web).await;
    desk.shuts(true);
    assert_eq!(words(&desk.orders()), [(3, "start")]);
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
    desk.until_heard(3).await;
    world.pass(20 * MINUTE);
    desk.until_heard(3).await;
    // The order to begin stands there still, so this one is not over.
    assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
    desk.shuts(false);
    assert_eq!(words(&desk.until_ordered(2).await)[1..], [(4, "leave")]);
    desk.reads();
    phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(desk.begun(), []);
}

/// The yes was taken back, and the updater read it before it could be given the order to leave. That order is
/// still due: also to a service that ended in between and starts again.
#[tokio::test]
async fn a_yes_that_was_taken_back_and_then_begun_is_left_all_the_same() {
    for starts_again in [false, true] {
        let (mut world, desk) = world().await;
        let mut web = world.client("web").await;
        desk.is_quick(false);
        let run = starts(&mut web).await;
        desk.until_ordered(1).await;
        desk.shuts(true);
        assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
        if starts_again {
            world.stop().await;
        }
        desk.reads();
        assert_eq!(desk.begun().len(), 1);
        if starts_again {
            world.start().await;
            web = world.client("web").await;
        }
        desk.until_heard(3).await;
        assert_eq!(web.update().await.phase, UpdatePhase::Leaving);
        desk.shuts(false);
        assert_eq!(words(&desk.until_ordered(2).await)[1..], [(2, "leave")]);
        desk.reads();
        let update = web.until(|update| update.left.is_some()).await;
        assert_eq!(update.left.expect("one").run.run_id, run);
        assert_eq!((update.phase, update.last), (UpdatePhase::Idle, None));
    }
}

/// Whoever took it back has what they asked for, also when the updater would not have begun it.
#[tokio::test]
async fn a_yes_that_was_taken_back_and_then_refused_is_left() {
    for answer in [
        OrderAnswer::Busy,
        OrderAnswer::UpdateOpen,
        OrderAnswer::OfferGone,
    ] {
        let (world, desk) = world().await;
        let mut web = world.client("web").await;
        desk.is_quick(false);
        let run = starts(&mut web).await;
        assert_eq!(web.ask(leave(&run)).await, ACCEPTED);
        desk.says(|state| (state.order, state.answer) = (1, Some(answer)));
        let update = phase(&mut web, UpdatePhase::Idle).await;
        assert_eq!(update.left.expect("one").run.run_id, run);
        assert_eq!((update.last, desk.begun().len()), (None, 0));
    }
}

// ---------- three times, and other reasons ----------

#[tokio::test]
async fn after_three_failures_an_offer_needs_the_computer_and_those_that_were_left_do_not_count() {
    let (mut world, desk) = world().await;
    // The service counts too: this updater says nothing of it.
    let forget = |state: &mut central::updater::State| {
        let offer = state.offer.as_mut().expect("one");
        (offer.failures, offer.needs_computer) = (0, None);
    };
    for (n, name) in ["web", "phone", "third"].into_iter().enumerate() {
        let mut client = world.client(name).await;
        assert_eq!(needs(&client.update().await), None, "{n}");
        starts_and_leaves(&mut client).await;
        starts_and_leaves(&mut client).await;
        starts(&mut client).await;
        if n == 1 {
            // One of them went back, and the count is on the disk.
            world.stop().await;
            desk.goes_back();
            desk.says(forget);
            world.start().await;
        } else {
            desk.fails(UpdateProblem::NetworkLost);
            desk.says(forget);
            phase(&mut client, UpdatePhase::Idle).await;
        }
    }
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(needs(&update), Some(NeedsComputer::FailedThreeTimes));
    let old = update.offer.expect("one").offer_id;
    let refused = rejected(CommandRejection::NeedsComputer);
    assert_eq!(web.ask(start(&old)).await, refused);
    assert_eq!(desk.begun().len(), 9);
    // A newer one begins without that.
    desk.says(|state| state.offer = Some(offer("29")));
    let update = web.update().await;
    assert_eq!(needs(&update), None);
    starts(&mut web).await;
}

/// A success takes the count back, also when somebody brings the version of before back and tries again.
#[tokio::test]
async fn the_failures_before_a_success_do_not_count() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let fresh = |state: &mut central::updater::State| {
        (state.offer, state.running) = (Some(offer("28")), running("23"));
        (state.ended, state.left, state.looked) = (None, None, None);
    };
    for _ in 0..2 {
        starts(&mut web).await;
        desk.fails(UpdateProblem::NetworkLost);
        desk.says(|state| state.offer = Some(offer("28")));
        phase(&mut web, UpdatePhase::Idle).await;
    }
    starts(&mut web).await;
    desk.updated();
    phase(&mut web, UpdatePhase::Idle).await;
    desk.says(fresh);
    web.until(|update| update.offer.is_some()).await;
    starts(&mut web).await;
    desk.fails(UpdateProblem::NetworkLost);
    desk.says(|state| state.offer = Some(offer("28")));
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(
        update.last.as_ref().expect("one").result,
        UpdateResult::Failed
    );
    assert_eq!(needs(&update), None);
}

/// The page has a warning for a branch that was written anew, and it must not be lost behind the other reason.
#[tokio::test]
async fn of_two_reasons_the_one_with_a_warning_is_told() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    desk.says(|state| {
        let offer = state.offer.as_mut().expect("one");
        (offer.failures, offer.needs_computer) = (3, Some(NeedsComputer::HistoryChanged));
    });
    assert_eq!(
        needs(&web.update().await),
        Some(NeedsComputer::HistoryChanged)
    );
    // It was found out by the third time, and the file says only that there were three.
    desk.says(|state| {
        let offer = state.offer.as_mut().expect("one");
        (offer.failures, offer.needs_computer) = (2, None);
    });
    starts(&mut web).await;
    desk.fails(UpdateProblem::HistoryChanged);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(desk.state().offer.expect("one").failures, 3);
    assert_eq!(needs(&update), Some(NeedsComputer::HistoryChanged));
}

#[tokio::test]
async fn a_version_that_somebody_changed_at_the_computer_leaves_nothing_of_the_updates_before() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    starts(&mut web).await;
    desk.fails(UpdateProblem::NoRoom);
    phase(&mut web, UpdatePhase::Idle).await;
    starts_and_leaves(&mut web).await;
    let before = web.update().await;
    assert!(before.last.is_some() && before.left.is_some());
    world.stop().await;
    // The same number with another commit is another version.
    desk.says(|state| {
        let other = commit("99");
        (state.running.commit, state.offer) = (Some(other), None);
    });
    world.start().await;
    let after = world.client("web").await.update().await;
    assert_ne!(after.running.version_id, before.running.version_id);
    assert_eq!((after.last, after.left), (None, None));
    assert_eq!(after.notices, before.notices);
}

/// The contract needs a time here, and the updater has none for every version.
#[tokio::test]
async fn a_version_of_an_unknown_time_is_of_the_first_day_there_is() {
    let (world, desk) = world().await;
    desk.says(|state| (state.running.commit, state.running.made) = (None, None));
    let update = world.client("web").await.update().await;
    assert_eq!(update.running.made_at.0, "1970-01-01T00:00:00Z");
}

// ---------- begun or left at the computer ----------

#[tokio::test]
async fn an_update_begun_at_the_computer_has_no_device_and_no_notice() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    web.state().await;
    desk.goes(UpdatePhase::Fetching);
    let update = phase(&mut web, UpdatePhase::Fetching).await;
    assert_eq!(update.run.as_ref().expect("a run").by, None);
    assert!(update.notices.is_empty());
    // It is left there too, whether or not the updater says that it is being left.
    desk.goes(UpdatePhase::Leaving);
    phase(&mut web, UpdatePhase::Leaving).await;
    desk.idles();
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(update.left.expect("one").by, None);
    // Another one comes and goes while nobody hears it.
    world.pass(MINUTE);
    desk.fails(UpdateProblem::NoRoom);
    let update = web.until(|update| update.last.is_some()).await;
    let last = update.last.expect("an end");
    assert_eq!(
        (last.run.by, last.problem),
        (None, Some(UpdateProblem::NoRoom))
    );
    assert_eq!(desk.orders(), []);
}

/// A part of FoldBots was gone, and the updater starts the version that runs again. It says `changing`
/// meanwhile, as in a `back`, and no update is under way.
#[tokio::test]
async fn a_change_with_no_update_is_none() {
    for known in [true, false] {
        let (mut world, desk) = world().await;
        let mut web = world.client("web").await;
        let first = starts(&mut web).await;
        desk.fails(UpdateProblem::NetworkLost);
        let before = phase(&mut web, UpdatePhase::Idle).await;
        if !known {
            desk.says(|state| state.offer = None);
        }
        world.pass(MINUTE);
        desk.repairs();
        // The services are away meanwhile, and one of them may be there before it is over.
        world.stop().await;
        world.start().await;
        let mut web = world.client("web").await;
        let state = web.state().await;
        assert!(state.abilities.expect("there").contains(&Ability::Updates));
        let update = state.update.expect("known");
        assert_eq!((&update.phase, &update.run), (&UpdatePhase::Idle, &None));
        world.pass(MINUTE);
        desk.idles();
        let after = web.update().await;
        assert_eq!((&after.phase, &after.run), (&UpdatePhase::Idle, &None));
        assert_eq!((&after.last, &after.left), (&before.last, &None), "{known}");
        assert_eq!(after.last.expect("an end").run.run_id, first);
        assert_eq!(after.notices, before.notices);
        let failures = after.offer.map(|offer| offer.needs_computer);
        assert_eq!(failures, known.then_some(None));
    }
}

/// The updater puts things right after it was killed in the middle, and says only then how it ended.
#[tokio::test]
async fn an_update_waits_for_its_end_while_the_updater_puts_things_right() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    let mut began = None;
    desk.says(|state| began = state.run.take());
    desk.until_heard(3).await;
    assert_eq!(web.update().await.run.expect("open").run_id, run);
    desk.says(|state| state.run = began);
    desk.goes_back();
    let last = phase(&mut web, UpdatePhase::Idle).await.last.expect("one");
    assert_eq!(
        (last.run.run_id, last.result),
        (run, UpdateResult::WentBack)
    );
}

/// `run_order` says whose an update is, so one of the same offer that was typed is not a device's.
#[tokio::test]
async fn an_update_is_told_from_another_by_its_order() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let first = starts(&mut web).await;
    world.stop().await;
    // It failed, and somebody typed `update` for the same offer before the service was back.
    world.pass(MINUTE);
    desk.fails(UpdateProblem::NetworkLost);
    world.pass(MINUTE);
    let typed = desk.now();
    desk.goes(UpdatePhase::Fetching);
    world.pass(MINUTE);
    desk.goes(UpdatePhase::Building);
    world.start().await;
    let mut web = world.client("web").await;
    let update = web.update().await;
    let run = update.run.expect("a run");
    assert_eq!((&run.by, &run.at), (&None, &typed));
    assert_ne!(run.run_id, first);
    let last = update.last.expect("an end");
    assert_eq!((&last.run.run_id, last.run.by.is_some()), (&first, true));
    // The end of the first is still in the file when the second is left, and is not told again.
    desk.idles();
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(update.last, Some(last));
    let left = update.left.expect("one");
    assert_eq!((left.run.run_id, left.by), (run.run_id, None));
}

/// One that somebody began and left at the computer while the service was away is told as well, once.
#[tokio::test]
async fn an_update_that_was_left_while_nobody_heard_is_told_once() {
    let (mut world, desk) = world().await;
    world.stop().await;
    let began = desk.now();
    desk.goes(UpdatePhase::Fetching);
    world.pass(MINUTE);
    desk.idles();
    world.start().await;
    let mut web = world.client("web").await;
    let left = web.update().await.left.expect("one");
    assert_eq!((&left.by, &left.run.by), (&None, &None));
    assert_eq!((&left.run.at, &left.at), (&began, &desk.now()));
    world.stop().await;
    world.start().await;
    let again = world.client("web").await.update().await.left;
    assert_eq!(again, Some(left));
}

/// A device asked to leave it, and somebody at the computer did so first.
#[tokio::test]
async fn an_update_that_was_left_at_the_computer_first_names_no_device() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.is_quick(false);
    let asked = envelope(leave(&run));
    web.send(&asked).await;
    desk.until_ordered(2).await;
    desk.idles();
    desk.reads();
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, ACCEPTED);
    let left = web.update().await.left.expect("one");
    assert_eq!((left.run.run_id, left.by), (run, None));
}

// ---------- the look ----------

#[tokio::test]
async fn one_look_serves_every_device_and_the_next_waits_a_minute() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let update = web.update().await;
    assert_eq!(update.look, None, "nobody asked yet");
    let look = || Command::LookForUpdate;
    assert_eq!(web.ask(look()).await, ACCEPTED);
    assert_eq!(phone.ask(look()).await, ALREADY);
    // Nothing begins in the middle of a look.
    let offer = web.update().await.offer.expect("one").offer_id;
    let busy = rejected(CommandRejection::Busy);
    assert_eq!(web.ask(start(&offer)).await, busy);
    world.pass(Duration::from_secs(5));
    desk.found(None);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let looked = update.look.expect("an answer");
    assert_eq!((looked.at, looked.failed), (desk.now(), false));
    assert_eq!(update.offer, None);
    world.pass(MINUTE - Duration::from_secs(1));
    assert_eq!(phone.ask(look()).await, ALREADY);
    assert_eq!(desk.orders().len(), 1);
    world.pass(Duration::from_secs(1));
    assert_eq!(phone.ask(look()).await, ACCEPTED);
    assert_eq!(words(&desk.orders()), [(1, "look"), (2, "look")]);
    // It gets no answer from where the versions are.
    world.pass(Duration::from_secs(5));
    let now = desk.now();
    desk.says(|state| {
        (state.phase, state.since) = (UpdatePhase::Idle, now.clone());
        state.looked = Some((now, true));
    });
    let failed = phase(&mut web, UpdatePhase::Idle).await;
    assert!(failed.look.expect("an answer").failed);
    // The updater still tells of that look, and nobody asked the service that starts.
    world.stop().await;
    world.start().await;
    assert_eq!(world.client("web").await.update().await.look, None);
}

#[tokio::test]
async fn a_look_the_updater_never_answers_fails_after_a_minute() {
    let (world, desk) = world().await;
    desk.is_quick(false);
    let mut web = world.client("web").await;
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    world.pass(MINUTE - Duration::from_secs(1));
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Looking);
    world.pass(Duration::from_secs(1));
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert!(update.look.expect("an answer").failed);
    assert!(update.offer.is_some(), "the offer from before stays");
    // It counts as a look all the same.
    assert_eq!(web.ask(Command::LookForUpdate).await, ALREADY);
    assert_eq!(desk.orders().len(), 1);
}

/// The page has no bound of its own for a look, so the service ends each.
#[tokio::test]
async fn a_look_ends_when_the_updater_goes_in_the_middle_of_it() {
    let (mut world, desk) = world().await;
    desk.is_quick(false);
    let mut web = world.client("web").await;
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    desk.goes(UpdatePhase::Looking);
    desk.until_heard(3).await;
    desk.comes(false);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(update.phase, UpdatePhase::Idle);
    assert!(update.look.expect("an answer").failed);
    // The next service was asked for none, and what the updater said last is that it looks.
    world.stop().await;
    world.start().await;
    let update = world.client("web").await.update().await;
    assert_eq!((update.phase, update.look), (UpdatePhase::Idle, None));
}

// ---------- the updater comes and goes ----------

fn going_away() -> Closed {
    Some((1001, "goingAway".into()))
}

/// No event says that an ability came or went, so whoever is connected reads the state again.
/// The updater does one thing at a time, and would refuse it. No notice is left of a yes that began nothing.
#[tokio::test]
async fn no_update_begins_while_the_computer_looks() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let busy = rejected(CommandRejection::Busy);
    // At the computer, and then for a device whose order nobody read yet.
    desk.goes(UpdatePhase::Looking);
    assert_eq!(web.ask(start(&offer)).await, busy);
    desk.idles();
    desk.is_quick(false);
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    assert_eq!(web.ask(start(&offer)).await, busy);
    let update = web.update().await;
    assert_eq!((update.run, update.notices.len()), (None, 0));
    assert_eq!(words(&desk.orders()), [(1, "look")]);
}

/// A look that never ends is one that got no answer, whoever asked for it. If it ends after all, that is told.
#[tokio::test]
async fn a_look_that_the_updater_never_ends_fails_after_five_minutes() {
    for asks in [true, false] {
        let (world, desk) = world().await;
        let mut web = world.client("web").await;
        web.state().await;
        if asks {
            assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
        } else {
            desk.goes(UpdatePhase::Looking);
        }
        desk.until_heard(3).await;
        world.pass(5 * MINUTE - Duration::from_secs(1));
        desk.until_heard(3).await;
        assert_eq!(web.update().await.phase, UpdatePhase::Looking);
        world.pass(Duration::from_secs(1));
        let update = phase(&mut web, UpdatePhase::Idle).await;
        let ended = (desk.now(), true);
        let look = update.look.map(|look| (look.at, look.failed));
        assert_eq!(look, asks.then_some(ended), "{asks}");
        // It is not told as looking again, and another look begins none.
        world.pass(2 * MINUTE);
        assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
        let update = phase(&mut web, UpdatePhase::Idle).await;
        assert!(update.look.expect("one").failed);
        world.pass(MINUTE);
        desk.found(Some(offer("29")));
        let update = web
            .until(|update| update.look.as_ref().is_some_and(|look| !look.failed))
            .await;
        assert_eq!(update.look.expect("one").at, desk.now());
    }
}

/// Only two answers say that a look was done, or need not be. After any other nobody looked, and an older look
/// that the file still tells of is not this one.
#[tokio::test]
async fn a_look_that_was_refused_or_cut_off_is_told_as_failed() {
    for (answer, failed) in [
        (OrderAnswer::UpdateOpen, true),
        (OrderAnswer::Busy, true),
        (OrderAnswer::OfferGone, true),
        (OrderAnswer::NeedsComputer, true),
        (OrderAnswer::Taken, true),
        (OrderAnswer::TooSoon, false),
    ] {
        let (world, desk) = world().await;
        desk.found(Some(offer("28")));
        world.pass(5 * MINUTE);
        let mut web = world.client("web").await;
        web.state().await;
        desk.is_quick(false);
        assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
        desk.answers(answer);
        let update = web.until(|update| update.look.is_some()).await;
        assert_eq!(update.look.expect("one").failed, failed, "{answer:?}");
    }
}

#[tokio::test]
async fn every_client_connects_again_when_the_updater_goes_and_when_it_comes_back() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let mut phone = world.client("phone").await;
    let run = starts(&mut web).await;
    desk.comes(false);
    assert_eq!(web.closed().await, going_away());
    assert_eq!(phone.closed().await, going_away());
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(!state.abilities.expect("there").contains(&Ability::Updates));
    // What was known is still told, and nothing can be asked for.
    let update = state.update.expect("known");
    assert_eq!(update.phase, UpdatePhase::Fetching);
    let unreachable = rejected(CommandRejection::ComputerUnreachable);
    assert_eq!(web.ask(leave(&run)).await, unreachable);
    desk.comes(true);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(state.abilities.expect("there").contains(&Ability::Updates));
    assert_eq!(web.ask(leave(&run)).await, ACCEPTED);

    phase(&mut web, UpdatePhase::Idle).await;
    desk.comes(false);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    for command in [Command::LookForUpdate, start(&offer)] {
        assert_eq!(web.ask(command).await, unreachable);
    }
    assert_eq!(web.update().await.notices.len(), 1);
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "leave")]);
}

#[tokio::test]
async fn the_updater_is_read_while_something_is_under_way_and_not_otherwise() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    web.state().await;
    // The reads that wait on the core's desk end, and then ten ticks ask only whether there is anything new. If
    // it went on reading, they would never be ten in a row.
    let is_quiet = || {
        let desk = desk.clone();
        soon(async move {
            let mut before = desk.heard();
            while desk.heard().1 < before.1 + 10 {
                tokio::time::sleep(Duration::from_millis(1)).await;
                if desk.heard().0 > before.0 {
                    before = desk.heard();
                }
            }
        })
    };
    is_quiet().await;
    starts(&mut web).await;
    desk.until_heard(5).await;
    desk.fails(UpdateProblem::NoRoom);
    phase(&mut web, UpdatePhase::Idle).await;
    is_quiet().await;
}

#[tokio::test]
async fn what_cannot_be_read_changes_nothing_for_a_minute_and_then_nobody_is_there() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    let before = web.update().await;
    desk.garbles(true);
    desk.goes(UpdatePhase::Building);
    world.pass(MINUTE - Duration::from_secs(1));
    desk.until_heard(5).await;
    assert_eq!(web.update().await, before);
    desk.garbles(false);
    phase(&mut web, UpdatePhase::Building).await;
    desk.garbles(true);
    desk.until_heard(2).await;
    world.pass(MINUTE);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(!state.abilities.expect("there").contains(&Ability::Updates));
    let update = state.update.expect("known");
    assert_eq!(update.phase, UpdatePhase::Building);
    assert_eq!(update.run.expect("a run").run_id, run);
}

/// The same while nothing is under way: the file is read again until it can be, or until the minute is over.
#[tokio::test]
async fn what_cannot_be_read_is_read_again_while_nothing_is_under_way() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    web.state().await;
    desk.garbles(true);
    desk.until_heard(5).await;
    world.pass(MINUTE);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(!state.abilities.expect("there").contains(&Ability::Updates));
    desk.garbles(false);
    assert_eq!(web.closed().await, going_away());
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(state.abilities.expect("there").contains(&Ability::Updates));
}

// ---------- the orders ----------

#[tokio::test]
async fn an_order_without_an_answer_is_given_again_after_a_stop_and_begins_one_update() {
    let (mut world, desk) = world().await;
    desk.is_quick(false);
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    // Minutes without an answer say nothing of the updater.
    world.pass(9 * MINUTE);
    desk.until_heard(5).await;
    assert_eq!(web.update().await.run.expect("open").run_id, run);
    assert_eq!(desk.orders().len(), 1);
    world.stop().await;
    world.start().await;
    assert_eq!(words(&desk.orders()), [(1, "start"), (1, "start")]);
    desk.reads();
    let mut web = world.client("web").await;
    desk.goes(UpdatePhase::Building);
    assert_eq!(web.update().await.run.expect("open").run_id, run);
    // It was taken, so no stop gives it again.
    world.stop().await;
    world.start().await;
    assert_eq!(desk.orders().len(), 2);
    assert_eq!(desk.begun().len(), 1);
}

/// A full disk took the updater's own file, and it counts from the start again.
#[tokio::test]
async fn an_updater_that_forgot_its_orders_is_not_given_the_same_one_again() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.goes(UpdatePhase::Building);
    phase(&mut web, UpdatePhase::Building).await;
    desk.says(|state| (state.order, state.answer) = (0, None));
    desk.until_heard(3).await;
    assert_eq!(web.update().await.phase, UpdatePhase::Building);
    world.stop().await;
    world.start().await;
    assert_eq!(desk.orders().len(), 1);
    // The updater may also take the order in the file for one it was too busy for.
    desk.says(|state| (state.order, state.answer) = (1, Some(OrderAnswer::Busy)));
    // And that it does nothing now does not say that somebody left it.
    desk.forgets();
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!((&update.phase, &update.left), (&UpdatePhase::Idle, &None));
    let last = update.last.expect("an end");
    assert_eq!(
        (last.run.run_id, last.problem),
        (run, Some(UpdateProblem::Interrupted))
    );
    starts(&mut web).await;
    assert_eq!(words(&desk.orders()), [(1, "start"), (2, "start")]);
}

/// It forgot them all, and says of none that it took it. Nobody left the update.
#[tokio::test]
async fn an_update_is_lost_when_the_updater_knows_no_order_any_more() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let run = starts(&mut web).await;
    desk.until_heard(3).await;
    desk.says(|state| {
        (state.order, state.answer, state.run) = (0, None, None);
        state.phase = UpdatePhase::Idle;
    });
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let last = update.last.expect("an end");
    assert_eq!(
        (last.run.run_id, last.problem),
        (run, Some(UpdateProblem::Interrupted))
    );
    assert_eq!(update.left, None);
}

/// The update stops the service that asked for it, so the wish and the notice are on the disk before anybody
/// is asked, and nobody hears of it before that either.
#[tokio::test]
async fn the_notice_and_the_wish_are_in_the_store_before_the_updater_is_asked() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let (seen, mut sees) = tokio::sync::mpsc::unbounded_channel();
    let store = world.path();
    let asked = desk.clone();
    world.gate.show(move |step| {
        // The service has its store to itself, so this reads a copy of what is on the disk.
        let folder = folder();
        let copy = folder.path().join("central.db");
        Copied::of(&store).to(&copy);
        let kept = |table: &str| count(&copy, &format!("SELECT count(*) FROM {table}"));
        let kept = (kept("update_run"), kept("update_notices"));
        seen.send((step, kept, asked.orders().len())).ok();
    });
    assert_eq!(web.ask(start(&offer)).await, ACCEPTED);
    let mut steps = vec![];
    while !steps.contains(&(Step::Told, (1, 1), 1)) {
        steps.push(soon(sees.recv()).await.expect("a step"));
    }
    let committed = (Step::Committed, (1, 1), 0);
    assert!(steps.contains(&(Step::Applied, (0, 0), 0)), "{steps:?}");
    assert!(steps.contains(&committed), "{steps:?}");
    let early = |(_, kept, asked): &&(Step, (i64, i64), usize)| *asked > 0 && *kept != (1, 1);
    assert_eq!(steps.iter().find(early), None, "{steps:?}");
}

/// An older copy of the store does not know the last order it gave, and that one may still stand there with no
/// answer.
#[tokio::test]
async fn a_new_order_has_a_greater_number_than_the_one_that_stands_there() {
    let (mut world, desk, folder) = behind_files().await;
    let sits = desk.sit_at(folder.path());
    sits.abort();
    let put = |number: u64| {
        let order = format!("format=1\nnumber={number}\nword=look\n");
        lay(folder.path(), "asked", order.as_bytes());
    };
    for (there, next) in [(40, 41), (1_000_001, 42)] {
        put(there);
        world.start().await;
        let mut web = world.client("web").await;
        web.update().await;
        assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
        assert_eq!(asked(folder.path()).expect("an order").number, next);
        world.stop().await;
    }
}

/// A number out of nowhere, once. The service does not go on from it, and says that it cannot ask for anything;
/// what the page has the owner type puts it right.
#[tokio::test]
async fn a_number_out_of_nowhere_takes_the_button_away_until_the_file_is_put_right() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    starts_and_leaves(&mut web).await;
    let has_button = |state: &StateRead| {
        let abilities = state.abilities.as_ref().expect("there");
        abilities.contains(&Ability::Updates)
    };
    assert!(has_button(&web.state().await));
    for order in [999_999_999_999_999_999, 1_000_003] {
        desk.says(|state| state.order = order);
        assert_eq!(web.closed().await, going_away(), "{order}");
        web = world.client("web").await;
        let state = web.state().await;
        assert!(!has_button(&state), "{order}");
        // It still says which version runs.
        let offer = state.update.expect("known").offer.expect("one").offer_id;
        let unreachable = rejected(CommandRejection::ComputerUnreachable);
        assert_eq!(web.ask(Command::LookForUpdate).await, unreachable);
        assert_eq!(web.ask(start(&offer)).await, unreachable);
        assert_eq!(desk.orders().len(), 2);
        // It says the same when it starts again, and has nothing of that number.
        world.stop().await;
        assert_eq!(world.count("SELECT number FROM updates"), 2);
        world.start().await;
        web = world.client("web").await;
        assert!(!has_button(&web.state().await), "{order}");
        desk.says(|state| (state.order, state.answer) = (0, None));
        assert_eq!(web.closed().await, going_away(), "{order}");
        web = world.client("web").await;
        assert!(has_button(&web.state().await), "{order}");
    }
    starts(&mut web).await;
    assert_eq!(desk.orders().last().expect("one").number, 3);
    assert_eq!(desk.begun().len(), 2);
}

#[tokio::test]
async fn an_order_that_cannot_be_given_is_tried_again() {
    let (world, desk) = world().await;
    desk.shuts(true);
    let mut web = world.client("web").await;
    starts(&mut web).await;
    desk.until_heard(5).await;
    assert_eq!(desk.orders(), []);
    desk.shuts(false);
    assert_eq!(words(&desk.until_ordered(1).await), [(1, "start")]);

    // The same goes for the leave of one that the updater took.
    desk.goes(UpdatePhase::Building);
    let run = phase(&mut web, UpdatePhase::Building)
        .await
        .run
        .expect("a run");
    desk.shuts(true);
    let asked = envelope(leave(&run.run_id));
    web.send(&asked).await;
    desk.until_heard(5).await;
    assert_eq!(desk.orders().len(), 1);
    desk.shuts(false);
    assert_eq!(soon(web.reply_to(&asked.command_id)).await, ACCEPTED);
    let orders = [(1, "start"), (2, "leave")];
    assert_eq!(words(&desk.orders()), orders);
}

/// The device was told that it began, so what the updater refuses then has an end.
#[tokio::test]
async fn an_update_that_the_updater_refuses_ends_and_does_not_count() {
    let (world, desk) = world().await;
    desk.is_quick(false);
    let mut orders = 0;
    for (device, (answer, problem)) in ["web", "phone", "third", "a"].into_iter().zip([
        (OrderAnswer::OfferGone, UpdateProblem::Interrupted),
        (OrderAnswer::NeedsComputer, UpdateProblem::NeedsComputer),
        (OrderAnswer::NeedsComputer, UpdateProblem::HistoryChanged),
        (OrderAnswer::UpdateOpen, UpdateProblem::Interrupted),
    ]) {
        let mut client = world.client(device).await;
        let run = starts(&mut client).await;
        orders += 1;
        desk.until_ordered(orders).await;
        if problem == UpdateProblem::HistoryChanged {
            let why = Some(NeedsComputer::HistoryChanged);
            desk.says(|state| state.offer.as_mut().expect("one").needs_computer = why);
        }
        desk.answers(answer);
        let update = client.until(|update| update.run.is_none()).await;
        let last = update.last.expect("an end");
        assert_eq!((last.run.run_id, last.problem), (run, Some(problem)));
        desk.says(|state| state.offer = Some(offer(if orders == 3 { "29" } else { "28" })));
    }
    // An update from the computer won, and it is there under a name of its own.
    desk.goes(UpdatePhase::Fetching);
    let mut web = world.client("web").await;
    let update = web.update().await;
    assert_eq!(update.run.expect("a run").by, None);
    desk.idles();
    let update = web.update().await;
    assert_eq!(
        needs(&update),
        None,
        "four that never began are no failures"
    );
}

#[tokio::test]
async fn an_updater_at_work_with_something_else_is_asked_again_for_two_minutes() {
    let (world, desk) = world().await;
    desk.is_quick(false);
    let mut web = world.client("web").await;
    starts(&mut web).await;
    desk.answers(OrderAnswer::Busy);
    desk.until_heard(3).await;
    assert_eq!(desk.orders().len(), 1, "not at once");
    world.pass(Duration::from_secs(5));
    let orders = desk.until_ordered(2).await;
    assert_eq!(words(&orders), [(1, "start"), (2, "start")]);
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
    desk.answers(OrderAnswer::Busy);
    world.pass(2 * MINUTE);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    let problem = update.last.expect("an end").problem;
    assert_eq!(problem, Some(UpdateProblem::Interrupted));
    assert_eq!(desk.begun(), []);
}

// ---------- the bounds ----------

/// The clock of the computer was a year ahead for a moment. What the updater wrote then is told as of the time
/// it was heard at, and nothing that comes later is born in that year.
#[tokio::test]
async fn a_time_far_ahead_is_not_carried_forward() {
    let (mut world, desk) = world().await;
    let mut web = world.client("web").await;
    starts(&mut web).await;
    let ahead = desk.at(world.now.load(Ordering::SeqCst) + 365 * 24 * 60 * 60 * 1000);
    world.pass(MINUTE);
    ahead.goes(UpdatePhase::Building);
    let since = phase(&mut web, UpdatePhase::Building).await.since;
    assert_eq!(since, desk.now());
    world.pass(MINUTE);
    ahead.fails(UpdateProblem::CannotBuild);
    let told = phase(&mut web, UpdatePhase::Idle).await;
    let last = told.last.clone().expect("an end");
    assert_eq!((&told.since, &last.at), (&desk.now(), &desk.now()));
    // It is one end, also to a service that starts again and hears the same of another time.
    world.pass(MINUTE);
    world.stop().await;
    world.start().await;
    let mut web = world.client("web").await;
    let again = web.update().await;
    assert_eq!(again.last, Some(last));
    assert_eq!(needs(&again), None, "a second failure");
    // The next one is born now, and gets the two minutes that every one has.
    desk.is_quick(false);
    world.pass(MINUTE);
    starts(&mut web).await;
    let run = web.held.update.clone().expect("told").run.expect("a run");
    assert_eq!(run.at, desk.now());
    desk.answers(OrderAnswer::Busy);
    desk.until_heard(3).await;
    world.pass(Duration::from_secs(5));
    let given = desk.until_ordered(3).await;
    assert_eq!(words(&given)[1..], [(2, "start"), (3, "start")]);
    assert_eq!(web.update().await.phase, UpdatePhase::Fetching);
}

/// What the service itself told is ahead of a clock that was set back, and what it tells next is after that.
/// How long it waits does not depend on it.
#[tokio::test]
async fn an_update_waits_as_long_after_the_clock_was_set_back() {
    let (world, desk) = world().await;
    let mut web = world.client("web").await;
    starts_and_leaves(&mut web).await;
    world.set_by.store(-3_600_000, Ordering::SeqCst);
    desk.is_quick(false);
    starts(&mut web).await;
    desk.answers(OrderAnswer::Busy);
    desk.until_heard(3).await;
    world.pass(Duration::from_secs(5));
    desk.until_ordered(4).await;
    desk.answers(OrderAnswer::Busy);
    world.pass(2 * MINUTE);
    let update = phase(&mut web, UpdatePhase::Idle).await;
    assert_eq!(
        update.last.expect("an end").problem,
        Some(UpdateProblem::Interrupted)
    );
}

#[tokio::test]
async fn a_device_starts_five_updates_an_hour_and_all_of_them_twenty() {
    let (mut world, desk) = world().await;
    let busy = rejected(CommandRejection::Busy);
    let devices = ["web", "phone", "third", "a"];
    for name in devices {
        let mut client = world.client(name).await;
        for _ in 0..5 {
            starts_and_leaves(&mut client).await;
        }
        let offer = client.update().await.offer.expect("one").offer_id;
        assert_eq!(client.ask(start(&offer)).await, busy, "{name}");
        // Across a stop too.
        if name == "web" {
            world.stop().await;
            world.start().await;
            let mut client = world.client(name).await;
            assert_eq!(client.ask(start(&offer)).await, busy);
        }
    }
    let mut other = world.client("b").await;
    let offer = other.update().await.offer.expect("one").offer_id;
    let yes = envelope(start(&offer));
    assert_eq!(other.ask_with(&yes).await, busy, "twenty in all");
    let begun = desk.begun().len();
    assert_eq!(begun, 20);
    world.pass(60 * MINUTE);
    // No refusal for now is remembered as an answer.
    assert_eq!(other.ask_with(&yes).await, ACCEPTED);
    // Of all those, each device left one notice for each offer.
    assert_eq!(other.update().await.notices[0].waiting, 4);
}

// ---------- the real files ----------

/// A folder as the script makes it.
fn folder() -> tempfile::TempDir {
    let alone = std::fs::Permissions::from_mode(0o700);
    let folder = tempfile::Builder::new().permissions(alone).tempdir();
    folder.expect("a folder")
}

/// Four devices hold back every other. The owner removes one, and need not wait for the hour to end.
#[tokio::test]
async fn the_updates_of_a_removed_device_hold_back_nobody() {
    let (world, _desk) = world().await;
    for name in ["phone", "third", "a", "b"] {
        let mut client = world.client(name).await;
        for _ in 0..5 {
            starts_and_leaves(&mut client).await;
        }
    }
    let mut web = world.client("web").await;
    let offer = web.update().await.offer.expect("one").offer_id;
    let busy = rejected(CommandRejection::Busy);
    assert_eq!(web.ask(start(&offer)).await, busy);
    let gone = web.ask(remove(&ClientId("client_a".into()))).await;
    assert!(matches!(gone, Reply::DevicesRemoved(_)), "{gone:?}");
    for _ in 0..5 {
        starts_and_leaves(&mut web).await;
    }
    // The others count as before.
    assert_eq!(web.ask(start(&offer)).await, busy);
    let mut phone = world.client("phone").await;
    assert_eq!(phone.ask(start(&offer)).await, busy);
}

async fn behind_files() -> (World, Desk, tempfile::TempDir) {
    let (mut world, desk) = world().await;
    world.stop().await;
    let folder = folder();
    world.desk = None;
    world.update_folder = Some(folder.path().to_owned());
    (world, desk, folder)
}

#[tokio::test]
async fn an_update_goes_all_the_way_over_the_two_files() {
    let (mut world, desk, folder) = behind_files().await;
    let sits = desk.sit_at(folder.path());
    world.start().await;
    let mut web = world.client("web").await;
    let state = web.state().await;
    assert!(state.abilities.expect("there").contains(&Ability::Updates));
    assert_eq!(web.ask(Command::LookForUpdate).await, ACCEPTED);
    desk.until_ordered(1).await;
    world.pass(MINUTE);
    desk.found(Some(offer("28")));
    web.until(|u| u.phase == UpdatePhase::Idle && u.look.is_some())
        .await;
    let left = starts(&mut web).await;
    // An order takes the place of one that was not read yet, and here each of the four is to be read.
    desk.until_ordered(2).await;
    assert_eq!(web.ask(leave(&left)).await, ACCEPTED);
    if web.held.update.as_ref().expect("one").phase != UpdatePhase::Idle {
        phase(&mut web, UpdatePhase::Idle).await;
    }
    let run = starts(&mut web).await;
    assert_eq!(
        words(&desk.until_ordered(4).await),
        [(1, "look"), (2, "start"), (3, "leave"), (4, "start")]
    );
    let file = |name: &str| std::fs::metadata(folder.path().join(name));
    assert!(file("asked.new").is_err(), "it was renamed");
    desk.goes(UpdatePhase::Changing);
    phase(&mut web, UpdatePhase::Changing).await;
    world.stop().await;
    desk.updated();
    world.start().await;
    let update = {
        let mut web = world.client("web").await;
        let update = web.update().await;
        if update.last.is_none() {
            web.until(|update| update.last.is_some()).await
        } else {
            update
        }
    };
    assert_eq!(update.last.expect("an end").run.run_id, run);
    assert!(!sits.is_finished(), "an order was not as the page has it");
    sits.abort();
    assert_eq!(asked(folder.path()).expect("the last order").number, 4);
}

#[tokio::test]
async fn a_state_that_is_not_as_it_must_be_makes_nobody() {
    let (mut world, desk, folder) = behind_files().await;
    let good = written(&desk.state());
    let state = folder.path().join("state");
    let link = folder.path().join("other");
    let put = |text: &str| lay(folder.path(), "state", text.as_bytes());
    let bad: [(&str, &dyn Fn()); 8] = [
        ("missing", &|| {}),
        ("empty", &|| put("")),
        ("half", &|| put(&good[..good.len() / 2])),
        ("too long", &|| {
            put(&format!("{good}x={}\n", "x".repeat(8192)))
        }),
        ("of another format", &|| {
            put(&good.replace("format=1", "format=2"))
        }),
        ("a link", &|| {
            std::fs::write(&link, &good).expect("written");
            std::os::unix::fs::symlink(&link, &state).expect("a link");
        }),
        ("open to others", &|| {
            put(&good);
            std::fs::set_permissions(&state, PermissionsExt::from_mode(0o644)).expect("chmod");
        }),
        ("a line of a log", &|| {
            put(&format!("{good}error: could not compile /home/{SECRET}\n"));
        }),
    ];
    for (what, make) in bad {
        std::fs::remove_file(&state).ok();
        make();
        world.start().await;
        let mut web = world.client("web").await;
        let read = web.state().await;
        assert_eq!(read.update, None, "{what}");
        assert!(!read.abilities.expect("there").contains(&Ability::Updates));
        let gone = web.ask(start(&UpdateOfferId("offer".into()))).await;
        assert_eq!(gone, rejected(CommandRejection::OfferGone), "{what}");
        let look = web.ask(Command::LookForUpdate).await;
        assert_eq!(look, rejected(CommandRejection::ComputerUnreachable));
        // Once it is whole, everybody reads again.
        std::fs::remove_file(&state).ok();
        put(&good);
        assert_eq!(web.closed().await, going_away(), "{what}");
        assert!(world.client("web").await.update().await.offer.is_some());
        world.stop().await;
    }
    assert_eq!(asked(folder.path()), None);
}

/// What the updater writes in every place of its file, against every frame.
#[tokio::test]
async fn no_path_address_or_line_of_a_log_of_the_state_is_in_any_frame() {
    let (mut world, desk, folder) = behind_files().await;
    desk.says(|state| {
        state.offer.as_mut().expect("one").changes =
            vec!["Primeira.".into(), "Segunda.".into(), "Terceira.".into()];
    });
    let idle = written(&desk.state());
    desk.fails(UpdateProblem::CannotBuild);
    let failed = written(&desk.state());
    lay(folder.path(), "state", idle.as_bytes());
    world.start().await;
    let mut web = world.client("web").await;
    let whole = web.update().await.offer.expect("one");
    assert_eq!((whole.changes.len(), whole.more_changes), (3, 0));
    let plants = [
        format!("/home/{SECRET}/foldbots-test"),
        format!("https://{SECRET}.invalid/x"),
        format!("{SECRET}.example-tailnet.ts.net"),
        format!("error: could not compile {SECRET}"),
    ];
    let mut planted = 0;
    for plant in &plants {
        for good in [&idle, &failed] {
            let lines: Vec<&str> = good.lines().skip(1).collect();
            for at in 0..=lines.len() {
                let mut lines: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
                let key = match lines.get(at) {
                    Some(line) => line.split_once('=').expect("a line").0.to_owned(),
                    None => "tomorrow".into(),
                };
                let line = format!("{key}={plant}");
                match lines.get_mut(at) {
                    Some(old) => *old = line,
                    None => lines.push(line),
                }
                let text = format!("format=1\n{}\n", lines.join("\n"));
                lay(folder.path(), "state", text.as_bytes());
                // `Client::next` looks for the word in every frame.
                let update = web.update().await;
                if key.starts_with("change") {
                    let offer = update.offer.expect("one");
                    assert_eq!((offer.changes.len(), offer.more_changes), (2, 1));
                }
                lay(folder.path(), "state", good.as_bytes());
                web.update().await;
                planted += 1;
            }
        }
    }
    println!("{planted} plants in the state");
    assert!(planted > 100, "{planted}");
    // A word that is no word of the contract is not passed on either.
    let word = "phase=verifying\nrun_at=2026-12-28T17:20:04Z";
    let word = idle.replace("phase=idle", word);
    lay(folder.path(), "state", word.as_bytes());
    let update = web.update().await;
    let told = serde_json::to_value(&update.phase).expect("json");
    assert_eq!(told, "unknown");
    assert!(update.run.is_some(), "one more step of an update");
}
