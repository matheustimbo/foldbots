//! An exit opened on a relative directory keeps working after the process changes its working
//! directory. Its own test binary, because the working directory belongs to the whole process.

mod support;

use std::path::Path;

use node::{Exit, SOCKET_NAME, UpstreamAuth};
use support::*;

/// Puts the working directory back when the test ends, even when it panics.
struct Cwd(std::path::PathBuf);

impl Drop for Cwd {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[tokio::test]
async fn a_relative_directory_keeps_working_after_the_working_directory_changes() {
    let lab = Lab::new();
    let elsewhere = lab.path("elsewhere");
    std::fs::create_dir(&elsewhere).expect("mkdir");
    let _restore = Cwd(std::env::current_dir().expect("working directory"));
    std::env::set_current_dir(&lab.root).expect("cd into the lab");

    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = Path::new("bot-a-egress").to_owned();
    let exit = Exit::open(config, Tools::default()).expect("open");
    let socket = lab.path("bot-a-egress").join(SOCKET_NAME);
    assert_eq!(exit.socket(), socket);

    std::env::set_current_dir(&elsewhere).expect("cd elsewhere");
    let (status, _) = text(send(exit.socket(), post("/nowhere", "")).await).await;
    assert_eq!(status, 403);
    drop(exit);
    assert!(!socket.exists(), "the socket is still there");
}
