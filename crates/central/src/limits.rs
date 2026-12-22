//! What one client and one bot may take of the service.

use client_contract::{SERVICE_GIVE_UP_AFTER_MS, SERVICE_PING_AFTER_MS};
use std::time::Duration;

/// Every limit of the service, with the defaults the crate's docs state.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Connections open at once. One more is closed with the reason `tooManyConnections`.
    pub connections: usize,
    /// Connections open at once by one client. One more is closed with the same reason.
    pub connections_per_client: usize,
    /// Connections being closed at once only to say `tooManyConnections`. One more is refused with
    /// an HTTP status, which a browser does not show its page.
    pub refusals: usize,
    /// TCP connections that have not finished their upgrade. One more is closed at once.
    pub handshakes: usize,
    /// How long a connection may take to upgrade, and then to be welcomed.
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
    /// Bytes waiting for all connections. Past it, those whose bytes waited the most are closed.
    pub bytes_in_total: usize,
    /// The send buffer the service asks of the kernel for each connection. Linux grants twice that,
    /// for its own bookkeeping, and by default allows any process a little more than this.
    pub kernel_bytes: u32,
    /// How much of it may wait to be sent before the kernel takes more, on Linux. What is on its way
    /// to the client counts in the buffer alone.
    pub unsent_bytes: u32,
    /// Commands remembered for one client. Past it, a new one that could take effect twice is
    /// answered `busy`. A read is not remembered.
    pub commands_remembered: usize,
    /// Clients known. Past it, the service forgets one not seen for as long as it remembers a
    /// command.
    pub clients_known: usize,
    /// Messages in one page of history, at most the contract's `PAGE_MAX`.
    pub page_messages: usize,
    /// Requests in one page of those that ended, at most the contract's `ENDED_REQUESTS_MAX`.
    pub page_ended_requests: usize,
    /// The owner's messages and answers waiting for one bot's engine. A message past it is
    /// answered `busy`.
    pub deliveries_waiting: usize,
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
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections: 64,
            connections_per_client: 8,
            refusals: 16,
            handshakes: 64,
            hello_within: Duration::from_secs(10),
            frames_per_second: 50,
            commands_in_flight: 16,
            busy_past_bytes: 4 << 20,
            bytes_per_connection: 8 << 20,
            bytes_in_total: 64 << 20,
            kernel_bytes: 128 << 10,
            unsent_bytes: 16 << 10,
            commands_remembered: 100_000,
            clients_known: 1_000,
            page_messages: client_contract::bounds::PAGE_MAX,
            page_ended_requests: client_contract::bounds::ENDED_REQUESTS_MAX,
            deliveries_waiting: 256,
            reports_in_flight: 16,
            reports_per_second: 200,
            piece_bytes: 256 << 10,
            messages_writing: 4,
            message_parts: 64,
            requests_open: 8,
            stored_bytes: 4 << 30,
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
    /// How long no byte moves to or from a client before the service sends a WebSocket ping.
    pub ping_after: Duration,
    /// How long it then waits for a byte to move before it closes the connection as `silent`.
    pub give_up_after: Duration,
    /// How long a client that took some of what waits for it may take over the next bytes. When too
    /// much waits for all connections, the one that is the furthest past its time goes first.
    pub takes_within: Duration,
    /// How long one that took none of it yet has to begin.
    pub starts_within: Duration,
    /// How long a client that is told why its connection ends may take no byte of what is due to it,
    /// before the service resets the connection.
    pub close_stall: Duration,
    /// How long it may take over all of that, while it goes on taking bytes.
    pub close_within: Duration,
    /// How long the service takes over closing a connection whose client has nothing due: it left,
    /// or is not there, or does not read, or has no place. Also how long a stop gives every client.
    pub close_hurried: Duration,
    /// How long an engine may take over one delivery before the service tries again.
    pub delivery: Duration,
    /// How long the service waits after an engine failed, twice as long each time, up to 64
    /// times this.
    pub retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            remember_commands: Duration::from_secs(48 * 3600),
            silence: Duration::from_secs(600),
            away: Duration::from_secs(1800),
            tick: Duration::from_secs(10),
            ping_after: Duration::from_millis(SERVICE_PING_AFTER_MS.into()),
            give_up_after: Duration::from_millis(SERVICE_GIVE_UP_AFTER_MS.into()),
            takes_within: Duration::from_secs(10),
            starts_within: Duration::from_millis(500),
            close_stall: Duration::from_secs(10),
            close_within: Duration::from_secs(60),
            close_hurried: Duration::from_secs(2),
            delivery: Duration::from_secs(30),
            retry: Duration::from_millis(500),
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
