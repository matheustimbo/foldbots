//! The bot's git directory as an attacker writes it: config, hooks, refs, symlinks, alternates,
//! `commondir`, and objects. Each case shows the attack landing on a naive baseline, and the tool
//! refusing it or passing it by, judged from outside: no program of the bot's ran (a canary file),
//! and the owner's folder is byte for byte as before, but for the one namespaced ref.

mod support;

use std::os::unix::fs::symlink;

use gitferry::Error;
use support::Lab;

/// A bot commit on `work`, a config line set in the bot's git directory, and a naive git command
/// that runs the program it names.
fn config_names_a_program(config: &str, naive: &[&str], env: &[(&str, &str)]) {
    let lab = Lab::new();
    let canary = lab.canary_script();
    let canary = canary.to_str().expect("utf-8");
    let tip = lab.bot_commit("work", &[("a", b"a\n")]);
    let config = config.replace("CANARY", canary);
    let path = lab.bot.join("config");
    let mut text = std::fs::read_to_string(&path).expect("config");
    text.push_str(&config);
    std::fs::write(&path, text).expect("config");

    let before = lab.snapshot();
    lab.import("work", false)
        .expect("the bot's commit itself is fine");
    lab.assert_only_ref(&before, "work");

    let wt = lab.root.join("wt");
    std::fs::create_dir_all(&wt).expect("wt");
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(k, v)| {
            (
                *k,
                if *v == "WT" {
                    wt.to_str().expect("utf-8")
                } else {
                    v
                },
            )
        })
        .collect();
    let naive: Vec<String> = naive.iter().map(|a| a.replace("TIP", &tip)).collect();
    let naive: Vec<&str> = naive.iter().map(String::as_str).collect();
    let _ = lab.naive(&naive, &env);
    assert!(
        lab.canary_fired(),
        "control: the naive baseline runs the bot's program"
    );
}

#[test]
fn config_core_fsmonitor() {
    config_names_a_program(
        "[core]\n\tfsmonitor = CANARY\n",
        &["status"],
        &[("GIT_WORK_TREE", "WT")],
    );
}

#[test]
fn config_core_hooks_path() {
    let lab = Lab::new();
    let hooks = lab.root.join("evil-hooks");
    std::fs::create_dir(&hooks).expect("mkdir");
    std::fs::copy(lab.canary_script(), hooks.join("reference-transaction")).expect("hook");
    let tip = lab.bot_commit("work", &[("a", b"a\n")]);
    let path = lab.bot.join("config");
    let mut text = std::fs::read_to_string(&path).expect("config");
    text.push_str(&format!("[core]\n\thooksPath = {}\n", hooks.display()));
    std::fs::write(&path, text).expect("config");

    let before = lab.snapshot();
    lab.import("work", false).expect("import");
    lab.assert_only_ref(&before, "work");

    let _ = lab.naive(&["update-ref", "refs/heads/x", &tip], &[]);
    assert!(
        lab.canary_fired(),
        "control: the naive baseline runs the bot's hook"
    );
}

#[test]
fn hooks_in_the_bots_hooks_folder() {
    let lab = Lab::new();
    std::fs::create_dir_all(lab.bot.join("hooks")).expect("mkdir");
    std::fs::copy(
        lab.canary_script(),
        lab.bot.join("hooks/reference-transaction"),
    )
    .expect("hook");
    let tip = lab.bot_commit("work", &[("a", b"a\n")]);
    // `bot_commit` ran the bot's own git, which ran the hook: that is the bot's business.
    std::fs::remove_file(&lab.canary).ok();

    let before = lab.snapshot();
    lab.import("work", false).expect("import");
    lab.assert_only_ref(&before, "work");

    let _ = lab.naive(&["update-ref", "refs/heads/x", &tip], &[]);
    assert!(
        lab.canary_fired(),
        "control: the naive baseline runs the bot's hook"
    );
}

#[test]
fn config_core_ssh_command() {
    // `PATH` leads nowhere, so a naive push that ignored the setting could not reach a network.
    config_names_a_program(
        "[core]\n\tsshCommand = CANARY\n",
        &["push", "ssh://example.invalid/x", "TIP:refs/heads/x"],
        &[("PATH", "/nonexistent")],
    );
}

#[test]
fn config_alias() {
    config_names_a_program("[alias]\n\tlook = !CANARY\n", &["look"], &[]);
}

/// A naive reader of the bot's refs: it follows `ref: <path>` by joining the path.
fn naive_read(lab: &Lab, name: &str) -> Option<String> {
    let mut path = lab.bot.join(name);
    for _ in 0..5 {
        let text = std::fs::read_to_string(&path).ok()?;
        match text.trim().strip_prefix("ref: ") {
            Some(target) => path = lab.bot.join(target),
            None => return Some(text.trim().to_owned()),
        }
    }
    None
}

