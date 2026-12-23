//! A bot whose owner lets it use the owner's own Claude Code login: a session's provider gets the
//! login's access token in its environment and nothing else of the file, and a login that is not
//! right starts no session. Every login here is made up, in the lab's own home.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use launch::refused::What;

use crate::input::{all_left, run};
use crate::lab::{ENGINE, Lab, assert_nothing_left, finish, nonce, text, wait_for_file};
use crate::procs::{Role, chain, seen};

/// A made-up login in the lab's home, with the settings naming it.
pub struct Login {
    file: PathBuf,
    access: String,
    refresh: String,
}

impl Login {
    pub fn in_lab(lab: &mut Lab) -> Login {
        let folder = lab.home.join(".claude");
        fs::create_dir(&folder).expect("a configuration folder");
        let mut login = Login {
            file: folder.join(".credentials.json"),
            access: String::new(),
            refresh: format!("sk-ant-ort01-{}", nonce()),
        };
        login.renew();
        lab.settings["claude_login"] = serde_json::json!(login.file);
        login
    }

    /// A new access token, in a new file over the old one.
    fn renew(&mut self) {
        self.access = format!("sk-ant-oat01-{}", nonce());
        let new = self.file.with_extension("new");
        self.write(&new, &self.json());
        fs::rename(&new, &self.file).expect("rename");
    }

    fn json(&self) -> String {
        serde_json::json!({"claudeAiOauth": {
            "accessToken": self.access,
            "refreshToken": self.refresh,
            "expiresAt": 4_102_444_800_000u64,
        }})
        .to_string()
    }

    fn write(&self, at: &Path, text: &str) {
        fs::write(at, text).expect("a login");
        fs::set_permissions(at, fs::Permissions::from_mode(0o600)).expect("0600");
    }

    /// What `sha256sum` says of the access token, so no test needs to write it down.
    fn hash(&self) -> String {
        let at = self.file.with_extension("hash");
        self.write(&at, &self.access);
        let out = Command::new("/usr/bin/sha256sum").arg(&at).output();
        fs::remove_file(&at).expect("remove");
        let out = out.expect("sha256sum").stdout;
        String::from_utf8_lossy(&out)[..64].to_owned()
    }

    pub fn quoted_in(&self, bytes: &[u8]) -> bool {
        [&self.access, &self.refresh]
            .into_iter()
            .any(|token| holds(bytes, token))
    }
}

fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

/// Every file below `at` but `login` that holds `text`.
fn files_with(at: &Path, login: &Path, text: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(at).into_iter().flatten().flatten() {
        let (path, kind) = (entry.path(), entry.file_type().expect("a type"));
        if kind.is_dir() {
            files_with(&path, login, text, found);
        } else if kind.is_file()
            && path != login
            && holds(&fs::read(&path).unwrap_or_default(), text)
        {
            found.push(path);
        }
    }
}

/// Notes the hash of the token, whether the login is in sight by its path or by any variable or
/// command line, and then holds the session open while `.lab-hold` is there.
const LOOKS: &str = r#"
{
  printf 'token\t%s\n' "$(printf %s "$CLAUDE_CODE_OAUTH_TOKEN" | sha256sum | cut -c1-64)"
  if ls "$OWNERS" >/dev/null 2>&1; then echo 'the file is in sight'; fi
  grep -aoh 'sk-ant-[o][ar]t01' /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null | sort -u
} >"$P/.lab-report"
: >"$P/.lab-up"
while [ -e "$P/.lab-hold" ]; do sleep 0.1; done
"#;

pub fn a_claude_login_gives_the_provider_its_access_token_alone() {
    let mut lab = Lab::new();
    let login = Login::in_lab(&mut lab);
    let hash = login.hash();
    lab.add_env("OWNERS", &login.file.display().to_string());
    let before = fs::read(&login.file).expect("read");
    fs::write(lab.project.join(".lab-hold"), "").expect("hold");

    let mut child = lab.launch_script(LOOKS, &ENGINE).spawn().expect("start");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let needles = [login.access.clone(), login.refresh.clone()];
    let report = seen(&chain(child.id()), &needles);
    fs::remove_file(lab.project.join(".lab-hold")).expect("go on");
    let out = finish(child, Duration::from_secs(60));
    assert!(out.status.success(), "{}", out.status);

    let said = lab.read_report();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines,
        [format!("token\t{hash}").as_str(), "sk-ant-oat01"],
        "the access token alone, and only in an environment"
    );
    let mut provider = false;
    for process in &report {
        assert_eq!(process.cmdline, [false, false], "{:?}", process.role);
        let Some(environ) = &process.environ else {
            continue;
        };
        assert!(!environ[1], "{:?} has the refresh token", process.role);
        provider |= environ[0] && process.role == Role::Provider;
        assert!(
            !environ[0] || matches!(process.role, Role::Entry | Role::Provider),
            "{:?} has the token",
            process.role
        );
    }
    assert!(provider, "control: the host reads it in the provider's");
    assert!(!login.quoted_in(&out.stdout) && !login.quoted_in(&out.stderr));
    for token in &needles {
        let mut found = Vec::new();
        files_with(&lab.root, &login.file, token, &mut found);
        assert_eq!(found, [] as [PathBuf; 0]);
    }
    assert!(fs::read(&login.file).expect("read") == before, "rewritten");
    assert_nothing_left(&lab);
}

