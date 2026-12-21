//! The only guarantee, as a property: for generated configs, every key the config sets is listed
//! exactly once, and every hook file git would run. Random subsets of the table's keys with
//! random printable values are spread over the project's config, the global one, an include one
//! deep outside the project, one two deep inside it, and an inactive include; the hooks sit in
//! the default folder or a configured one. Git writes every file; the test reads nothing back
//! but the list.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::super::hooks::NAMES;
use super::super::keys::{Kind, examples};
use super::{Folder, Owner, What};

/// xorshift64*: a fixed sequence per seed, so a failure names its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self) -> bool {
        self.next() & 1 == 1
    }

    /// Six to sixteen printable characters, the first a letter or digit (a value that starts
    /// with `-` reads as an option to `git config`). None is empty or a boolean.
    fn value(&mut self) -> String {
        const FIRST: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let len = 6 + self.below(11);
        let mut out = String::new();
        out.push(char::from(FIRST[self.below(FIRST.len())]));
        for _ in 1..len {
            out.push(char::from(0x20 + self.below(0x5f) as u8));
        }
        out
    }
}

#[test]
fn every_set_key_and_hook_is_listed_exactly_once() {
    let keys: Vec<String> = examples()
        .into_iter()
        .filter(|(_, kind)| !matches!(kind, Kind::Include | Kind::Hooks))
        .map(|(key, _)| key)
        .collect();
    for seed in 1..=24u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let owner = Owner::new();
        let one_deep = owner.base.join("a.conf");
        let two_deep = owner.project.join("conf/b.conf");
        let inactive = owner.base.join("c.conf");
        std::fs::create_dir_all(two_deep.parent().unwrap()).unwrap();
        let global = owner.home.join(".gitconfig");
        let local = owner.project.join(".git/config");
        let set = |file: &PathBuf, key: &str, value: &str| {
            owner.git(&["config", "--file", file.to_str().unwrap(), key, value]);
        };
        // Relative, so git prints its origin as `.git/../../a.conf`, not as the launcher reads it.
        set(&local, "include.path", "../../a.conf");
        set(&one_deep, "include.path", "p/conf/b.conf");
        set(
            &local,
            "includeIf.onbranch:never.path",
            inactive.to_str().unwrap(),
        );
        let files = [&local, &global, &one_deep, &two_deep, &inactive];
        let mut expected: BTreeMap<String, usize> = BTreeMap::new();
        expected.insert("include.path".into(), 2);
        expected.insert("includeif.onbranch:never.path".into(), 1);
        for key in &keys {
            if rng.chance() {
                set(files[rng.below(files.len())], key, &rng.value());
                expected.insert(key.clone(), 1);
            }
        }
        let configured = rng.chance();
        let folder = match configured {
            true => {
                let folder = owner.base.join("hooks-c");
                std::fs::create_dir_all(&folder).unwrap();
                set(&local, "core.hooksPath", folder.to_str().unwrap());
                expected.insert("core.hookspath".into(), 1);
                folder
            }
            false => owner.project.join(".git/hooks"),
        };
        let mut hooks: Vec<&str> = NAMES.iter().copied().filter(|_| rng.chance()).collect();
        hooks.sort_unstable();
        for hook in &hooks {
            let path = folder.join(hook);
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let report = owner.find();
        let mut got: BTreeMap<String, usize> = BTreeMap::new();
        let mut got_hooks = Vec::new();
        for listed in &report.listed {
            match &listed.what {
                What::Config { key, .. } => *got.entry(key.to_ascii_lowercase()).or_default() += 1,
                What::Hook { hook, folder } => got_hooks.push((hook.clone(), *folder)),
            }
        }
        assert_eq!(got, expected, "seed {seed}: config keys");
        let kind = match configured {
            true => Folder::Configured,
            false => Folder::Default,
        };
        let want_hooks: Vec<(Option<String>, Folder)> = match (hooks.is_empty(), configured) {
            (true, true) => vec![(None, kind)],
            _ => hooks
                .iter()
                .map(|h| (Some((*h).to_owned()), kind))
                .collect(),
        };
        assert_eq!(got_hooks, want_hooks, "seed {seed}: hooks");
    }
}
