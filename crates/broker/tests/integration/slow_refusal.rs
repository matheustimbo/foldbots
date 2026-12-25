//! A refusal that came after a wait, with the default ordering of a keep-alive shorter than the
//! deadline: on an event stream it is keep-alive comment lines, then the same event as any other
//! refusal; as JSON it is the same bytes.

use crate::support;

use std::time::Duration;

use broker::{Reason, Timing, Verdict};
use serde_json::json;
use support::{BOTH, Client, JSON_ONLY, Lab, strict_policy};

const KEEP_ALIVE: &str = ": keep-alive\n\n";

#[test]
fn a_slow_refusal_is_keep_alives_then_the_same_refusal() {
    support::on_a_paused_clock(a_slow_refusal);
}

async fn a_slow_refusal() {
    for accept in [JSON_ONLY, BOTH] {
        let timing = Timing {
            call_deadline: Duration::from_millis(300),
            keep_alive: Duration::from_millis(20),
            ..broker::Timing::default()
        };
        let mut lab = Lab::with_timing(&strict_policy(1, 2), timing);
        let green = Client {
            accept,
            ..Client::new(&lab.exit_socket("green"))
        };
        let quick = green
            .tool("thread_read", json!({ "threadId": "t-blue" }))
            .await;
        // Held and never released: the read ends at its deadline.
        let _hold = lab.engine.hold_next_fetch();
        let slow = green
            .tool("thread_read", json!({ "threadId": "t-green" }))
            .await;
        let verdicts: Vec<_> = lab.broker.decisions().iter().map(|d| d.verdict).collect();
        assert_eq!(
            verdicts,
            [
                Verdict::Refused(Reason::OutOfScope),
                Verdict::Refused(Reason::Deadline)
            ]
        );
        assert_eq!(quick.allowed(), None);
        assert_eq!(
            (slow.status, &slow.headers),
            (quick.status, &quick.headers),
            "{accept}"
        );
        let comments = slow.body.matches(KEEP_ALIVE).count();
        let rest = slow.body.trim_start_matches(KEEP_ALIVE);
        assert_eq!(rest, quick.body, "{accept}");
        if accept == BOTH {
            assert!(comments > 0, "no keep-alive before a refusal after 300 ms");
            assert!(!quick.body.contains(KEEP_ALIVE), "{:?}", quick.body);
        } else {
            assert_eq!(comments, 0, "keep-alives in a JSON answer");
        }
    }
}
