//! The lab's naive baseline, where each hostile case's control runs, and the verdicts taken from
//! outside.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

use super::{Lab, changes};

impl Lab {
    /// The naive baseline: git run with the bot's git directory as its repository, its `HEAD`
    /// put back, as a careless import tool would.
    pub fn naive(&self, args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
        self.unstore();
        let output = self.run_env(&self.root, args, Some(&self.bot), env);
        self.store();
        output
    }

    /// The defence off: the bot's commit taken into a copy of the owner's store with no check,
    /// as `git index-pack` without `--strict` and `git update-ref` do. Whether it landed.
    pub fn naive_import(&self, commit: &str) -> bool {
        let main = self.owner_git(&["rev-parse", "main"]);
        let pack = self.root.join("naive.pack");
        self.unstore();
        let output = Command::new(&self.git)
            .args(["pack-objects", "--revs", "--stdout", "-q"])
            .stderr(Stdio::null())
            .env_clear()
            .env("GIT_DIR", &self.bot)
            .env(
                "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                self.owner_git.join("objects"),
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write;
                child
                    .stdin
                    .take()
                    .expect("stdin")
                    .write_all(format!("{commit}\n^{main}\n").as_bytes())?;
                child.wait_with_output()
            })
            .expect("pack-objects");
        self.store();
        if !output.status.success() {
            return false;
        }
        std::fs::write(&pack, &output.stdout).expect("pack");
        let naive = self.root.join("naive.git");
        let _ = std::fs::remove_dir_all(&naive);
        Self::ok(
            self.run(&self.root, &["init", "-q", "--bare", "naive.git"], None),
            "init",
        );
        std::fs::write(
            naive.join("objects/info/alternates"),
            format!("{}\n", self.owner_git.join("objects").display()),
        )
        .expect("alternates");
        let indexed = Command::new(&self.git)
            .args(["index-pack", "--stdin"])
            .env_clear()
            .env("GIT_DIR", &naive)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(std::fs::File::open(&pack).expect("pack"))
            .output()
            .expect("index-pack");
        indexed.status.success()
            && self
                .run(
                    &self.root,
                    &["update-ref", "refs/heads/landed", commit],
                    Some(&naive),
                )
                .status
                .success()
    }

    /// Makes the tool run git through a shell script that runs `body` first, with `$@` git's
    /// arguments, then the lab's git.
    pub fn wrap_git(&mut self, body: &str) {
        let script = self.root.join("bin/wrapped-git");
        std::fs::write(
            &script,
            format!("#!/bin/sh\n{body}\nexec '{}' \"$@\"\n", self.git.display()),
        )
        .expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        self.tool_git = script;
    }

    /// The files in the owner's `objects/pack`, and any other entry of `objects` but the object
    /// folders git makes.
    pub fn owner_store_files(&self) -> Vec<String> {
        let objects = self.owner_git.join("objects");
        let mut found: Vec<String> = std::fs::read_dir(objects.join("pack"))
            .expect("pack")
            .flatten()
            .map(|e| format!("pack/{}", e.file_name().to_string_lossy()))
            .collect();
        found.extend(
            std::fs::read_dir(&objects)
                .expect("objects")
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    !(name.len() == 2 && name.bytes().all(|b| b.is_ascii_hexdigit()))
                        && name != "pack"
                        && name != "info"
                }),
        );
        found.sort();
        found
    }

    /// Every lock file under the owner's `.git`.
    pub fn owner_locks(&self) -> Vec<String> {
        self.snapshot()
            .into_keys()
            .filter(|path| path.ends_with(".lock"))
            .collect()
    }

    /// The owner's `main` tree with one more entry.
    pub fn tree_plus(&self, mode: &str, kind: &str, id: &str, name: &str) -> String {
        let listing = self.owner_git(&["ls-tree", "main"]);
        let mut entries: Vec<(String, String, String, String)> = listing
            .lines()
            .map(|line| {
                let (meta, name) = line.split_once('\t').expect("entry");
                let mut parts = meta.split(' ');
                (
                    parts.next().expect("mode").to_owned(),
                    parts.next().expect("type").to_owned(),
                    parts.next().expect("id").to_owned(),
                    name.to_owned(),
                )
            })
            .collect();
        entries.push((mode.into(), kind.into(), id.into(), name.into()));
        let borrowed: Vec<(&str, &str, &str, &str)> = entries
            .iter()
            .map(|(m, k, i, n)| (m.as_str(), k.as_str(), i.as_str(), n.as_str()))
            .collect();
        self.tree(&borrowed)
    }

    /// A bot commit on `branch` whose tree is the owner's plus one entry.
    pub fn bot_commit_plus(
        &self,
        branch: &str,
        mode: &str,
        kind: &str,
        id: &str,
        name: &str,
    ) -> String {
        let tree = self.tree_plus(mode, kind, id, name);
        let main = self.owner_git(&["rev-parse", "main"]);
        let commit = self.commit(&tree, &[&main], "hostile");
        self.set_branch(branch, &commit);
        commit
    }

    /// Asserts that no program of the bot's ran and nothing of the owner's changed.
    pub fn assert_untouched(&self, before: &BTreeMap<String, Vec<u8>>) {
        assert!(!self.canary_fired(), "a program of the bot's ran");
        assert_eq!(changes(before, &self.snapshot()), Vec::<String>::new());
        assert!(self.work_is_empty(), "the tool left its scratch behind");
    }

    /// Asserts that no program of the bot's ran and only the bot's namespaced ref for `branch`
    /// was added to the owner's folder.
    pub fn assert_only_ref(&self, before: &BTreeMap<String, Vec<u8>>, branch: &str) {
        assert!(!self.canary_fired(), "a program of the bot's ran");
        let changed = changes(before, &self.snapshot());
        let mut allowed = vec![
            ".git/refs/foldbots/".to_owned(),
            ".git/refs/foldbots/green/".to_owned(),
        ];
        let mut path = String::from(".git/refs/foldbots/green");
        for part in branch.split('/') {
            path.push('/');
            path.push_str(part);
            allowed.push(format!("{path}/"));
        }
        allowed.push(path);
        assert!(changed.iter().all(|c| allowed.contains(c)), "{changed:?}");
        assert!(self.work_is_empty(), "the tool left its scratch behind");
    }
}
