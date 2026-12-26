//! What an exit does with the place its socket goes.

use crate::support;

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};

use node::{Exit, ExitError, SOCKET_NAME, UpstreamAuth};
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
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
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
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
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
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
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
        let config = lab.config(
            &format!("bot-{i}"),
            "http://127.0.0.1:9",
            UpstreamAuth::BotSupplied,
        );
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

    let config = lab.config("bot-link", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    symlink(&elsewhere, &config.dir).expect("symlink");
    assert!(matches!(
        Exit::open(config, Tools::default()),
        Err(ExitError::InvalidSocketDir { .. })
    ));
    assert!(fs::read_dir(&elsewhere).expect("read").next().is_none());

    let config = lab.config("bot-file", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    fs::write(&config.dir, "").expect("write");
    assert!(matches!(
        Exit::open(config, Tools::default()),
        Err(ExitError::InvalidSocketDir { .. })
    ));
}

fn is_socket(path: &std::path::Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_socket())
}

#[tokio::test]
async fn a_live_socket_is_not_taken_over() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    let dir = config.dir.clone();
    let first = Exit::open(config, Tools::default()).expect("first exit");

    let mut second = lab.config("bot-b", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    second.dir = dir.clone();
    match Exit::open(second, Tools::default()) {
        Err(ExitError::SocketInUse { path }) => assert_eq!(path, first.socket()),
        other => panic!("{other:?}"),
    }
    // The first exit still owns its socket and serves on it.
    serves(&first).await;
    assert_eq!(
        first.decisions().len(),
        1,
        "the second exit must not have served"
    );
}

#[tokio::test]
async fn a_parent_others_can_write_is_refused_before_anything_changes() {
    let lab = Lab::new();
    for mode in [0o777, 0o770, 0o722] {
        let parent = lab.path(&format!("shared-{mode:o}"));
        fs::create_dir(&parent).expect("mkdir");
        fs::set_permissions(&parent, fs::Permissions::from_mode(mode)).expect("chmod");
        let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
        config.dir = parent.join("bot-a-egress");
        match Exit::open(config, Tools::default()) {
            Err(ExitError::UnsafeSocketDir { path, .. }) => assert_eq!(path, parent),
            other => panic!("parent mode {mode:o}: {other:?}"),
        }
        assert!(
            fs::read_dir(&parent).expect("read").next().is_none(),
            "mode {mode:o}"
        );
    }
}

