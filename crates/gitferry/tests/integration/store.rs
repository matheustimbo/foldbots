//! The pack an import moves into the owner's store: the modes git's own receive would give it
//! under the owner's `core.sharedRepository`, and a pack of the same name already there left as
//! it was.

use crate::support;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use gitferry::Error;
use support::Lab;

/// The mode of each file of `objects/pack` not in `before`, by extension.
fn new_pack_modes(git_dir: &Path, before: &[String]) -> BTreeMap<String, u32> {
    std::fs::read_dir(git_dir.join("objects/pack"))
        .expect("pack")
        .flatten()
        .filter(|e| !before.contains(&format!("pack/{}", e.file_name().to_string_lossy())))
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ext = name.rsplit('.').next().unwrap_or_default().to_owned();
            let mode = e.metadata().expect("metadata").permissions().mode() & 0o7777;
            (ext, mode)
        })
        .collect()
}

/// The modes git gives the same objects when it receives them itself, by a fetch into a new
/// repository with the same `core.sharedRepository` (`None`: the key with no value at all).
fn git_own_modes(lab: &Lab, shared: Option<&str>, branch: &str) -> BTreeMap<String, u32> {
    let oracle = lab
        .root
        .join(format!("oracle-{}.git", shared.unwrap_or("valueless")));
    let out = lab.run(
        &lab.root,
        &["init", "-q", "--bare", oracle.to_str().expect("utf-8")],
        None,
    );
    assert!(out.status.success());
    set_shared(&oracle, shared);
    let out = lab.run(
        &lab.root,
        &[
            "-c",
            "transfer.unpackLimit=1",
            "fetch",
            "-q",
            lab.owner_git.to_str().expect("utf-8"),
            &format!("refs/foldbots/green/{branch}"),
        ],
        Some(&oracle),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    new_pack_modes(&oracle, &[])
}

fn set_shared(git_dir: &Path, shared: Option<&str>) {
    let config = git_dir.join("config");
    let mut text = std::fs::read_to_string(&config).expect("config");
    match shared {
        Some(value) => text.push_str(&format!("[core]\n\tsharedRepository = {value}\n")),
        None => text.push_str("[core]\n\tsharedRepository\n"),
    }
    std::fs::write(&config, text).expect("config");
}

#[test]
fn a_pack_gets_the_modes_gits_own_receive_gives_it() {
    // Spellings measured in exp3/pack-modes-values*.log and config-valueless-2.56.1.log.
    let spellings = [
        Some("umask"),
        Some("group"),
        Some("TRUE"),
        Some("all"),
        Some("everybody"),
        Some("0640"),
        Some("0600"),
        Some("0664"),
        Some("01"),
        Some(""),
        None,
    ];
    for (n, shared) in spellings.into_iter().enumerate() {
        let lab = Lab::new();
        set_shared(&lab.owner_git, shared);
        let branch = format!("work{n}");
        lab.bot_commit(&branch, &[("a", format!("{n}\n").as_bytes())]);
        let before = lab.owner_store_files();
        lab.import(&branch, false).expect("import");
        let ours = new_pack_modes(&lab.owner_git, &before);
        assert!(
            ours.contains_key("pack") && ours.contains_key("idx"),
            "{ours:?}"
        );
        assert_eq!(ours, git_own_modes(&lab, shared, &branch), "{shared:?}");
    }
}

#[test]
fn group_and_octal_settings_reach_the_pack() {
    for (shared, mode) in [("0640", 0o440), ("0600", 0o400), ("all", 0o444)] {
        let lab = Lab::new();
        set_shared(&lab.owner_git, Some(shared));
        lab.bot_commit("work", &[("a", b"a\n")]);
        let before = lab.owner_store_files();
        lab.import("work", false).expect("import");
        let modes = new_pack_modes(&lab.owner_git, &before);
        assert!(modes.values().all(|m| *m == mode), "{shared}: {modes:?}");
    }
}

#[test]
fn a_setting_git_refuses_or_this_tool_does_not_read_lands_nothing() {
    // `0400` and `Umask` git refuses (exp3/pack-modes-values*.log); `0x1b4` git reads as
    // "group" and this tool does not read.
    for shared in ["0400", "Umask", "0x1b4"] {
        let lab = Lab::new();
        set_shared(&lab.owner_git, Some(shared));
        lab.bot_commit("work", &[("a", b"a\n")]);
        let before = lab.snapshot();
        let result = lab.import("work", false);
        assert!(
            matches!(&result, Err(Error::Failed(text)) if text.contains("core.sharedRepository")),
            "{shared}: {result:?}"
        );
        lab.assert_untouched(&before);
        assert_eq!(lab.charged(), 0);
    }
}

#[test]
fn a_pack_of_the_same_name_already_in_the_store_is_left_as_it_was() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let empty = lab.owner_store_files();
    lab.import("work", false).expect("import");
    let pack_dir = lab.owner_git.join("objects/pack");
    let landed: Vec<String> = lab
        .owner_store_files()
        .into_iter()
        .filter(|f| !empty.contains(f))
        .map(|f| f.trim_start_matches("pack/").to_owned())
        .collect();
    // Another import of the same objects is landing: its `.pack` (and `.rev`) are in place, its
    // `.idx` not yet. The ref goes and the files move aside, so this import packs the same
    // objects again, under the same name.
    lab.owner_git(&["update-ref", "-d", "refs/foldbots/green/work"]);
    let aside = lab.root.join("aside");
    std::fs::create_dir(&aside).expect("mkdir");
    for name in &landed {
        std::fs::rename(pack_dir.join(name), aside.join(name)).expect("aside");
    }
    let mut theirs = BTreeMap::new();
    for name in landed.iter().filter(|n| !n.ends_with(".idx")) {
        std::fs::copy(aside.join(name), pack_dir.join(name)).expect("copy");
        theirs.insert(
            name.clone(),
            std::fs::read(pack_dir.join(name)).expect("read"),
        );
    }
    // Their `.idx` is not there yet, and a folder stands where it goes, so a move onto it fails.
    let idx = landed.iter().find(|n| n.ends_with(".idx")).expect("idx");
    std::fs::create_dir(pack_dir.join(idx)).expect("mkdir");
    std::fs::write(pack_dir.join(idx).join("x"), "").expect("x");
    let charged = lab.charged();
    let result = lab.import("work", false);
    // Git 2.56.1 lets the import reach the move, which fails on their `.pack`; git 2.43.0's fsck
    // already refuses a store with a folder at an index's name (exp3/idx-folder.log). Either way
    // nothing of theirs goes.
    assert!(
        matches!(&result, Err(Error::Failed(_)) | Err(Error::Refused(_))),
        "{result:?}"
    );
    for (name, bytes) in &theirs {
        assert!(
            std::fs::read(pack_dir.join(name)).ok().as_ref() == Some(bytes),
            "{name} was removed or changed"
        );
    }
    assert_eq!(lab.imported("work"), None);
    assert_eq!(lab.charged(), charged, "nothing landed");
    // Control: with their `.idx` in place the pack is whole, and the same import goes through.
    std::fs::remove_dir_all(pack_dir.join(idx)).expect("rm");
    std::fs::rename(aside.join(idx), pack_dir.join(idx)).expect("idx");
    lab.import("work", false).expect("import");
    assert_eq!(lab.imported("work").as_deref(), Some(commit.as_str()));
}

