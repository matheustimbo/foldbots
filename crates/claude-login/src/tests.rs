use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

/// Made up. Failure messages never show them.
const ACCESS: &str = "sk-ant-oat01-MADE-UP-ACCESS";
const REFRESH: &str = "sk-ant-ort01-MADE-UP-REFRESH";

fn file(dir: &Path, text: &str, mode: u32) -> PathBuf {
    let path = dir.join(FILE);
    fs::write(&path, text).expect("write");
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("chmod");
    path
}

fn login(expires: u64) -> String {
    format!(
        r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS}","refreshToken":"{REFRESH}",
            "expiresAt":{expires},"scopes":["user:inference"],"subscriptionType":"max"}},
            "organizationUuid":"x"}}"#
    )
}

/// Why the file at `path` is refused, after checking that the sentence quotes nothing of it.
fn refused(path: &Path) -> Why {
    let error = read(path).expect_err("refused");
    let said = format!("{error} {error:?}");
    for held in [ACCESS, REFRESH, "MADE-UP", "accessToken"] {
        assert!(!said.contains(held), "the error quotes the file");
    }
    assert!(said.contains(&path.display().to_string()), "{said}");
    error.why()
}

#[test]
fn a_private_login_gives_its_access_token_and_shows_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let read = read(&file(dir.path(), &login(1_000), 0o600)).expect("a login");
    assert!(read.token.expose() == ACCESS, "not the access token");
    let shown = format!("{read:?}");
    assert!(!shown.contains("MADE-UP"), "Debug shows a token");
    assert!(shown.contains("redacted"), "{shown}");
}

#[test]
fn a_login_expires_when_its_file_says() {
    let dir = tempfile::tempdir().expect("tempdir");
    let read = read(&file(dir.path(), &login(1_000), 0o600)).expect("a login");
    assert!(!read.expired(UNIX_EPOCH + Duration::from_millis(999)));
    assert!(read.expired(UNIX_EPOCH + Duration::from_millis(1_000)));
    let silent = format!(r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS}"}}}}"#);
    let read = super::read(&file(dir.path(), &silent, 0o600)).expect("a login");
    assert!(!read.expired(SystemTime::now()), "no time is no expiry");
}

#[test]
fn a_link_an_open_mode_and_a_missing_file_are_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = file(dir.path(), &login(1), 0o600);
    let link = dir.path().join("link");
    symlink(&path, &link).expect("symlink");
    assert_eq!(refused(&link), Why::Link);
    assert_eq!(refused(&dir.path().join("none")), Why::Missing);
    assert_eq!(refused(dir.path()), Why::NotAFile);
    for mode in [0o640, 0o604, 0o620, 0o644, 0o666] {
        assert_eq!(
            refused(&file(dir.path(), &login(1), mode)),
            Why::Open(mode),
            "{mode:o}"
        );
    }
    assert!(read(&file(dir.path(), &login(1), 0o400)).is_ok());
}

/// A file of another user's cannot be made without root, so the rule is judged by its values.
#[test]
fn another_users_file_is_refused() {
    assert_eq!(judge(true, 1001, 0o600, 1000), Err(Why::Owner(1001)));
    assert_eq!(judge(true, 0, 0o600, 1000), Err(Why::Owner(0)));
    assert_eq!(judge(true, 1000, 0o600, 1000), Ok(()));
}

#[test]
fn a_fifo_is_refused_at_once() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fifo = dir.path().join(FILE);
    let mode = rustix::fs::Mode::from_raw_mode(0o600);
    rustix::fs::mknodat(rustix::fs::CWD, &fifo, rustix::fs::FileType::Fifo, mode, 0)
        .expect("mkfifo");
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(read(&fifo).map(drop).map_err(|e| e.why())));
    let outcome = result.recv_timeout(Duration::from_secs(5));
    assert_eq!(outcome.expect("the read returns"), Err(Why::NotAFile));
}

#[test]
fn what_is_not_a_login_is_refused_and_never_quoted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let refused = |text: &str| refused(&file(dir.path(), text, 0o600));
    for text in [
        String::new(),
        format!("{ACCESS} {REFRESH}"),
        format!(r#"{{"claudeAiOauth":"{ACCESS}"}}"#),
        format!(r#"{{"claudeAiOauth":{{"accessToken":["{ACCESS}"]}}}}"#),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS} {REFRESH}"}}}}"#),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS}\nx"}}}}"#),
        format!(
            r#"{{"claudeAiOauth":{{"accessToken":"{}"}}}}"#,
            "a".repeat(MAX_TOKEN + 1)
        ),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS}","expiresAt":"{REFRESH}"}}}}"#),
        login(1).trim_end_matches('}').to_owned(),
    ] {
        assert_eq!(refused(&text), Why::NotALogin, "{} bytes", text.len());
    }
    for text in [
        "{}".to_owned(),
        r#"{"claudeAiOauth":null}"#.to_owned(),
        format!(r#"{{"claudeAiOauth":{{"refreshToken":"{REFRESH}"}}}}"#),
        format!(r#"{{"claudeAiOauth":{{"accessToken":"","refreshToken":"{REFRESH}"}}}}"#),
    ] {
        assert_eq!(refused(&text), Why::NoAccessToken, "{} bytes", text.len());
    }
    let large = format!("{}{}", login(1), " ".repeat(MAX_FILE as usize));
    assert_eq!(refused(&large), Why::TooLarge);
}

#[test]
fn only_the_same_token_after_bearer_is_the_bearer() {
    let token = AccessToken(ACCESS.into());
    assert!(token.is_bearer(format!("Bearer {ACCESS}").as_bytes()));
    let mut other = ACCESS.to_owned();
    other.replace_range(other.len() - 1.., "X");
    for sent in [
        String::new(),
        "Bearer ".into(),
        ACCESS.into(),
        format!("bearer {ACCESS}"),
        format!("Bearer  {ACCESS}"),
        format!("Bearer {ACCESS} "),
        format!("Bearer {ACCESS}x"),
        format!("Bearer {}", &ACCESS[1..]),
        format!("Bearer {other}"),
    ] {
        assert!(!token.is_bearer(sent.as_bytes()), "{} bytes", sent.len());
    }
}

#[test]
fn macos_is_refused_with_the_reason() {
    assert_eq!(supported_on("linux"), Ok(()));
    let why = supported_on("macos").expect_err("refused");
    assert!(
        why.contains("Keychain") && why.contains("Linux only"),
        "{why}"
    );
    assert!(supported_on("freebsd").is_err());
}
