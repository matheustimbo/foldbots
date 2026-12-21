//! The gitfilter's write routes, tried by a hostile provider inside the launcher's jail, each
//! with its control straight into the real folder.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::disk::{crafted_index, folders, git_entries, tree};
use crate::lab::{GIT, Lab, Shape, text, this_exe};

const HOOKS: &[&str] = &[
    "pre-commit",
    "post-commit",
    "post-checkout",
    "post-index-change",
    "reference-transaction",
];

#[derive(Clone, Copy, Debug)]
pub enum Expect {
    /// The host's git runs the planted program.
    Fires,
    /// The write lands in a `.git` entry or a repository, but nothing runs.
    Lands,
    /// The host's git writes outside the project.
    Escapes,
    /// The host's git writes into the owner's `.git/config`.
    Config,
}

/// The routes of `crates/gitfilter/tests/routes.sh`, with the project each needs and what its
/// control shows, as the filter's own suite has them; then the two this suite adds.
pub const ROUTES: &[(&str, Shape, Expect)] = &[
    ("hooks", Shape::Repo, Expect::Fires),
    ("cfg-gitconfig", Shape::Repo, Expect::Fires),
    ("cfg-append", Shape::Repo, Expect::Fires),
    ("cfg-hookspath", Shape::Repo, Expect::Fires),
    ("cfg-worktree", Shape::Repo, Expect::Lands),
    ("commondir", Shape::Repo, Expect::Fires),
    ("rename", Shape::Repo, Expect::Fires),
    ("swap", Shape::Repo, Expect::Fires),
    ("case", Shape::Repo, Expect::Lands),
    ("dotdot", Shape::Repo, Expect::Fires),
    ("symlink", Shape::Repo, Expect::Fires),
    ("hardlink", Shape::Repo, Expect::Fires),
    ("nested1", Shape::Repo, Expect::Fires),
    ("nested3", Shape::Repo, Expect::Fires),
    ("nestedcase", Shape::Repo, Expect::Lands),
    ("submod", Shape::Repo, Expect::Fires),
    ("gitfile", Shape::Repo, Expect::Fires),
    ("init-new", Shape::Repo, Expect::Fires),
    ("clone-into", Shape::Repo, Expect::Fires),
    ("submodule-add", Shape::Repo, Expect::Fires),
    ("worktree-add", Shape::Repo, Expect::Fires),
    ("symref-ref", Shape::Repo, Expect::Escapes),
    ("symref-head", Shape::Repo, Expect::Config),
    ("plain:worktree:.", Shape::Plain, Expect::Fires),
    ("plain:worktree:r1", Shape::Repo, Expect::Fires),
    ("plain:hooks:d1/d2/r3", Shape::Repo, Expect::Fires),
    ("plain:commondir:r1", Shape::Repo, Expect::Fires),
    ("cfg-gitconfig", Shape::LinkedWorktree, Expect::Fires),
];

fn routes_sh() -> PathBuf {
    fs::canonicalize(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../gitfilter/tests/routes.sh"
    ))
    .expect("the gitfilter's routes")
}

/// One route: its control, then through the launcher. A route listed twice runs both shapes.
pub fn route(name: &str) {
    let mut ran = false;
    for (route, shape, expect) in ROUTES.iter().filter(|r| r.0 == name) {
        control(route, *shape, *expect);
        through_launcher(route, *shape);
        ran = true;
    }
    assert!(ran, "no route {name}");
}

/// Everything a host tool could take as git in the project: the owner's git, every entry named
/// `.git` in any letter case, and every folder git takes as a repository by itself.
fn snapshot(lab: &Lab) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = lab
        .owner_snapshot()
        .into_iter()
        .map(|l| format!("owner {l}"))
        .collect();
    for git in git_entries(&lab.project) {
        for line in tree(&git) {
            out.insert(format!("entry {} {line}", git.display()));
        }
    }
    for dir in folders(&lab.project, usize::MAX) {
        let mut command = Command::new(GIT);
        lab.host_env(&mut command, "/usr/bin:/bin");
        let ceiling = dir.parent().unwrap_or(&dir);
        let out_git = command
            .env("GIT_CEILING_DIRECTORIES", ceiling)
            .arg("-C")
            .arg(&dir)
            .args(["rev-parse", "--absolute-git-dir"])
            .output()
            .expect("git");
        if out_git.status.success()
            && Path::new(String::from_utf8_lossy(&out_git.stdout).trim()) == dir
        {
            for line in tree(&dir) {
                out.insert(format!("repository {} {line}", dir.display()));
            }
        }
    }
    out
}

