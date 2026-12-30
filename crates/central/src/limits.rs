//! What one client and one bot may take of the service.

use client_contract::{SERVICE_GIVE_UP_AFTER_MS, SERVICE_PING_AFTER_MS};
use std::time::Duration;

/// Every limit of the service, with the defaults the crate's docs state.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Connections open at once. One more is closed with the reason `tooManyConnections`.
    pub connections: usize,
    /// Connections open at once by one device. One more is closed with the same reason.
    pub connections_per_client: usize,
    /// Connections being closed at once only to say `tooManyConnections`. One more is refused with
    /// an HTTP status, which a browser does not show its page.
    pub refusals: usize,
    /// TCP connections before a seat: those that did not ask yet, those in their upgrade, and those
    /// a file or a refusal is on its way to. For one more, the one that has been there longest is closed.
    pub handshakes: usize,
    /// Of those, the most that are not closed for having been there longest: requests by the outside name that
    /// carry the credential of a device. Whatever this says, one is always left that may be.
    pub handshakes_kept: usize,
    /// Of those, the most for one device: as many files as a browser can ask of the app's page at once. A
    /// cookie in the wrong hands could else take them all, and the owner's other phones would have none.
    pub handshakes_kept_per_device: usize,
    /// Bytes of a request's first line and headers. One with more is refused. At least 8 KiB, which is
    /// the least `hyper` works with.
    pub request_head: usize,
    /// Files the folder of the web app may hold. The service does not start with more.
    pub web_files: usize,
    /// Bytes they may hold together. The service reads all of them when it starts.
    pub web_bytes: usize,
    /// Bytes up to which all of them stay in memory while the service runs. Of a larger build only the page
    /// does.
    pub web_held: usize,
    /// How long a connection may take to be welcomed, counted from its upgrade. How long it may take to
    /// ask for one is bounded apart: [`Timing::asks_within`] and [`Timing::request_within`].
    pub hello_within: Duration,
    /// Frames one connection may send at once, and then per second. The service reads a faster
    /// client no faster than this; a frame costs one more for each 64 KiB it holds.
    pub frames_per_second: u32,
    /// Commands of one connection not answered yet. One more is answered `busy`.
    pub commands_in_flight: usize,
    /// Bytes waiting for a connection past which its commands are answered `busy`.
    pub busy_past_bytes: usize,
    /// Bytes waiting for a connection past which it is closed, with the reason `slowReader`.
    pub bytes_per_connection: usize,
    /// Bytes waiting for all connections. Past it, those that hold much and have waited long are
    /// closed. The crate's docs say which goes first.
    pub bytes_in_total: usize,
    /// The send buffer the service asks of the kernel for each connection. Linux grants twice that,
    /// for its own bookkeeping, and by default allows any process a little more than this.
    pub kernel_bytes: u32,
    /// How much of it may wait to be sent before the kernel takes more, on Linux. What is on its way
    /// to the client counts in the buffer alone.
    pub unsent_bytes: u32,
    /// Bytes the service reads and drops from a client whose connection it closed, before it resets
    /// it. One in the middle of a frame past the bound has the rest of that frame on the way.
    pub read_after_close: usize,
    /// Commands remembered for one client. Past it, a new one that could take effect twice is
    /// answered `busy`. A read is not remembered.
    pub commands_remembered: usize,
    /// Messages in one page of history, at most the contract's `PAGE_MAX`.
    pub page_messages: usize,
    /// Requests in one page of those that ended, at most the contract's `ENDED_REQUESTS_MAX`.
    pub page_ended_requests: usize,
    /// The owner's messages and answers waiting for one bot's engine. A message past it is
    /// answered `busy`.
    pub deliveries_waiting: usize,
    /// Reads of folders the computer was asked and did not answer, of all clients, those that left
    /// included. One more is answered `busy`.
    pub folder_reads: usize,
    /// Of those, the most for one device. Fewer than its `commands_in_flight`, so that a connection which
    /// asks for many is still served otherwise.
    pub folder_reads_per_device: usize,
    /// Reports of one bot queued and not taken yet. The next one waits.
    pub reports_in_flight: usize,
    /// Reports one bot may make at once, and then per second. The next one waits.
    pub reports_per_second: u32,
    /// Bytes in one piece of a message. A larger one fails the message.
    pub piece_bytes: usize,
    /// Messages one bot may be writing at once.
    pub messages_writing: usize,
    /// Messages the service splits one text of a bot into. A longer text fails.
    pub message_parts: usize,
    /// Requests one bot may have open.
    pub requests_open: usize,
    /// Bytes the store may hold. At it, no more text of a bot, no new request and no message of the
    /// owner's is taken, until 1/64 of it is free again.
    pub stored_bytes: u64,
    /// Of those, the most that the bytes of files may take. One more file is not kept, and its message says so.
    pub files_bytes: u64,
    /// Files the engine is asked for at once.
    pub files_at_once: usize,
    /// Files on their way to devices at once. One more is refused with 503, and its device asks again.
    pub downloads: usize,
    /// Pictures on their way from devices at once. One more is refused with 503, and its device sends it again.
    pub uploads: usize,
    /// Pictures the service keeps that no message has yet, of all devices. One more takes the place of the oldest,
    /// if that one waited for `upload_kept`, and else is refused with 507.
    pub uploads_waiting: usize,
    /// How long such a picture waits for its message, counted while the service runs. Then it is deleted.
    pub upload_life: Duration,
    /// How long no other takes its place. The app sends it again when it waited half as long.
    pub upload_kept: Duration,
    /// Messages of the owner's whose pictures the engine holds at once. One more waits.
    pub pictures: usize,
    /// How long a link that authorises a device is good, by the steady clock or the wall clock, whichever
    /// says so first.
    pub link_life: Duration,
    /// Links that ended which the service remembers, to tell a device why its code fails.
    pub links_remembered: usize,
    /// How long it remembers them.
    pub links_remembered_for: Duration,
    /// Links one device may make in a minute, or the computer's own command. One more is `busy`.
    pub links_per_minute: usize,
    /// Wrong codes in a minute, of all callers together, past which the next one hears
    /// `tooManyAttempts`. A right code never does.
    pub wrong_codes_per_minute: usize,
    /// Devices the owner may have authorised, at most the contract's `DEVICES_MAX`.
    pub devices: usize,
    /// A device not used for this long is forgotten, counted while the service runs.
    pub device_unused: Duration,
    /// How often the service writes down at most when it last heard from a device.
    pub device_seen_every: Duration,
    /// Devices that left which the service remembers, to tell each that it did.
    pub gone_remembered: usize,
    /// How long it remembers them, counted while the service runs.
    pub remember_gone: Duration,
    /// How long the door remembers a credential that was just replaced, to tell its device to ask again. A page
    /// waits 15 seconds for an answer, so what it asks after that brings the new one.
    pub replaced_for: Duration,
    /// How long a browser keeps the cookie, from when it was last set.
    pub cookie_life: Duration,
    /// Bytes in the body of `POST /pair` and of `POST /session`.
    pub entry_body: usize,
    /// Such requests that wait for the store at once: those with a right code or a credential. One more is
    /// refused with an HTTP status that says nothing of the device. While its body arrives, a request is
    /// one of the `handshakes`.
    pub entries: usize,
    /// Updates one device may begin within [`update_starts_within`](Self::update_starts_within). One more is
    /// `busy`. To leave one needs no bound of its own, because each is left once.
    pub update_starts_per_device: usize,
    /// Updates that all devices together may begin in that time.
    pub update_starts: usize,
    /// Counted while the service runs, across the change of version too.
    pub update_starts_within: Duration,
    /// How long the notice that a device began an update waits for somebody to dismiss it, counted while the
    /// service runs.
    pub update_notice_life: Duration,
    /// Callers of the control socket at once. One more is closed.
    pub control_callers: usize,
    /// Bytes in the line such a caller sends.
    pub control_line: usize,
    /// How long that line may take, and how long the caller may take over an answer.
    pub control_within: Duration,
}

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 64,
            connections_per_client: 8,
            refusals: 16,
            handshakes: 256,
            handshakes_kept: 128,
            handshakes_kept_per_device: 16,
            request_head: 16 << 10,
            web_files: 2_048,
            web_bytes: 128 << 20,
            web_held: 16 << 20,
            hello_within: Duration::from_secs(10),
            frames_per_second: 50,
            commands_in_flight: 16,
            busy_past_bytes: 4 << 20,
            bytes_per_connection: 8 << 20,
            bytes_in_total: 64 << 20,
            kernel_bytes: 128 << 10,
            unsent_bytes: 16 << 10,
            read_after_close: 2 * client_contract::bounds::FRAME_BYTES_MAX,
            commands_remembered: 100_000,
            page_messages: client_contract::bounds::PAGE_MAX,
            page_ended_requests: client_contract::bounds::ENDED_REQUESTS_MAX,
            deliveries_waiting: 256,
            folder_reads: 32,
            folder_reads_per_device: 8,
            reports_in_flight: 16,
            reports_per_second: 200,
            piece_bytes: 256 << 10,
            messages_writing: 4,
            message_parts: 64,
            requests_open: 8,
            stored_bytes: 4 << 30,
            files_bytes: 1 << 30,
            files_at_once: 2,
            downloads: 4,
            uploads: 2,
            uploads_waiting: 32,
            upload_life: DAY,
            upload_kept: HOUR,
            pictures: 2,
            link_life: Duration::from_secs(5 * 60),
            links_remembered: 8,
            links_remembered_for: HOUR,
            links_per_minute: 10,
            wrong_codes_per_minute: 10,
            devices: client_contract::bounds::DEVICES_MAX,
            device_unused: 90 * DAY,
            device_seen_every: HOUR,
            gone_remembered: 32,
            remember_gone: 30 * DAY,
            replaced_for: Duration::from_secs(20),
            cookie_life: 400 * DAY,
            entry_body: 1 << 10,
            entries: 16,
            update_starts_per_device: 5,
            update_starts: 20,
            update_starts_within: HOUR,
            update_notice_life: 30 * DAY,
            control_callers: 4,
            control_line: 4 << 10,
            control_within: Duration::from_secs(5),
        }
    }
}