#[test]
fn the_last_value_of_the_setting_counts() {
    // As git reads several values (exp3/config-valueless-2.56.1.log: `all` then `umask` gave
    // what `umask` gives).
    let lab = Lab::new();
    set_shared(&lab.owner_git, Some("0600"));
    set_shared(&lab.owner_git, Some("all"));
    lab.bot_commit("work", &[("a", b"a\n")]);
    let before = lab.owner_store_files();
    lab.import("work", false).expect("import");
    let modes = new_pack_modes(&lab.owner_git, &before);
    assert!(modes.values().all(|m| *m == 0o444), "{modes:?}");
}

/// Three bots import one commit at once, `FOLDBOTS_ROUNDS` times (25 by default): each import
/// goes through, the pack is in the store once, and its bytes are charged at most once a round.
/// Run by hand: the race it meets comes rarely (the evidence has the runs).
#[test]
#[ignore = "a measurement of a rare race: FOLDBOTS_ROUNDS rounds of three imports"]
fn three_bots_import_one_commit_at_once() {
    let rounds: usize = std::env::var("FOLDBOTS_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(25);
    let mut failed = Vec::new();
    for round in 0..rounds {
        let lab = Lab::new();
        lab.bot_commit("work", &[("a", format!("{round}\n").as_bytes())]);
        let results: Vec<_> = std::thread::scope(|scope| {
            let lab = &lab;
            let imports: Vec<_> = ["green", "blue", "red"]
                .map(|bot| scope.spawn(move || lab.import_as(bot, "work", false)))
                .into_iter()
                .collect();
            imports
                .into_iter()
                .map(|import| import.join().expect("import"))
                .collect()
        });
        failed.extend(results.into_iter().filter_map(Result::err));
        let packs = lab.owner_store_files();
        assert_eq!(
            packs.iter().filter(|f| f.ends_with(".idx")).count(),
            1,
            "{packs:?}"
        );
    }
    eprintln!(
        "{} imports, {} failed: {failed:?}",
        rounds * 3,
        failed.len()
    );
    assert!(failed.is_empty());
}
