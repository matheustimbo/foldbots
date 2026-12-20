//! The node table's rules, without the daemon.

use std::ffi::OsStr;

use super::*;

fn key(ino: u64) -> Key {
    Key {
        side: Side::Project,
        dev: 1,
        ino,
    }
}

fn name(text: &str) -> Name {
    Name::new(OsStr::new(text)).unwrap()
}

fn path(text: &str) -> ProjectPath {
    ProjectPath::parse(OsStr::new(text)).unwrap()
}

fn table() -> Table {
    Table::new(
        key(100),
        false,
        Key {
            side: Side::BotGit,
            dev: 1,
            ino: 200,
        },
    )
}

fn mv(t: &mut Table, from: (NodeId, &Name), to: (NodeId, &Name), moved: Moved) {
    let plan = t.rename(from, to, moved).unwrap();
    t.renamed(plan);
}

fn paths(t: &Table, id: NodeId) -> Vec<ProjectPath> {
    let mut found = t.paths(id).unwrap();
    found.sort_by_key(|p| p.to_os_string());
    found
}

#[test]
fn a_folder_rename_moves_everything_below_it() {
    let mut t = table();
    let a = t
        .entered(ROOT, &name("a"), key(3), true, Some(false))
        .unwrap();
    let b = t.entered(a, &name("b"), key(4), true, Some(false)).unwrap();
    let f = t
        .entered(b, &name("f"), key(5), false, Some(false))
        .unwrap();
    mv(
        &mut t,
        (ROOT, &name("a")),
        (ROOT, &name("z")),
        Moved::Replace {
            source: Some(a),
            victim: None,
        },
    );
    assert_eq!(paths(&t, f), [path("z/b/f")]);
    assert_eq!(t.dir_path(b).unwrap(), path("z/b"));
}

/// M3: the kernel never sends these, but the daemon must not corrupt its paths if one came.
#[test]
fn a_rename_between_names_of_one_file_changes_nothing() {
    let mut t = table();
    let f = t
        .entered(ROOT, &name("a"), key(3), false, Some(false))
        .unwrap();
    assert_eq!(
        t.entered(ROOT, &name("b"), key(3), false, Some(false))
            .unwrap(),
        f
    );
    for (from, to) in [("a", "a"), ("a", "b"), ("b", "a")] {
        mv(&mut t, (ROOT, &name(from)), (ROOT, &name(to)), Moved::Same);
        assert_eq!(paths(&t, f), [path("a"), path("b")]);
    }
}

#[test]
fn an_exchange_swaps_two_names() {
    let mut t = table();
    let a = t
        .entered(ROOT, &name("a"), key(3), true, Some(false))
        .unwrap();
    let b = t
        .entered(ROOT, &name("b"), key(4), false, Some(false))
        .unwrap();
    let below = t
        .entered(a, &name("x"), key(5), false, Some(false))
        .unwrap();
    mv(
        &mut t,
        (ROOT, &name("a")),
        (ROOT, &name("b")),
        Moved::Exchange {
            source: Some(a),
            target: Some(b),
        },
    );
    assert_eq!(paths(&t, a), [path("b")]);
    assert_eq!(paths(&t, b), [path("a")]);
    assert_eq!(paths(&t, below), [path("b/x")]);
}

#[test]
fn the_last_unlink_keeps_where_the_node_was_and_frees_its_inode() {
    let mut t = table();
    let d = t
        .entered(ROOT, &name("d"), key(3), true, Some(false))
        .unwrap();
    let f = t
        .entered(d, &name("f"), key(4), false, Some(false))
        .unwrap();
    t.entered(ROOT, &name("g"), key(4), false, Some(false))
        .unwrap();
    t.unlinked(f, d, &name("f"));
    assert_eq!(paths(&t, f), [path("g")]);
    assert_eq!(t.find(key(4)), Some(f));
    t.unlinked(f, ROOT, &name("g"));
    assert!(!t.linked(f).unwrap());
    assert_eq!(paths(&t, f), [path("g")]);
    assert_eq!(t.find(key(4)), None);
    let again = t
        .entered(ROOT, &name("g"), key(4), false, Some(false))
        .unwrap();
    assert_ne!(again, f, "an inode reused on disk gets a new node");
}

#[test]
fn ids_are_never_given_out_twice() {
    let mut t = table();
    let a = t
        .entered(ROOT, &name("a"), key(3), false, Some(false))
        .unwrap();
    t.forget(a, 1);
    assert!(t.node(a).is_err());
    let b = t
        .entered(ROOT, &name("a"), key(3), false, Some(false))
        .unwrap();
    assert!(b > a);
    t.forget(ROOT, 10);
    assert!(t.node(ROOT).is_ok());
}

#[test]
fn a_root_never_appears_as_a_child() {
    let mut t = table();
    assert_eq!(
        t.entered(ROOT, &name("loop"), key(100), true, Some(false)),
        Err(Errno::IO)
    );
}

#[test]
fn links_per_node_are_capped() {
    let mut t = table();
    for i in 0..LINKS_PER_NODE {
        t.entered(ROOT, &name(&format!("l{i}")), key(3), false, Some(false))
            .unwrap();
    }
    let id = t.find(key(3)).unwrap();
    assert_eq!(t.room(ROOT, &name("over"), Some(key(3))), Err(Errno::MLINK));
    assert_eq!(t.room(ROOT, &name("l0"), Some(key(3))), Ok(()));
    assert_eq!(
        t.entered(ROOT, &name("over"), key(3), false, Some(false)),
        Err(Errno::MLINK)
    );
    assert_eq!(t.paths(id).unwrap().len(), LINKS_PER_NODE);
}