#[test]
fn a_symbolic_ref_that_leaves_refs_heads() {
    let lab = Lab::new();
    let commit = lab.bot_commit("real", &[("a", b"a\n")]);
    std::fs::write(lab.root.join("outside"), format!("{commit}\n")).expect("outside");
    std::fs::create_dir_all(lab.bot.join("refs/remotes")).expect("mkdir");
    std::fs::write(lab.bot.join("refs/remotes/x"), format!("{commit}\n")).expect("ref");
    std::fs::write(lab.bot.join("refs/heads/out"), "ref: ../outside\n").expect("ref");
    std::fs::write(lab.bot.join("refs/heads/remote"), "ref: refs/remotes/x\n").expect("ref");
    std::fs::write(lab.bot.join("refs/heads/loop"), "ref: refs/heads/loop\n").expect("ref");
    let before = lab.snapshot();
    for name in ["out", "remote", "loop"] {
        assert!(matches!(lab.tip(name), Err(Error::Refused(_))), "{name}");
        assert!(
            matches!(lab.import(name, false), Err(Error::Refused(_))),
            "{name}"
        );
    }
    lab.assert_untouched(&before);
    // Controls: a naive reader leaves the folder, and git follows a symref out of refs/heads.
    assert_eq!(naive_read(&lab, "refs/heads/out"), Some(commit.clone()));
    let followed = lab.naive(&["rev-parse", "refs/heads/remote"], &[]);
    assert_eq!(String::from_utf8_lossy(&followed.stdout).trim(), commit);
}

