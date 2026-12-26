//! A free import's bytes are charged when its pack moves into the owner's store, whether or not
//! the call that asked still waits and whatever the ref update then does.

use crate::support;

use std::time::Duration;

use broker::{Reason, Timing, Verdict};
use support::Lab;
use support::wired::{import, until};

/// A free import's budget of one byte: any pack spends it.
const ONE_BYTE: &str = r#"{"mode":"approve_push","free_import_bytes_per_day":1}"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_pack_that_landed_before_its_ref_lost_a_race_is_charged() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    // The bot's other import of the same branch wins after this one's pack is in, at the update
    // itself: the ref then holds neither value, and what this update did is unknown.
    lab.wrap_git(&format!(
        "case \" $* \" in *\" update-ref \"*) '{}' update-ref refs/foldbots/green/work {main} ;; esac",
        lab.git.display()
    ));
    let broker = lab.wired(ONE_BYTE, lab.settings(), Timing::default());
    let store = lab.owner_store_files();
    let first = import(&broker, "work").await;
    assert!(
        matches!(
            first.verdict,
            Verdict::Unknown(Reason::Git(broker::GitError::Failed))
        ),
        "{first:?}"
    );
    assert_ne!(lab.owner_store_files(), store, "the pack landed");
    lab.bot_commit("other", &[("b", b"b\n")]);
    let second = import(&broker, "other").await;
    assert_eq!(
        second.verdict,
        Verdict::Pending,
        "the first pack's bytes were charged"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pack_that_landed_after_the_call_was_dropped_is_charged() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let mark = lab.root.join("receiving");
    lab.wrap_git(&format!(
        "case \" $* \" in *\" index-pack \"*) touch '{}'; sleep 2 ;; esac",
        mark.display()
    ));
    let broker = lab.wired(ONE_BYTE, lab.settings(), Timing::default());
    let call = tokio::spawn({
        let broker = broker.clone();
        async move { import(&broker, "work").await }
    });
    until(Duration::from_secs(30), || mark.exists()).await;
    // The bot hangs up while the owner's store receives the pack.
    call.abort();
    until(Duration::from_secs(30), || lab.imported("work").is_some()).await;
    lab.bot_commit("other", &[("b", b"b\n")]);
    let second = import(&broker, "other").await;
    assert_eq!(
        second.verdict,
        Verdict::Pending,
        "the dropped call's bytes were charged"
    );
}