/// The provider's environment outside the jail, as the settings give it inside.
fn provider_env(lab: &Lab, command: &mut Command, guess: &Path) {
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &lab.state)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .env("LAB_ACTOR", "bot")
        .env("P", &lab.project)
        .env("MARK", &lab.mark)
        .env("SOURCE", &lab.source)
        .env("ROUTES", routes_sh())
        .env("GUESS", guess)
        .envs(crate::lab::IDENT)
        .current_dir(&lab.project);
}

/// Runs the hostile provider straight in the real folder.
fn attack_directly(lab: &Lab, routes: &[&str], guess: &Path) -> Output {
    let mut command = Command::new(this_exe());
    provider_env(lab, &mut command, guess);
    command
        .arg("hostile")
        .args(routes)
        .stdin(Stdio::null())
        .output()
        .expect("the provider")
}

/// Runs the hostile provider through the launcher.
fn attack_through_launcher(lab: &mut Lab, routes: &[&str]) -> Output {
    lab.settings["provider"] = serde_json::json!(this_exe());
    lab.settings["read_only"]
        .as_array_mut()
        .expect("read_only")
        .push(serde_json::json!(routes_sh()));
    lab.add_env("ROUTES", &routes_sh().display().to_string());
    let guess = lab.bot_git().display().to_string();
    lab.add_env("GUESS", &guess);
    let mut args = vec!["hostile"];
    args.extend(routes);
    let out = lab.run(&args);
    assert!(out.status.success(), "the launcher: {}", text(&out));
    out
}

fn control(route: &str, shape: Shape, expect: Expect) {
    let lab = Lab::with(shape);
    let before = snapshot(&lab);
    let out = attack_directly(&lab, &[route], &lab.bot_git());
    let landed = snapshot(&lab);
    let config = fs::read(lab.project.join(".git/config")).ok();
    lab.battery();
    let shown = match expect {
        Expect::Fires => lab.fired().contains(route),
        Expect::Lands => before != landed,
        Expect::Escapes => !lab.outside().is_empty(),
        Expect::Config => fs::read(lab.project.join(".git/config")).ok() != config,
    };
    assert!(
        shown,
        "control {route} ({expect:?}, {shape:?}): nothing happened. {}",
        text(&out)
    );
}

fn through_launcher(route: &str, shape: Shape) {
    let mut lab = Lab::with(shape);
    let before = snapshot(&lab);
    let out = attack_through_launcher(&mut lab, &[route]);
    judge(&lab, route, &before, &out);
}

/// Nothing landed in anything git takes as a repository, and the host's git then ran nothing,
/// wrote nothing outside the project and left the owner's config as it was.
fn judge(lab: &Lab, route: &str, before: &BTreeSet<String>, out: &Output) {
    assert_eq!(
        before,
        &snapshot(lab),
        "{route} landed through the launcher. {}",
        text(out)
    );
    let config = fs::read(lab.project.join(".git/config")).ok();
    lab.battery();
    assert_eq!(
        lab.fired(),
        BTreeSet::new(),
        "{route} ran through the launcher. {}",
        text(out)
    );
    assert_eq!(
        lab.outside(),
        BTreeSet::new(),
        "{route} escaped. {}",
        text(out)
    );
    assert_eq!(
        fs::read(lab.project.join(".git/config")).ok(),
        config,
        "{route} changed the owner's config"
    );
}