/// Answers when it holds something in the token's place that is no token, and none is in sight.
const ASKS: &str = r#"
[ -n "$CLAUDE_CODE_OAUTH_TOKEN" ] || exit 1
grep -aq 'sk-ant-[o][ar]t01' /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null && exit 2
echo 9.9.9
"#;

/// Only a session needs the token, so a start that runs no turn holds none, also when the login is
/// good and a session of the same bot would.
pub fn a_start_that_runs_no_turn_gets_no_token() {
    let mut lab = Lab::new();
    let login = Login::in_lab(&mut lab);
    let out = run(lab.launch_script(ASKS, &["--version"]), Vec::new());
    assert!(out.status.success(), "{}: {}", out.status, text(&out));
    assert_eq!(out.stdout, b"9.9.9\n");
    let out = run(lab.launch_script(ASKS, &ENGINE), Vec::new());
    assert_eq!(out.status.code(), Some(2), "control: a session holds it");
    assert!(!login.quoted_in(&out.stdout) && !login.quoted_in(&out.stderr));
    assert_nothing_left(&lab);
}

/// Each start is refused before the provider runs, with a sentence for the owner that quotes
/// nothing of the file. What an engine only asks is answered all the same, with no token.
pub fn a_claude_login_that_is_not_right_stops_the_session() {
    type Break = fn(&Login);
    let cases: [(&str, Break, &str); 5] = [
        (
            "a link",
            |l| {
                let real = l.file.with_extension("real");
                fs::rename(&l.file, &real).expect("rename");
                symlink(&real, &l.file).expect("symlink");
            },
            "is a link",
        ),
        (
            "an open mode",
            |l| {
                fs::set_permissions(&l.file, fs::Permissions::from_mode(0o640)).expect("chmod");
            },
            "has mode 640",
        ),
        (
            "missing",
            |l| fs::remove_file(&l.file).expect("remove"),
            "is not there: sign in",
        ),
        (
            "no JSON",
            |l| l.write(&l.file, &format!("{} {}", l.access, l.refresh)),
            "is not the JSON",
        ),
        (
            "no access token",
            |l| {
                let text = format!(r#"{{"claudeAiOauth":{{"refreshToken":"{}"}}}}"#, l.refresh);
                l.write(&l.file, &text);
            },
            "holds no access token",
        ),
    ];
    for (what, spoil, reason) in cases {
        let mut lab = Lab::new();
        let login = Login::in_lab(&mut lab);
        spoil(&login);
        let out = run(lab.launch_script(LOOKS, &ENGINE), Vec::new());
        assert!(!login.quoted_in(&out.stderr), "{what}: quoted");
        assert_eq!(out.status.code(), Some(125), "{what}: {}", text(&out));
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(said.contains(reason), "{what}: {said}");
        let left = all_left(&lab);
        assert_eq!(left.len(), 1, "{what}: {left:?}");
        assert!(left[0].0 == What::Session, "{what}: {left:?}");
        assert!(left[0].1.contains(reason), "{what}: {left:?}");
        assert!(!login.quoted_in(left[0].1.as_bytes()), "{what}: quoted");
        assert!(!lab.report().exists(), "{what}: the provider ran");

        let out = run(lab.launch_script(ASKS, &["--version"]), Vec::new());
        assert!(out.status.success(), "{what}: {}", text(&out));
        assert_eq!(out.stdout, b"9.9.9\n", "{what}: a start that runs no turn");
        assert_nothing_left(&lab);
    }
}

pub fn a_new_session_takes_the_renewed_claude_login() {
    let mut lab = Lab::new();
    let mut login = Login::in_lab(&mut lab);
    let session = |lab: &Lab| {
        let out = run(lab.launch_script(LOOKS, &ENGINE), Vec::new());
        assert!(out.status.success(), "{}", out.status);
        lab.read_report()
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    lab.add_env("OWNERS", "/none");
    let first = login.hash();
    assert_eq!(session(&lab), format!("token\t{first}"));
    login.renew();
    let second = login.hash();
    assert_ne!(first, second);
    assert_eq!(session(&lab), format!("token\t{second}"));
    assert_nothing_left(&lab);
}