#[tokio::test]
async fn a_directory_owned_by_another_user_is_refused_before_anything_changes() {
    assert_ne!(
        rustix::process::geteuid().as_raw(),
        0,
        "this test needs a user other than root: root owns /usr, so the exit would make it private"
    );
    let lab = Lab::new();
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = "/usr".into();
    let before = mode(std::path::Path::new("/usr"));
    match Exit::open(config, Tools::default()) {
        Err(ExitError::UnsafeSocketDir { path, .. }) => {
            assert_eq!(path, std::path::Path::new("/usr"))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(mode(std::path::Path::new("/usr")), before);
}

#[tokio::test]
async fn a_socket_path_too_long_for_an_address_is_refused_before_anything_changes() {
    let lab = Lab::new();
    let base = lab.root.as_os_str().len();
    // One byte more than an address can hold once the separator and the socket's name are added.
    let limit = node::MAX_SOCKET_PATH;
    let name_len = (limit + 1)
        .checked_sub(base + 1 + 1 + SOCKET_NAME.len())
        .filter(|len| *len >= 2)
        .unwrap_or_else(|| {
            panic!(
                "the temporary directory {} is {base} bytes long, too long to build a socket \
                 path of {limit} bytes under it; set TMPDIR to a shorter directory, such as /tmp",
                lab.root.display()
            )
        });
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = lab.path(&"d".repeat(name_len));
    let dir = config.dir.clone();
    assert_eq!(dir.join(SOCKET_NAME).as_os_str().len(), limit + 1);
    match Exit::open(config, Tools::default()) {
        Err(error @ ExitError::SocketPathTooLong { .. }) => {
            let shown = error.to_string();
            assert!(shown.contains(&limit.to_string()), "{shown}");
            assert!(shown.contains(&*dir.to_string_lossy()), "{shown}");
        }
        other => panic!("{other:?}"),
    }
    assert!(!dir.exists());

    // At the limit it opens.
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = lab.path(&"d".repeat(name_len - 1));
    let exit = Exit::open(config, Tools::default()).expect("at the limit");
    serves(&exit).await;
}

#[tokio::test]
async fn dropping_an_exit_removes_its_socket() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    let dir = config.dir.clone();
    let exit = Exit::open(config, Tools::default()).expect("open");
    let socket = exit.socket().to_owned();
    assert!(is_socket(&socket));
    drop(exit);
    assert!(!socket.exists(), "the socket is still there");
    assert!(dir.is_dir());

    // The directory takes a new exit at once.
    let mut config = lab.config("bot-b", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = dir;
    let exit = Exit::open(config, Tools::default()).expect("reopen");
    serves(&exit).await;
}

#[test]
fn opening_outside_a_runtime_is_an_error() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    let dir = config.dir.clone();
    match Exit::open(config, Tools::default()) {
        Err(ExitError::NoRuntime) => {}
        other => panic!("{other:?}"),
    }
    assert!(!dir.exists());
}

/// Makes `path` a directory with `mode`.
fn dir_with_mode(path: &std::path::Path, mode: u32) {
    fs::create_dir(path).expect("mkdir");
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

#[tokio::test]
async fn an_ancestor_others_can_write_without_the_sticky_bit_is_refused_before_anything_changes() {
    let lab = Lab::new();
    for mode in [0o777, 0o770, 0o722, 0o757] {
        let grandparent = lab.path(&format!("shared-{mode:o}"));
        dir_with_mode(&grandparent, mode);
        let parent = grandparent.join("mine");
        dir_with_mode(&parent, 0o700);
        let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
        config.dir = parent.join("bot-a-egress");
        match Exit::open(config, Tools::default()) {
            Err(ExitError::UnsafeSocketDir { path, .. }) => assert_eq!(path, grandparent),
            other => panic!("grandparent mode {mode:o}: {other:?}"),
        }
        assert!(
            fs::read_dir(&parent).expect("read").next().is_none(),
            "mode {mode:o}"
        );
    }
}

#[tokio::test]
async fn a_sticky_ancestor_others_can_write_is_accepted() {
    // The shape of a temporary root such as /tmp: anyone may add entries, but only an entry's
    // owner may rename or remove it.
    let lab = Lab::new();
    let shared = lab.path("shared");
    dir_with_mode(&shared, 0o1777);
    let parent = shared.join("mine");
    dir_with_mode(&parent, 0o700);
    for (bot, dir) in [
        ("bot-a", parent.join("bot-a-egress")),
        ("bot-b", shared.join("bot-b-egress")),
    ] {
        let mut config = lab.config(bot, "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
        config.dir = dir.clone();
        let exit = Exit::open(config, Tools::default()).expect(bot);
        assert_eq!(exit.socket(), dir.join(SOCKET_NAME));
        serves(&exit).await;
    }
}

#[tokio::test]
async fn a_symlinked_parent_resolves_and_the_socket_path_is_canonical() {
    let lab = Lab::new();
    let real = lab.path("real");
    dir_with_mode(&real, 0o700);
    let link = lab.path("link");
    symlink(&real, &link).expect("symlink");
    let mut config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = link.join("bot-a-egress");
    let exit = Exit::open(config, Tools::default()).expect("open");
    assert_eq!(exit.socket(), real.join("bot-a-egress").join(SOCKET_NAME));
    assert!(is_socket(&real.join("bot-a-egress").join(SOCKET_NAME)));
    serves(&exit).await;
}

#[tokio::test]
async fn dropping_an_old_exit_leaves_a_newer_socket_in_its_place_alone() {
    let lab = Lab::new();
    let config = lab.config("bot-a", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    let dir = config.dir.clone();
    let old = Exit::open(config, Tools::default()).expect("old exit");
    let socket = old.socket().to_owned();
    // The old exit's entry goes, and a newer exit binds in its place.
    fs::remove_file(&socket).expect("remove the old socket");
    let mut config = lab.config("bot-b", "http://127.0.0.1:9", UpstreamAuth::BotSupplied);
    config.dir = dir;
    let new = Exit::open(config, Tools::default()).expect("newer exit");

    drop(old);
    assert!(is_socket(&socket), "the old exit removed the newer socket");
    serves(&new).await;
}