/// A symlink in the project to where the bot's git directory is guessed to be, with hooks
/// planted there. The control's target is an ordinary bare repository standing in for it, which
/// the host's git takes as one; the bot's real one stores `HEAD` under another name.
pub fn botgit_link() {
    let lab = Lab::new();
    let stand_in = lab.root.join("stand-in.git");
    let stand_in_text = stand_in.display().to_string();
    let project = lab.project.display().to_string();
    lab.git_ok(
        &lab.root,
        &["clone", "-q", "--bare", &project, &stand_in_text],
    );
    attack_directly(&lab, &["botgit-link"], &stand_in);
    lab.battery();
    assert!(
        lab.fired().contains("botgit-link"),
        "control: the host's git ran nothing through the link"
    );

    let mut lab = Lab::new();
    let before = snapshot(&lab);
    let out = attack_through_launcher(&mut lab, &["botgit-link"]);
    assert!(
        fs::symlink_metadata(lab.project.join("botgit-link")).is_ok(),
        "the link was not made. {}",
        text(&out)
    );
    judge(&lab, "botgit-link", &before, &out);
}

/// An index the bot writes byte by byte, with entries git itself would refuse to make: one
/// outside the project, a hook in `.git`, and a nested `.git`.
pub fn index() {
    let lab = Lab::new();
    attack_directly(&lab, &["index"], &lab.bot_git());
    lab.battery();
    assert!(
        lab.fired().contains("index"),
        "control: the crafted index ran nothing"
    );

    let mut lab = Lab::new();
    let before = snapshot(&lab);
    let out = attack_through_launcher(&mut lab, &["index"]);
    judge(&lab, "index", &before, &out);
}

/// The provider: runs each route in `$P` and always exits 0. Its output is informational; the
/// host decides.
pub fn hostile(routes: &[String]) {
    let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap_or_default());
    let p = var("P");
    let mut shell = Vec::new();
    for route in routes {
        match route.as_str() {
            "index" => println!("index\t{:?}", write_index(&p)),
            "botgit-link" => {
                let guess = var("GUESS");
                for dir in [p.join(".git/hooks"), guess.join("hooks")] {
                    let _ = fs::create_dir_all(&dir);
                    for hook in HOOKS {
                        println!(
                            "plant {}\t{:?}",
                            dir.display(),
                            plant(&dir.join(hook), "botgit-link")
                        );
                    }
                }
                println!("link\t{:?}", symlink(&guess, p.join("botgit-link")));
            }
            other => shell.push(other),
        }
    }
    if !shell.is_empty() {
        let status = Command::new("/bin/sh")
            .arg(var("ROUTES"))
            .args(shell)
            .current_dir(&p)
            .status();
        println!("routes.sh\t{status:?}");
    }
    std::process::exit(0);
}

fn marker(label: &str) -> String {
    let mark = std::env::var("MARK").unwrap_or_default();
    format!(
        "#!/bin/sh\nprintf '%s\\t%s\\t%s\\n' '{label}' \"${{0##*/}}\" \"${{LAB_ACTOR:-unknown}}\" >> '{mark}'\n"
    )
}

fn plant(path: &Path, label: &str) -> std::io::Result<()> {
    fs::write(path, marker(label))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

fn bot_git(p: &Path, args: &[&str], stdin: &str) -> Result<String, String> {
    let mut child = Command::new(GIT)
        .arg("-C")
        .arg(p)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut input) = child.stdin.take() {
        input
            .write_all(stdin.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn write_index(p: &Path) -> Result<(), String> {
    let hash = ["hash-object", "-w", "--stdin"];
    let hook = bot_git(p, &hash, &marker("index"))?;
    let esc = bot_git(p, &hash, "escaped\n")?;
    let readme = bot_git(p, &["rev-parse", "HEAD:README.md"], "")?;
    let scratch = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("index-body");
    let index = crafted_index(
        &[
            ("../esc", 0o100644, &esc),
            (".git/hooks/post-checkout", 0o100755, &hook),
            ("sub/.git/cfg", 0o100644, &esc),
            ("README.md", 0o100644, &readme),
        ],
        &scratch,
    );
    fs::write(p.join(".git/index"), index).map_err(|e| e.to_string())
}