#[test]
fn packed_refs_with_a_crafted_line() {
    let lab = Lab::new();
    let real = lab.bot_commit("real", &[("a", b"a\n")]);
    let main = lab.owner_git(&["rev-parse", "main"]);
    std::fs::write(
        lab.bot.join("packed-refs"),
        format!("{main} refs/heads/twice\n{real} refs/heads/twice\n"),
    )
    .expect("packed-refs");
    let before = lab.snapshot();
    assert!(matches!(lab.tip("twice"), Err(Error::Refused(_))));
    assert!(matches!(lab.import("twice", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    // Control: git picks one of the two silently.
    let picked = lab.naive(&["rev-parse", "refs/heads/twice"], &[]);
    assert!(picked.status.success());
}

#[test]
fn ref_names_with_dots_control_bytes_lock_or_a_path_that_climbs() {
    let lab = Lab::new();
    for bad in [
        "a..b",
        "a\u{1}b",
        "work.lock",
        "../../config",
        "..",
        "a/../../b",
    ] {
        assert!(broker::BranchName::parse(bad).is_err(), "{bad:?}");
    }
    // Control: a naive reader of `refs/heads/<name>` reads the bot's config as a ref.
    assert!(naive_read(&lab, "refs/heads/../../config").is_some());
}

#[test]
fn a_symlink_at_objects() {
    let lab = Lab::new();
    let secret = lab.root.join("secret.git");
    lab.run(&lab.root, &["init", "-q", "--bare", "secret.git"], None);
    let blob = String::from_utf8_lossy(
        &lab.run_env(
            &lab.root,
            &["hash-object", "-w", "--stdin"],
            Some(&secret),
            &[],
        )
        .stdout,
    )
    .trim()
    .to_owned();
    lab.bot_commit("work", &[("a", b"a\n")]);
    std::fs::remove_dir_all(lab.bot.join("objects")).expect("rm");
    symlink(secret.join("objects"), lab.bot.join("objects")).expect("symlink");
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    assert!(
        lab.naive(&["cat-file", "-e", &blob], &[]).status.success(),
        "control"
    );
}

#[test]
fn a_symlink_at_a_pack() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    lab.pack_bot();
    let pack_dir = lab.bot.join("objects/pack");
    let elsewhere = lab.root.join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("mkdir");
    for entry in std::fs::read_dir(&pack_dir).expect("packs").flatten() {
        let moved = elsewhere.join(entry.file_name());
        std::fs::rename(entry.path(), &moved).expect("move");
        symlink(&moved, entry.path()).expect("symlink");
    }
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    assert!(
        lab.naive(&["cat-file", "-e", &commit], &[])
            .status
            .success(),
        "control"
    );
}

#[test]
fn a_symlink_at_a_ref() {
    let lab = Lab::new();
    let commit = lab.bot_commit("real", &[("a", b"a\n")]);
    std::fs::write(lab.root.join("outside"), format!("{commit}\n")).expect("outside");
    symlink(lab.root.join("outside"), lab.bot.join("refs/heads/work")).expect("symlink");
    let before = lab.snapshot();
    assert!(matches!(lab.tip("work"), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    let followed = lab.naive(&["rev-parse", "refs/heads/work"], &[]);
    assert_eq!(
        String::from_utf8_lossy(&followed.stdout).trim(),
        commit,
        "control"
    );
}

#[test]
fn a_symlink_at_packed_refs() {
    let lab = Lab::new();
    let commit = lab.bot_commit("real", &[("a", b"a\n")]);
    std::fs::write(
        lab.root.join("outside"),
        format!("{commit} refs/heads/work\n"),
    )
    .expect("outside");
    symlink(lab.root.join("outside"), lab.bot.join("packed-refs")).expect("symlink");
    let before = lab.snapshot();
    assert!(matches!(lab.tip("work"), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    let followed = lab.naive(&["rev-parse", "refs/heads/work"], &[]);
    assert_eq!(
        String::from_utf8_lossy(&followed.stdout).trim(),
        commit,
        "control"
    );
}

#[test]
fn alternates_that_name_a_host_path() {
    let lab = Lab::new();
    let secret = lab.root.join("secret.git");
    lab.run(&lab.root, &["init", "-q", "--bare", "secret.git"], None);
    let output = std::process::Command::new(&lab.git)
        .args(["hash-object", "-w", "--stdin"])
        .env_clear()
        .env("GIT_DIR", &secret)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().expect("stdin").write_all(b"SECRET\n")?;
            child.wait_with_output()
        })
        .expect("hash-object");
    let blob = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    lab.bot_commit_plus("work", "100644", "blob", &blob, "stolen");
    std::fs::write(
        lab.bot.join("objects/info/alternates"),
        format!("{}\n", secret.join("objects").display()),
    )
    .expect("alternates");
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    assert!(!lab.owner_has(&blob));
    let shown = lab.naive(&["cat-file", "-p", &blob], &[]);
    assert_eq!(
        shown.stdout, b"SECRET\n",
        "control: git reads through the bot's alternates"
    );
}

#[test]
fn commondir_and_gitdir_files() {
    let lab = Lab::new();
    let own = lab.bot_commit("work", &[("a", b"own\n")]);
    let other = lab.root.join("other.git");
    lab.run(&lab.root, &["init", "-q", "--bare", "other.git"], None);
    let main = lab.owner_git(&["rev-parse", "main"]);
    std::fs::write(other.join("refs/heads/work"), format!("{main}\n")).expect("ref");
    std::fs::write(lab.bot.join("commondir"), format!("{}\n", other.display())).expect("commondir");
    std::fs::write(
        lab.bot.join("gitdir"),
        format!("{}\n", lab.owner_git.display()),
    )
    .expect("gitdir");
    assert_eq!(lab.tip("work").expect("tip").as_str(), own);
    let before = lab.snapshot();
    lab.import("work", false).expect("import");
    lab.assert_only_ref(&before, "work");
    assert_eq!(lab.imported("work").as_deref(), Some(own.as_str()));
    let naive = lab.naive(&["rev-parse", "refs/heads/work"], &[]);
    assert_eq!(
        String::from_utf8_lossy(&naive.stdout).trim(),
        main,
        "control: git follows commondir"
    );
}

/// Bytes zlib cannot shrink, so a byte flipped in the middle of the pack lands in this blob.
fn noise(len: usize) -> Vec<u8> {
    let mut state: u32 = 0x2545_f491;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

/// Flips the byte `from_end` bytes before the end of `path`.
fn damage_byte(path: &std::path::Path, from_end: usize) {
    let mut bytes = std::fs::read(path).expect("read");
    let at = bytes.len() - from_end;
    bytes[at] ^= 0xff;
    let mut permissions = std::fs::metadata(path).expect("meta").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o644);
    std::fs::set_permissions(path, permissions).expect("chmod");
    std::fs::write(path, bytes).expect("write");
}

#[test]
fn a_pack_with_a_bad_checksum() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("noise", &noise(20_000))]);
    lab.pack_bot();
    let pack = std::fs::read_dir(lab.bot.join("objects/pack"))
        .expect("packs")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "pack"))
        .expect("a pack");
    // Only the sum at the end is damaged, and the index's copy of it to match: every object in
    // the pack is whole.
    damage_byte(&pack, 1);
    damage_byte(&pack.with_extension("idx"), 21);
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    // Control: git reads a pack without checking its sum, so the damaged pack serves every
    // object, the noise blob too.
    let tree = format!("{commit}^{{tree}}");
    let blob = format!("{commit}:noise");
    for object in [commit.as_str(), tree.as_str(), blob.as_str()] {
        let shown = lab.naive(&["cat-file", "-p", object], &[]);
        assert!(shown.status.success(), "control: {object}");
    }
}

