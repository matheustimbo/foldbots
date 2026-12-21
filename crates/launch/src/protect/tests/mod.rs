#![allow(clippy::unwrap_used, clippy::expect_used)]

mod husky;
mod landing;
mod listed;
mod paths;
mod property;
mod table;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{
    Ask, Entry, Folder, Judged, Level, Listed, Protected, Reason, Report, What, Why, is_bool,
    parse, pathname, paths,
};
use crate::owner::{Error, Git, tests::lab_git};

/// [`super::find`] with no place the bot writes besides the project.
pub fn find(
    git: &Git,
    project: &Path,
    engine: &[String],
    inert: &[String],
) -> Result<Report, Error> {
    let ask = Ask {
        engine,
        inert,
        bot: &[],
    };
    super::find(git, project, &ask)
}

fn warn(reason: Reason) -> Level {
    Level::Warn { reason }
}

/// The config entry of `key`, if the list has one.
pub fn level_of(report: &Report, key: &str) -> Option<Level> {
    report.listed.iter().find_map(|l| match &l.what {
        What::Config { key: k, .. } if k.eq_ignore_ascii_case(key) => Some(l.level),
        _ => None,
    })
}

fn entry(origin: &str, key: &str, value: &str) -> Entry {
    Entry {
        origin: origin.into(),
        key: key.into(),
        value: Some(value.into()),
    }
}

/// An owner's repository in a lab, with a home of its own.
pub struct Owner {
    _dir: tempfile::TempDir,
    pub base: PathBuf,
    pub project: PathBuf,
    pub home: PathBuf,
}