/// How long the service waits, and how long it remembers.
#[derive(Clone, Debug)]
pub struct Timing {
    /// How long a command id is remembered, counted while the service runs. The contract asks for
    /// at least 24 hours.
    pub remember_commands: Duration,
    /// A message being written fails when no piece of it arrives for this long, counted while the
    /// service runs.
    pub silence: Duration,
    /// The owner was away when no client was connected for at least this long.
    pub away: Duration,
    /// How often the service looks for silent messages and commands to forget.
    pub tick: Duration,
    /// How long a connection may be open and ask for nothing.
    pub asks_within: Duration,
    /// How long a request may take to arrive, from its first byte on.
    pub request_within: Duration,
    /// How long one that came whole may wait for its answer, when the service has much to do.
    pub answered_within: Duration,
    /// How long no byte moves to or from a client before the service sends a WebSocket ping.
    pub ping_after: Duration,
    /// How long it then waits for a byte to move before it closes the connection as `silent`.
    pub give_up_after: Duration,
    /// How long a client may take no byte of what waits for it and still count as one that reads.
    /// One that is told why its connection ends has this long too, and so has one that takes a file.
    /// It is then reset.
    pub takes_within: Duration,
    /// How long it may take over all of that, while it goes on taking bytes.
    pub close_within: Duration,
    /// How long the service takes over closing a connection whose client has nothing due: it left,
    /// or is not there, or does not read, or has no place. Also how long a stop gives every client.
    pub close_hurried: Duration,
    /// How long an engine may take over one delivery before the service tries again.
    pub delivery: Duration,
    /// How long an engine may take over one file before the service tries again.
    pub file: Duration,
    /// How long the service goes on with that, counted while it runs. The file is then `unavailable` for good.
    pub file_comes_within: Duration,
    /// How long the computer may take over what a client waits for. It is then unreachable.
    pub computer: Duration,
    /// How long the service waits after an engine or the computer failed, twice as long each time, up to 64
    /// times this.
    pub retry: Duration,
    /// How often the service hears its updater while something is under way there.
    pub updater_heard: Duration,
    /// How long the updater may say what cannot be read before it is taken to be gone, and how long an order to
    /// look may have no answer.
    pub updater_silent: Duration,
    /// How long a client that asked to leave an update waits for the updater to say whether it can. The order
    /// holds after that too, and nobody takes the updater to be gone for it.
    pub updater_answers: Duration,
    /// A look that ended less than this ago stands for the next one.
    pub look_every: Duration,
    /// How long the updater may look before the look counts as one that got no answer. It asks a remote place, so
    /// it takes its time over a bad network, and whoever asked is still there to read this.
    pub look_ends_within: Duration,
    /// How long the service waits before it gives an order again that the updater was too busy for.
    pub update_again: Duration,
    /// How long it goes on with that before the update counts as failed.
    pub update_begins_within: Duration,
    /// How long the updater has to take the order to begin an update. Then the update counts as failed, and
    /// another order takes the place of that one. The updater needs seconds, and minutes when the update before
    /// was killed. Whoever said yes is no longer there to see everything stop hours later.
    pub update_taken_within: Duration,
    /// How long a task waits for its next try after one that failed or was cut: before the second try, before the
    /// third, and so on, counted while the service runs. A task has one try more than there are waits here.
    pub task_tries: Vec<Duration>,
    /// How long it waits after the usage limit, counted while the service runs. That is no try.
    pub task_limit: Duration,
    /// How long an engine has after a start of the service to say what became of the turns meanwhile, before a task
    /// that waited for the usage limit gets a new try: it may have gone on by itself.
    pub task_heard: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            remember_commands: Duration::from_secs(48 * 3600),
            silence: Duration::from_secs(600),
            away: Duration::from_secs(1800),
            tick: Duration::from_secs(10),
            asks_within: Duration::from_secs(15),
            request_within: Duration::from_secs(5),
            answered_within: Duration::from_secs(60),
            ping_after: Duration::from_millis(SERVICE_PING_AFTER_MS.into()),
            give_up_after: Duration::from_millis(SERVICE_GIVE_UP_AFTER_MS.into()),
            takes_within: Duration::from_secs(30),
            close_within: Duration::from_secs(60),
            close_hurried: Duration::from_secs(2),
            delivery: Duration::from_secs(30),
            file: Duration::from_secs(30),
            file_comes_within: Duration::from_secs(600),
            computer: Duration::from_secs(20),
            retry: Duration::from_millis(500),
            updater_heard: Duration::from_secs(1),
            updater_silent: Duration::from_secs(60),
            updater_answers: Duration::from_secs(60),
            look_every: Duration::from_secs(60),
            look_ends_within: Duration::from_secs(300),
            update_again: Duration::from_secs(5),
            update_begins_within: Duration::from_secs(120),
            update_taken_within: Duration::from_secs(600),
            task_tries: vec![Duration::from_secs(60), Duration::from_secs(300)],
            task_limit: HOUR,
            task_heard: Duration::from_secs(60),
        }
    }
}