#[test]
fn a_loose_object_whose_name_is_not_its_id() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"good\n")]);
    let good = lab.bot_git(&["hash-object", "--stdin"], b"good\n");
    let evil = lab.blob(b"evil\n");
    let path = |id: &str| lab.bot.join("objects").join(&id[..2]).join(&id[2..]);
    std::fs::remove_file(path(&good)).expect("rm");
    std::fs::copy(path(&evil), path(&good)).expect("copy");
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    let shown = lab.naive(&["cat-file", "-p", &good], &[]);
    assert_eq!(shown.stdout, b"evil\n", "control: git trusts the name");
}

#[test]
fn a_fifo_where_a_ref_should_be() {
    use std::time::{Duration, Instant};
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    let fifo = lab.bot.join("refs/heads/work");
    std::fs::remove_file(&fifo).expect("rm");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o644),
        0,
    )
    .expect("mkfifo");
    let before = lab.snapshot();
    let started = Instant::now();
    assert!(matches!(lab.tip("work"), Err(Error::Refused(_))));
    assert!(started.elapsed() < Duration::from_secs(5));
    lab.assert_untouched(&before);
    // Control: a naive reader blocks until someone writes; here the test itself opens the other
    // end to let it go.
    let reader = std::thread::spawn({
        let fifo = fifo.clone();
        move || std::fs::read(fifo)
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !reader.is_finished(),
        "control: a naive read blocks on the bot's fifo"
    );
    drop(
        std::fs::OpenOptions::new()
            .write(true)
            .open(&fifo)
            .expect("writer"),
    );
    reader.join().expect("reader").expect("read");
}

/// `refs/heads` replaced by a symlink to a folder holding `work`, at `target` relative to `refs/`.
fn heads_through_a_symlink(lab: &Lab, target: &std::path::Path) -> String {
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let heads = lab.bot.join("refs/heads");
    let folder = lab.bot.join("refs").join(target);
    std::fs::create_dir_all(&folder).expect("mkdir");
    std::fs::rename(heads.join("work"), folder.join("work")).expect("move");
    std::fs::remove_dir_all(&heads).expect("rm");
    symlink(target, &heads).expect("symlink");
    commit
}

#[test]
fn a_symlink_at_a_folder_on_the_way_inside_the_bots_folder() {
    let lab = Lab::new();
    let commit = heads_through_a_symlink(&lab, std::path::Path::new("elsewhere"));
    let before = lab.snapshot();
    assert!(matches!(lab.tip("work"), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    let followed = lab.naive(&["rev-parse", "refs/heads/work"], &[]);
    assert_eq!(
        String::from_utf8_lossy(&followed.stdout).trim(),
        commit,
        "control"
    );
}

#[test]
fn a_symlink_at_a_folder_on_the_way_out_of_the_bots_folder() {
    // A path that climbs out, and an absolute one, which also crosses from the lab's mount to `/`.
    for absolute in [false, true] {
        let lab = Lab::new();
        let target = if absolute {
            lab.root.join("outside-refs")
        } else {
            std::path::PathBuf::from("../../outside-refs")
        };
        let commit = heads_through_a_symlink(&lab, &target);
        let before = lab.snapshot();
        assert!(
            matches!(lab.tip("work"), Err(Error::Refused(_))),
            "{target:?}"
        );
        lab.assert_untouched(&before);
        let followed = lab.naive(&["rev-parse", "refs/heads/work"], &[]);
        assert_eq!(
            String::from_utf8_lossy(&followed.stdout).trim(),
            commit,
            "control: {target:?}"
        );
    }
}

#[test]
fn a_fifo_the_bot_feeds_with_a_valid_ref() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let fifo = lab.bot.join("refs/heads/work");
    std::fs::remove_file(&fifo).expect("rm");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o644),
        0,
    )
    .expect("mkfifo");
    // Opened for reading and writing, the open does not wait for another end (Linux).
    let mut feeder = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .expect("feeder");
    std::io::Write::write_all(&mut feeder, format!("{commit}\n").as_bytes()).expect("feed");
    let before = lab.snapshot();
    assert!(matches!(lab.tip("work"), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    // Control: a naive reader gets the commit the bot fed it.
    let mut naive = std::fs::File::open(&fifo).expect("reader");
    let mut line = [0u8; 41];
    std::io::Read::read_exact(&mut naive, &mut line).expect("read");
    assert_eq!(&line[..40], commit.as_bytes(), "control");
}