impl Owner {
    pub fn new() -> Owner {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let (project, home) = (base.join("p"), base.join("home"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let owner = Owner {
            _dir: dir,
            base,
            project,
            home,
        };
        owner.git(&["init", "-q", "-b", "main"]);
        owner
    }

    pub fn git(&self, args: &[&str]) {
        let status = Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "lab")
            .env("GIT_AUTHOR_EMAIL", "lab@lab.invalid")
            .env("GIT_COMMITTER_NAME", "lab")
            .env("GIT_COMMITTER_EMAIL", "lab@lab.invalid")
            .arg("-C")
            .arg(&self.project)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// Adds `text` to the project's own config.
    pub fn config(&self, text: &str) {
        let path = self.project.join(".git/config");
        let mut config = std::fs::read_to_string(&path).unwrap();
        config.push_str(text);
        std::fs::write(path, config).unwrap();
    }

    pub fn file(&self, rel: &str, text: &str) {
        let path = self.project.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn find(&self) -> Report {
        find(&lab_git(&self.home), &self.project, &[], &[]).unwrap()
    }
}

fn protected_paths(report: &Report) -> Vec<String> {
    paths(&report.protected)
}

/// The config keys graded `warn`, once each.
fn warned_keys(report: &Report) -> Vec<&str> {
    let mut keys: Vec<&str> = report
        .listed
        .iter()
        .filter_map(|l| match (&l.what, l.level) {
            (What::Config { key, .. }, Level::Warn { .. }) => Some(key.as_str()),
            _ => None,
        })
        .collect();
    keys.dedup();
    keys
}

#[test]
fn the_z_output_is_read_with_origins_keys_and_values() {
    let out = b"file:.git/config\0core.hookspath\n.husky/_\0file:/h/.gitconfig\0x.flag\0command line:\0a.b\nv w\0";
    let entries = parse(out).unwrap();
    assert_eq!(
        entries,
        [
            entry("file:.git/config", "core.hookspath", ".husky/_"),
            Entry {
                origin: "file:/h/.gitconfig".into(),
                key: "x.flag".into(),
                value: None
            },
            entry("command line:", "a.b", "v w"),
        ]
    );
    assert!(parse(b"file:x\0").is_err(), "an origin without a key");
    assert!(parse(b"file:x\0k\n\xff\0").is_err(), "not UTF-8");
}

/// As git interpolated the same values here (`exp/a-facts.out`).
#[test]
fn a_pathname_is_interpolated_as_git_does() {
    let home = Path::new("/h");
    let at = |v: &str| pathname(v, home);
    assert_eq!(at("~"), Ok(Some(PathBuf::from("/h"))));
    assert_eq!(at("~/x"), Ok(Some(PathBuf::from("/h/x"))));
    assert_eq!(at("~root/x"), Ok(Some(PathBuf::from("/root/x"))));
    assert!(at("~nosuch-lab-user/x").is_err());
    assert!(at("%(prefix)/x").is_err());
    assert_eq!(at(":(optional)x"), Ok(Some(PathBuf::from("x"))));
    assert_eq!(at(":(optional)"), Ok(None));
    assert_eq!(at("a/~/b"), Ok(Some(PathBuf::from("a/~/b"))));
}

#[test]
fn a_boolean_runs_nothing_and_anything_else_is_a_command() {
    for value in ["true", "TRUE", "yes", "No", "on", "off", "1", "0", ""] {
        assert!(is_bool(value), "{value}");
    }
    for value in ["2", "./x", "truex", "mon"] {
        assert!(!is_bool(value), "{value}");
    }
    let owner = Owner::new();
    owner.config("[core]\n\tfsmonitor = true\n[pager]\n\tlog = ./pg\n\tdiff = false\n");
    assert_eq!(protected_paths(&owner.find()), ["pg"]);
}

/// A1: each value is listed by key and origin, never by value, with its grade.
#[test]
fn each_value_is_listed_by_key_and_origin_with_its_grade() {
    let owner = Owner::new();
    owner.config(
        "[core]\n\tpager = ./pager --x\n\teditor = /usr/bin/vi\n[alias]\n\tx = !./run $SECRET_LAB\n",
    );
    let report = owner.find();
    assert_eq!(protected_paths(&report), ["pager", "run"]);
    let listed = |key: &str, level| Listed {
        what: What::Config {
            key: key.into(),
            origin: "file:.git/config".into(),
        },
        level,
    };
    assert_eq!(
        report.listed,
        [
            listed("alias.x", warn(Reason::ShellLine)),
            listed("core.editor", Level::Info),
            listed("core.pager", warn(Reason::ProjectFile)),
        ]
    );
    let json: serde_json::Value = serde_json::from_str(&report.json(None).unwrap()).unwrap();
    assert!(!json.to_string().contains("SECRET_LAB"), "{json}");
    assert!(!json.to_string().contains("\"value\""), "{json}");
    assert_eq!(json["format"], 5);
    assert_eq!(
        json["listed"],
        serde_json::json!([
            {"key": "alias.x", "origin": "file:.git/config", "level": "warn",
                "reason": "runs a shell line"},
            {"key": "core.editor", "origin": "file:.git/config", "level": "info"},
            {"key": "core.pager", "origin": "file:.git/config", "level": "warn",
                "reason": "runs a project file"},
        ])
    );
}

/// A2: git reads a `!` only as a value's first character (an alias with a space before its
/// `!` ran nothing, `exp/a-facts.out`), and strips it only for the keys that take one.
#[test]
fn a_bang_counts_only_at_the_start_and_only_where_git_reads_it() {
    let owner = Owner::new();
    owner.config(concat!(
        "[alias]\n\tsp = \" !./spaced\"\n\tbang = !./banged\n\tplain = ./not-run\n",
        "[core]\n\tpager = !./pager-word\n",
    ));
    // The pager has no `!` to strip: the shell runs `!./pager-word` as one path, whose first
    // part is the folder `!.`.
    assert_eq!(protected_paths(&owner.find()), ["!.", "banged", "not-run"]);
}

/// A word that names the project root itself cannot be protected: the value is reported, and
/// every other word of the line is still protected.
#[test]
fn a_word_naming_the_root_protects_the_rest() {
    let owner = Owner::new();
    owner.config(concat!(
        "[alias]\n\tin = !cd sub && ./x\n\ttop = !cd \"$PWD\" && ./y\n",
        "\tfmt = !prettier --write .\n",
    ));
    let report = owner.find();
    assert_eq!(warned_keys(&report), ["alias.fmt", "alias.in", "alias.top"]);
    assert_eq!(
        protected_paths(&report),
        ["cd", "prettier", "sub", "x", "y"]
    );
}

/// A4: a bare or relative word is a path at the root whether or not it exists, and a word that
/// names a folder protects the folder. A missing path is protected at its first missing part.
#[test]
fn words_name_files_and_folders_that_exist_or_not() {
    let owner = Owner::new();
    std::fs::create_dir(owner.project.join("bin")).unwrap();
    owner.file("mypager", "");
    owner.config(concat!(
        "[alias]\n\tp = !PATH=./bin:$PATH tool\n",
        "[core]\n\tpager = mypager\n\teditor = myeditor\n",
        "[filter \"x\"]\n\tclean = ./tools/new/clean %f\n",
    ));
    let report = owner.find();
    assert_eq!(
        protected_paths(&report),
        ["%f", "bin", "myeditor", "mypager", "tool", "tools"]
    );
    assert_eq!(
        warned_keys(&report),
        ["alias.p", "core.editor", "core.pager", "filter.x.clean"]
    );
}

/// A5: symlinks are followed part by part, every link met is protected, `..` leaves a link's
/// target, and a chain that leaves the project protects only its links inside.
#[test]
fn links_are_followed_part_by_part() {
    let owner = Owner::new();
    let p = &owner.project;
    std::fs::create_dir_all(p.join("real-hooks")).unwrap();
    std::fs::create_dir_all(p.join("a/b")).unwrap();
    std::fs::create_dir_all(owner.base.join("elsewhere")).unwrap();
    symlink("real-hooks", p.join("hooks-link")).unwrap();
    symlink(owner.base.join("elsewhere"), p.join("out")).unwrap();
    symlink("a/b", p.join("l")).unwrap();
    owner.config(concat!(
        "[core]\n\thooksPath = hooks-link\n",
        "[filter \"y\"]\n\tsmudge = ./out/x\n",
        "[diff \"z\"]\n\ttextconv = ./l/../t\n",
    ));
    assert_eq!(
        protected_paths(&owner.find()),
        ["a/t", "hooks-link", "l", "out", "real-hooks"]
    );
}

/// A7: the keys the survey added, each read as its page says.
#[test]
fn the_surveyed_keys_name_what_they_run() {
    let owner = Owner::new();
    let abs = owner.project.display().to_string();
    owner.config(&format!(
        concat!(
            "[tar \"lab\"]\n\tcommand = ./compress -9\n",
            "[sendemail]\n\tsendmailCmd = ./sendmail -i\n\tsmtpServer = smtp.example.invalid\n",
            "[sendemail \"work\"]\n\tsmtpServer = {abs}/smtp\n",
            "[web]\n\tbrowser = ./browser\n[help]\n\tbrowser = ./hb\n[man]\n\tviewer = ./mv\n",
            "[browser \"ff\"]\n\tpath = ./ff\n[man \"k\"]\n\tcmd = ./manview\n",
            "[lfs \"customtransfer.t\"]\n\tpath = ./lfs-t\n",
            "[lfs \"extension.e\"]\n\tclean = ./lfs-clean %f\n",
            "[remote \"origin\"]\n\turl = ext::./tunnel %S\n",
            "[url \"ext::x\"]\n\tinsteadOf = https://e.invalid/\n",
            "[submodule \"s\"]\n\turl = ext::./sub-tunnel %S\n",
            "[credential]\n\thelper = store --file=./creds\n",
            "[credential \"https://e.invalid\"]\n\thelper = !./cred\n",
            "[credential \"https://f.invalid\"]\n\thelper = {abs}/abs-helper --opt\n",
            "[gpg]\n\tprogram = ./my sign\n",
            "[svn]\n\tauthorsProg = ./authors\n",
        ),
        abs = abs
    ));
    let report = owner.find();
    assert_eq!(
        protected_paths(&report),
        [
            "%f",
            "abs-helper",
            "authors",
            "compress",
            "cred",
            "creds",
            "ff",
            "lfs-clean",
            "lfs-t",
            "manview",
            "my sign",
            "sendmail",
            "smtp"
        ]
    );
    // Every key of the table is listed, the SMTP host and the tool names too: `warn`, since no
    // class grades them `info`.
    assert_eq!(
        warned_keys(&report),
        [
            "browser.ff.path",
            "credential.helper",
            "credential.https://e.invalid.helper",
            "credential.https://f.invalid.helper",
            "gpg.program",
            "help.browser",
            "lfs.customtransfer.t.path",
            "lfs.extension.e.clean",
            "man.k.cmd",
            "man.viewer",
            "remote.origin.url",
            "sendemail.sendmailcmd",
            "sendemail.smtpserver",
            "sendemail.work.smtpserver",
            "submodule.s.url",
            "svn.authorsprog",
            "tar.lab.command",
            "url.ext::x.insteadof",
            "web.browser"
        ]
    );
}

/// The includes git reads, whatever their condition, and the global config.
#[test]
fn included_and_global_config_is_read() {
    let owner = Owner::new();
    owner.git(&["config", "include.path", "../.gitconfig.local"]);
    owner.git(&["config", "includeIf.onbranch:never.path", "../conf/extra"]);
    owner.file("conf/extra", "[filter \"x\"]\n\tclean = ./tools/clean %f\n");
    std::fs::write(
        owner.home.join(".gitconfig"),
        format!(
            "[alias]\n\tlint = !./scripts/lint.sh\n\tlg = log --graph\n[core]\n\texcludesFile = {}/.ignore\n",
            owner.project.display()
        ),
    )
    .unwrap();
    let report = find(
        &lab_git(&owner.home),
        &owner.project,
        &["t3.json".into()],
        &[],
    )
    .unwrap();
    assert_eq!(
        protected_paths(&report),
        [
            "%f",
            ".gitconfig.local",
            ".ignore",
            "conf/extra",
            "log",
            "scripts",
            "t3.json",
            "tools"
        ]
    );
    let extra: Vec<&Protected> = report
        .protected
        .iter()
        .filter(|p| p.path == "conf/extra")
        .collect();
    assert!(
        matches!(&extra[0].why, Why::Config { key, origin } if key == "includeif.onbranch:never.path" && origin == "file:.git/config"),
        "{extra:?}"
    );
}

/// A9: the report after a run names the paths the config names now and did not before, and
/// each entry listed now that was not with the same bytes and as good a grade: new, other
/// bytes, or worse.
#[test]
fn a_recheck_reports_what_changed() {
    let config = |path: &str| Protected {
        path: path.into(),
        why: Why::Config {
            key: "core.pager".into(),
            origin: "file:.git/config".into(),
        },
    };
    let judged = |key: &str, digest, level| Judged {
        what: What::Config {
            key: key.into(),
            origin: "file:.git/config".into(),
        },
        digest,
        level,
    };
    let report = |protected, judged: Vec<Judged>| Report {
        protected,
        listed: super::listed(judged.iter()),
        judged,
    };
    let shell = warn(Reason::ShellLine);
    let before = report(
        vec![config("a")],
        vec![
            judged("alias.old", 1, shell),
            judged("core.pager", 2, Level::Info),
            judged("alias.same", 3, shell),
            judged("alias.better", 7, shell),
        ],
    );
    let after = report(
        vec![config("a"), config("b")],
        vec![
            judged("alias.old", 1, shell),
            judged("core.pager", 2, shell),
            judged("alias.same", 4, shell),
            judged("alias.new", 5, shell),
            judged("alias.info", 6, Level::Info),
            judged("alias.better", 7, Level::Info),
        ],
    );
    let json: serde_json::Value =
        serde_json::from_str(&before.json(Some(&Ok(after))).unwrap()).unwrap();
    assert_eq!(
        json["changed"],
        serde_json::json!([{"path": "b", "reason": "config", "key": "core.pager", "origin": "file:.git/config"}])
    );
    let item = |key: &str| serde_json::json!({"key": key, "origin": "file:.git/config", "level": "warn", "reason": "runs a shell line"});
    assert_eq!(
        json["changed_listed"],
        serde_json::json!([
            {"key": "alias.info", "origin": "file:.git/config", "level": "info"},
            item("alias.new"),
            item("alias.same"),
            item("core.pager")
        ]),
        "new, other bytes, and info before; not the same, nor one graded better"
    );
    assert_eq!(json["format"], 5);
    assert_eq!(json["protected"].as_array().map(Vec::len), Some(1));
    assert!(!json.to_string().contains("digest"), "{json}");
    let failed: serde_json::Value = serde_json::from_str(
        &before
            .json(Some(&Err(crate::owner::Error("lab".into()))))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(failed["changed_unknown"], "lab");
    assert!(!before.json(None).unwrap().contains("changed"));
}

/// The same key, origin and grade with other bytes is a change: the digest is of the value.
#[test]
fn a_value_whose_bytes_change_is_reported_as_changed() {
    let owner = Owner::new();
    owner.git(&["config", "alias.x", "!./run $A"]);
    let before = owner.find();
    owner.git(&["config", "alias.x", "!./run $B"]);
    let json: serde_json::Value =
        serde_json::from_str(&before.json(Some(&Ok(owner.find()))).unwrap()).unwrap();
    assert_eq!(json["changed"], serde_json::json!([]));
    assert_eq!(
        json["changed_listed"],
        serde_json::json!([{"key": "alias.x", "origin": "file:.git/config", "level": "warn", "reason": "runs a shell line"}])
    );
    let same: serde_json::Value =
        serde_json::from_str(&before.json(Some(&Ok(before.clone()))).unwrap()).unwrap();
    assert_eq!(same["changed_listed"], serde_json::json!([]));
}

#[test]
fn a_config_that_names_the_project_folder_is_refused() {
    let owner = Owner::new();
    owner.config("[core]\n\thooksPath = .\n");
    let error = find(&lab_git(&owner.home), &owner.project, &[], &[]).unwrap_err();
    assert!(
        error.0.contains("names the project folder itself"),
        "{error}"
    );
}

#[test]
fn an_engine_path_that_is_not_plain_is_refused() {
    let owner = Owner::new();
    let git = lab_git(&owner.home);
    for bad in ["/abs", "../up", "a//b"] {
        assert!(
            find(&git, &owner.project, &[bad.into()], &[]).is_err(),
            "{bad}"
        );
    }
}

/// A config file git cannot read stops the start. A global config that is not valid config
/// makes git exit 128 before it prints anything, which is not "no config": the project's own
/// `core.hooksPath` would go unread.
#[test]
fn a_config_git_cannot_read_stops_the_start() {
    let owner = Owner::new();
    std::fs::write(owner.home.join(".gitconfig"), "[core\n").unwrap();
    owner.config("[core]\n\thooksPath = .husky\n");
    let error = find(&lab_git(&owner.home), &owner.project, &[], &[]).unwrap_err();
    assert!(error.0.contains("bad config line"), "{error}");
}