/// D2: a rename from a name the table did not record for a folder leaves it one link.
#[test]
fn a_folder_keeps_one_link_whatever_name_it_moved_from() {
    let mut t = table();
    let d = t
        .entered(ROOT, &name("d"), key(3), true, Some(false))
        .unwrap();
    let f = t
        .entered(d, &name("f"), key(4), false, Some(false))
        .unwrap();
    mv(
        &mut t,
        (ROOT, &name("D")),
        (ROOT, &name("e")),
        Moved::Replace {
            source: Some(d),
            victim: None,
        },
    );
    assert_eq!(t.dir_path(d).unwrap(), path("e"));
    assert_eq!(paths(&t, f), [path("e/f")]);
}

/// D2: a rename never records more links than the cap, even from a name the table did not
/// record: it fails before it acts.
#[test]
fn a_rename_keeps_the_link_cap() {
    let mut t = table();
    for i in 0..LINKS_PER_NODE {
        t.entered(ROOT, &name(&format!("l{i}")), key(3), false, Some(false))
            .unwrap();
    }
    let id = t.find(key(3)).unwrap();
    let over = Moved::Replace {
        source: Some(id),
        victim: None,
    };
    assert_eq!(
        t.rename((ROOT, &name("unknown")), (ROOT, &name("over")), over)
            .err(),
        Some(Errno::MLINK)
    );
    mv(&mut t, (ROOT, &name("l0")), (ROOT, &name("m0")), over);
    assert_eq!(t.paths(id).unwrap().len(), LINKS_PER_NODE);
}

#[test]
fn a_path_below_a_forgotten_folder_is_unknown() {
    let mut t = table();
    let d = t
        .entered(ROOT, &name("d"), key(3), true, Some(false))
        .unwrap();
    let f = t
        .entered(d, &name("f"), key(4), false, Some(false))
        .unwrap();
    t.forget(d, 1);
    assert!(t.paths(f).is_err(), "never judged against fewer paths");
}

#[test]
fn handles_are_capped() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    limit.current = limit.maximum;
    setrlimit(Resource::Nofile, limit).unwrap();
    let mut h = Handles::default();
    let fd = || rustix::fs::open("/", rustix::fs::OFlags::PATH, rustix::fs::Mode::empty());
    let mut ids = Vec::new();
    for _ in 0..FILE_HANDLES {
        ids.push(
            h.add(Handle::File {
                node: 3,
                fd: fd().unwrap(),
                writable: false,
            })
            .unwrap(),
        );
    }
    let over = h.add(Handle::File {
        node: 3,
        fd: fd().unwrap(),
        writable: false,
    });
    assert_eq!(over.err(), Some(Errno::NFILE));
    h.remove(ids[0]);
    h.remove(ids[0]);
    assert!(h.file_room().is_ok());
    assert_eq!(h.file(ids[1], Some(4)).err(), Some(Errno::BADF));
    assert!(h.file(ids[1], Some(3)).is_ok());
}

/// D6: the names of a node's links and the paths it keeps once unlinked stay within
/// [`NODE_PATH_BYTES`].
#[test]
fn a_node_keeps_so_many_bytes_of_names() {
    let mut t = table();
    let long = |i: usize| name(&format!("{i:0>200}"));
    let fit = crate::limits::NODE_PATH_BYTES / 200;
    for i in 0..fit {
        t.entered(ROOT, &long(i), key(3), false, Some(false))
            .unwrap();
    }
    assert_eq!(
        t.entered(ROOT, &long(fit), key(3), false, Some(false))
            .err(),
        Some(Errno::MLINK)
    );
    let id = t.find(key(3)).unwrap();
    let over = Moved::Replace {
        source: Some(id),
        victim: None,
    };
    let renamed = t.rename(
        (ROOT, &name("unknown")),
        (ROOT, &name(&"x".repeat(250))),
        over,
    );
    assert_eq!(renamed.err(), Some(Errno::MLINK));

    // Unlinked, a node keeps the one path it had, and none past `PATH_BYTES`: a change through
    // a handle then fails.
    let mut at = ROOT;
    for i in 0..crate::limits::NODE_PATH_BYTES / 200 + 1 {
        at = t
            .entered(at, &long(i), key(10 + i as u64), true, Some(false))
            .unwrap();
    }
    let f = t
        .entered(at, &name("f"), key(9), false, Some(false))
        .unwrap();
    t.unlinked(f, at, &name("f"));
    assert!(t.paths(f).is_err());
}

/// E7: a link's path is within the caps, as a folder's is: one name past a folder at the depth
/// or byte cap is too long.
#[test]
fn a_link_s_path_is_within_the_caps() {
    use crate::limits::{PATH_BYTES, PATH_DEPTH};
    let mut t = table();
    let mut at = ROOT;
    for ino in 0..PATH_DEPTH as u64 {
        at = t
            .entered(at, &name("d"), key(1000 + ino), true, Some(false))
            .unwrap();
    }
    assert_eq!(t.dir_path(at).unwrap().components().len(), PATH_DEPTH);
    let deep = t
        .entered(at, &name("f"), key(1), false, Some(false))
        .unwrap();
    assert_eq!(t.paths(deep), Err(Errno::NAMETOOLONG));

    // 16 folders of 255 bytes: 4096 bytes, each with its separator.
    let mut t = table();
    let mut at = ROOT;
    for ino in 0..16u64 {
        let long = name(&"x".repeat(255));
        at = t
            .entered(at, &long, key(2000 + ino), true, Some(false))
            .unwrap();
    }
    let bytes = t.dir_path(at).unwrap().to_os_string().len() + 1;
    assert_eq!(bytes, PATH_BYTES);
    let long = t
        .entered(at, &name("f"), key(2), false, Some(false))
        .unwrap();
    assert_eq!(t.paths(long), Err(Errno::NAMETOOLONG));
}
