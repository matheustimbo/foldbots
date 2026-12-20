//! What an exit does with the place its socket goes.

mod support;

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};

use node::{Exit, ExitError, SOCKET_NAME};
use support::*;

fn mode(path: &std::path::Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("stat")
        .permissions()
        .mode()
        & 0o7777
}

async fn serves(exit: &Exit) {
    let (status, _) = text(send(exit.socket(), post("/nowhere", "")).await).await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn the_directory_is_private_and_the_socket_is_owner_only() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", None);
    let dir = config.dir.clone();
    let exit = Exit::open(config, Tools::default()).expect("open");
    assert_eq!(exit.socket(), dir.join(SOCKET_NAME));
    assert_eq!(mode(&dir), 0o700);
    assert!(
        fs::symlink_metadata(exit.socket())
            .expect("stat")
            .file_type()
            .is_socket()
    );
    assert_eq!(mode(exit.socket()), 0o600);
    serves(&exit).await;
}

#[tokio::test]
async fn an_existing_directory_is_made_private() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", None);
    fs::create_dir(&config.dir).expect("mkdir");
    fs::set_permissions(&config.dir, fs::Permissions::from_mode(0o755)).expect("chmod");
    let dir = config.dir.clone();
    let exit = Exit::open(config, Tools::default()).expect("open");
    assert_eq!(mode(&dir), 0o700);
    serves(&exit).await;
}

#[tokio::test]
async fn a_leftover_socket_is_replaced() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", None);
    fs::create_dir(&config.dir).expect("mkdir");
    let leftover = config.dir.join(SOCKET_NAME);
    drop(std::os::unix::net::UnixListener::bind(&leftover).expect("leftover"));
    assert!(
        fs::symlink_metadata(&leftover)
            .expect("stat")
            .file_type()
            .is_socket()
    );

    let exit = Exit::open(config, Tools::default()).expect("open over a leftover socket");
    serves(&exit).await;
}

#[tokio::test]
async fn anything_else_in_the_socket_place_is_left_alone() {
    let lab = Lab::new();
    let target = lab.path("precious");
    fs::write(&target, "keep me").expect("write");

    type Plant = fn(&std::path::Path, &std::path::Path);
    let plants: [(&str, Plant); 4] = [
        ("symlink", |at, target| {
            symlink(target, at).expect("symlink")
        }),
        ("dangling symlink", |at, _| {
            symlink("/nonexistent/egress", at).expect("symlink")
        }),
        ("regular file", |at, _| {
            fs::write(at, "keep me").expect("write")
        }),
        ("directory", |at, _| fs::create_dir(at).expect("mkdir")),
    ];
    for (i, (what, plant)) in plants.into_iter().enumerate() {
        let config = lab.config(&format!("bot-{i}"), "http://127.0.0.1:9", None);
        fs::create_dir(&config.dir).expect("mkdir");
        let at = config.dir.join(SOCKET_NAME);
        plant(&at, &target);
        let before = fs::symlink_metadata(&at).expect("stat").file_type();

        match Exit::open(config, Tools::default()) {
            Err(ExitError::SocketPathTaken { .. }) => {}
            other => panic!("{what}: {other:?}"),
        }
        assert_eq!(
            fs::symlink_metadata(&at).expect("still there").file_type(),
            before,
            "{what}"
        );
    }
    assert_eq!(fs::read_to_string(&target).expect("target"), "keep me");
}

#[tokio::test]
async fn a_socket_directory_that_is_not_a_directory_is_refused() {
    let lab = Lab::new();
    let elsewhere = lab.path("elsewhere");
    fs::create_dir(&elsewhere).expect("mkdir");

    let config = lab.config("bot-link", "http://127.0.0.1:9", None);
    symlink(&elsewhere, &config.dir).expect("symlink");
    assert!(matches!(
        Exit::open(config, Tools::default()),
        Err(ExitError::InvalidSocketDir { .. })
    ));
    assert!(fs::read_dir(&elsewhere).expect("read").next().is_none());

    let config = lab.config("bot-file", "http://127.0.0.1:9", None);
    fs::write(&config.dir, "").expect("write");
    assert!(matches!(
        Exit::open(config, Tools::default()),
        Err(ExitError::InvalidSocketDir { .. })
    ));
}
