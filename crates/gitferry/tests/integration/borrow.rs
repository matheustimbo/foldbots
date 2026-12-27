//! What an import may rest on: history the owner's branches reach and history in the bot's own
//! namespace. An object reachable only from a stash, a tag, or another bot's namespace is not
//! there for the bot: it must bring it.

use crate::support;

use std::time::Instant;

use gitferry::Error;
use support::Lab;

/// Removes every object from the bot's directory, as if it never held any.
fn forget_bot_objects(lab: &Lab) {
    let objects = lab.bot.join("objects");
    for entry in std::fs::read_dir(&objects).expect("objects").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.len() == 2 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
            std::fs::remove_dir_all(entry.path()).expect("rm");
        }
    }
    for entry in std::fs::read_dir(objects.join("pack"))
        .expect("pack")
        .flatten()
    {
        std::fs::remove_file(entry.path()).expect("rm");
    }
}

/// Writes `content` as a blob into the bot's own directory, whether or not the owner holds it.
fn bring(lab: &Lab, content: &[u8]) -> String {
    let file = lab.root.join("brought");
    std::fs::write(&file, content).expect("write");
    lab.unstore();
    let output = lab.run(
        &lab.root,
        &["hash-object", "-w", file.to_str().expect("utf-8")],
        Some(&lab.bot),
    );
    lab.store();
    assert!(output.status.success(), "hash-object");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn refused(result: Result<broker::Imported, Error>) {
    assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
}

#[test]
fn the_owners_stash_is_not_there_for_the_bot() {
    let lab = Lab::new();
    std::fs::write(lab.owner.join("README"), "work the owner set aside\n").expect("write");
    lab.owner_git(&["stash", "-q"]);
    let stash = lab.owner_git(&["rev-parse", "refs/stash"]);
    lab.set_branch("work", &stash);
    refused(lab.import("work", false));
    assert_eq!(lab.imported("work"), None);
    // Control: once one of the owner's branches reaches the commit, the same import goes.
    lab.owner_git(&["update-ref", "refs/heads/kept", &stash]);
    lab.import("work", false).expect("import");
}

#[test]
fn a_blob_only_a_tag_reaches_is_not_there_for_the_bot() {
    let lab = Lab::new();
    std::fs::write(lab.owner.join("secret"), "the owner's tagged secret\n").expect("write");
    let secret = lab.owner_git(&["hash-object", "-w", "secret"]);
    std::fs::remove_file(lab.owner.join("secret")).expect("rm");
    lab.owner_git(&["tag", "only-the-blob", &secret]);
    // The bot names the blob, which its own directory does not hold.
    lab.bot_commit_plus("work", "100644", "blob", &secret, "found");
    refused(lab.import("work", false));
    assert_eq!(lab.imported("work"), None);
    // Control: a bot that holds the blob itself brings it.
    assert_eq!(bring(&lab, b"the owner's tagged secret\n"), secret);
    lab.import("work", false).expect("import");
}

#[test]
fn another_bots_commit_is_not_there_for_the_bot() {
    let lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"blue's work\n")]);
    lab.import_as("blue", "work", false).expect("blue imports");
    forget_bot_objects(&lab);
    lab.set_branch("taken", &commit);
    refused(lab.import("taken", false));
    assert_eq!(lab.imported("taken"), None);
    // Control: the commit is in blue's own namespace, so blue may rest on it.
    lab.import_as("blue", "taken", false)
        .expect("blue imports again");
}

#[test]
fn another_bots_blob_is_not_there_for_the_bot() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"blue's blob\n")]);
    lab.import_as("blue", "work", false).expect("blue imports");
    let blob = lab.owner_git(&["rev-parse", "refs/foldbots/blue/work:a"]);
    forget_bot_objects(&lab);
    lab.bot_commit_plus("copied", "100644", "blob", &blob, "copied");
    refused(lab.import("copied", false));
    assert_eq!(lab.imported("copied"), None);
    // Control: a bot that holds the blob itself brings it.
    assert_eq!(bring(&lab, b"blue's blob\n"), blob);
    lab.import("copied", false).expect("import");
}

#[test]
fn a_commit_only_a_remote_tracking_ref_or_a_note_reaches_is_not_there_for_the_bot() {
    let lab = Lab::new();
    let main = lab.owner_git(&["rev-parse", "main"]);
    let fetched = lab.owner_git(&["commit-tree", "-m", "fetched", "main^{tree}", "-p", &main]);
    lab.owner_git(&["update-ref", "refs/remotes/origin/other", &fetched]);
    lab.set_branch("work", &fetched);
    refused(lab.import("work", false));
    let noted = lab.owner_git(&["commit-tree", "-m", "noted", "main^{tree}", "-p", &main]);
    lab.owner_git(&["update-ref", "refs/notes/commits", &noted]);
    lab.set_branch("work", &noted);
    refused(lab.import("work", false));
    assert_eq!(lab.imported("work"), None);
}

/// The cost of the base on an owner with many branches: the import's time with 0, 10,000 and
/// 100,000 branches, each on a commit of its own (made by `git fast-import`), so each is one line
/// of the base. A measurement for the evidence, run by hand:
/// `cargo test --release -p gitferry --test integration borrow:: -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand for the evidence"]
fn the_cost_of_many_branches() {
    let lab = Lab::new();
    let main = lab.owner_git(&["rev-parse", "main"]);
    let mut made = 0;
    for count in [0usize, 10_000, 100_000] {
        let mut stream = String::new();
        for n in made..count {
            let message = format!("{n}\n");
            stream.push_str(&format!(
                "commit refs/heads/many/{n}\ncommitter lab <lab@example.invalid> 1700000000 +0000\ndata {}\n{message}from {main}\n\n",
                message.len()
            ));
        }
        made = count;
        let file = lab.root.join("stream");
        std::fs::write(&file, stream).expect("write");
        let status = std::process::Command::new(&lab.git)
            .args(["fast-import", "--quiet"])
            .current_dir(&lab.owner)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("HOME", lab.root.join("home"))
            .stdin(std::fs::File::open(&file).expect("open"))
            .status()
            .expect("fast-import");
        assert!(status.success());
        let tips = lab.owner_git(&["for-each-ref", "--format=%(objectname)", "refs/heads/"]);
        let distinct: std::collections::BTreeSet<&str> = tips.lines().collect();
        assert_eq!(distinct.len(), count + 1);
        let branch = format!("b{count}");
        lab.bot_commit(&branch, &[("a", format!("{count}\n").as_bytes())]);
        let started = Instant::now();
        lab.import(&branch, false).expect("import");
        println!("{count} branches: import took {:?}", started.elapsed());
    }
}
