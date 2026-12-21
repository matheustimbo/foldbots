//! The descriptor room, measured in a process of its own: no other test opens or closes
//! descriptors while it counts.

#![allow(clippy::unwrap_used)]

/// Descriptors open already are not room for bots: with 256 more open, the room is at least
/// that much smaller.
#[test]
fn room_leaves_out_the_descriptors_open_now() {
    let before = service::fds::room().left;
    let held: Vec<std::fs::File> = (0..256)
        .map(|_| std::fs::File::open("/dev/null").unwrap())
        .collect();
    let after = service::fds::room().left;
    assert!(
        before.saturating_sub(after) >= held.len(),
        "{before} before, {after} with {} more open",
        held.len()
    );
    drop(held);
    assert_eq!(service::fds::room().left, before);
}