/// A token bucket: holds up to one second's worth, and refills at the same rate.
pub(crate) struct Bucket {
    rate: f64,
    left: f64,
    at: tokio::time::Instant,
}

impl Bucket {
    pub fn new(per_second: u32) -> Self {
        let rate = f64::from(per_second.max(1));
        Self {
            rate,
            left: rate,
            at: tokio::time::Instant::now(),
        }
    }

    /// Takes `cost`, and says how long to wait for it first. The bucket goes into debt, so the
    /// one that waits need not ask again.
    pub fn take(&mut self, cost: f64) -> Duration {
        let now = tokio::time::Instant::now();
        let gained = (now - self.at).as_secs_f64() * self.rate;
        self.at = now;
        self.left = (self.left + gained).min(self.rate) - cost;
        Duration::from_secs_f64((-self.left / self.rate).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_bucket_lets_a_burst_through_and_then_its_rate() {
        let mut bucket = Bucket::new(10);
        for _ in 0..10 {
            assert_eq!(bucket.take(1.0), Duration::ZERO);
        }
        assert_eq!(bucket.take(1.0), Duration::from_millis(100));
        assert_eq!(bucket.take(1.0), Duration::from_millis(200));
        tokio::time::advance(Duration::from_secs(60)).await;
        // A long rest saves up one second's worth, no more.
        assert_eq!(bucket.take(10.0), Duration::ZERO);
        assert_eq!(bucket.take(5.0), Duration::from_millis(500));
    }
}
