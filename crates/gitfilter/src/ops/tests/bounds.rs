//! D6: over a cap, the one request fails and nothing else changes.

use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::limits::{LINKS_PER_NODE, PATH_DEPTH};

/// Past the node cap a file the daemon holds no node for is neither found nor made; one it holds
/// is found again, and a forgotten node makes room.
#[test]
fn past_the_node_cap_a_new_file_is_neither_found_nor_made() {
    let lab = Lab::new();
    fs::write(lab.project().join("a"), "a\n").unwrap();
    fs::write(lab.project().join("b"), "b\n").unwrap();
    let a = lab.look(ROOT, "a").unwrap();
    lab.filter.state().unwrap().table.leave_room(0);
    assert_eq!(lab.look(ROOT, "a"), Ok(a));
    assert_eq!(lab.look(ROOT, "b").err(), Some(Errno::NFILE));
    assert_eq!(lab.create(ROOT, "c").err(), Some(Errno::NFILE));
    let made = [
        lab.filter.mkdir(ROOT, OsStr::new("d"), 0o755).err(),
        lab.filter
            .symlink(ROOT, OsStr::new("s"), Path::new("a"))
            .err(),
    ];
    assert_eq!(made, [Some(Errno::NFILE); 2]);
    for left in ["c", "d", "s"] {
        assert!(
            fs::symlink_metadata(lab.project().join(left)).is_err(),
            "{left}"
        );
    }
    lab.filter.forget(a, 2);
    assert!(lab.look(ROOT, "b").is_ok());
}

/// A create with `O_TRUNC` that the link cap refuses leaves the file's contents.
#[test]
fn a_truncating_create_over_a_cap_leaves_the_file() {
    let lab = Lab::new();
    let f = lab.project().join("f");
    fs::write(&f, "keep\n").unwrap();
    for i in 0..LINKS_PER_NODE {
        let link = format!("l{i}");
        fs::hard_link(&f, lab.project().join(&link)).unwrap();
        lab.look(ROOT, &link).unwrap();
    }
    let flags = (OFlags::RDWR | OFlags::TRUNC).bits() as i32;
    let created = lab.filter.create(ROOT, OsStr::new("f"), 0o666, flags);
    assert_eq!(created.err(), Some(Errno::MLINK));
    assert_eq!(fs::read_to_string(&f).unwrap(), "keep\n");
}

/// A path deeper than [`PATH_DEPTH`] folders is neither made, looked up nor judged; a folder
/// being moved with entries deeper than that below it answers `EXDEV`.
#[test]
fn a_path_deeper_than_the_cap_is_refused() {
    let lab = Lab::new();
    let mut at = ROOT;
    for _ in 0..PATH_DEPTH {
        at = lab.filter.mkdir(at, OsStr::new("d"), 0o755).unwrap().node;
    }
    assert_eq!(
        lab.filter.mkdir(at, OsStr::new("d"), 0o755).err(),
        Some(Errno::NAMETOOLONG)
    );
    assert_eq!(lab.create(at, "f").err(), Some(Errno::NAMETOOLONG));
    assert_eq!(lab.look(at, "x").err(), Some(Errno::NAMETOOLONG));

    // And none longer than `PATH_BYTES`: 20 folders of 200 bytes each, then a name of 200.
    let mut at = ROOT;
    for i in 0..20 {
        let name = format!("{i:0>199}");
        at = lab.filter.mkdir(at, OsStr::new(&name), 0o755).unwrap().node;
    }
    let long = "y".repeat(200);
    assert_eq!(lab.create(at, &long).err(), Some(Errno::NAMETOOLONG));
    assert_eq!(lab.look(at, &long).err(), Some(Errno::NAMETOOLONG));

    let mut deep = lab.project().join("a");
    for _ in 0..PATH_DEPTH + 8 {
        deep.push("e");
    }
    fs::create_dir_all(&deep).unwrap();
    let renamed = lab
        .filter
        .rename(ROOT, OsStr::new("a"), ROOT, OsStr::new("b"), false, false);
    assert_eq!(renamed, Err(Errno::XDEV));
    assert!(lab.project().join("a").exists());
}

/// A read-only open of a FIFO the owner left is refused before the real file is opened: a writer
/// the owner has waiting on it stays waiting.
#[test]
fn a_fifo_is_not_opened_to_be_refused() {
    let lab = Lab::new();
    let fifo = lab.project().join("pipe");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let (opened, waiting) = mpsc::channel();
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let file = fs::OpenOptions::new().write(true).open(&fifo);
            opened.send(()).unwrap();
            file
        })
    };
    // The writer blocks in its open until a reader comes.
    std::thread::sleep(Duration::from_millis(200));
    let node = lab.look(ROOT, "pipe").unwrap();
    assert_eq!(
        lab.filter.open(node, OFlags::RDONLY.bits() as i32).err(),
        Some(Errno::INVAL)
    );
    let let_through = waiting.recv_timeout(Duration::from_millis(300)).is_ok();
    let _reader = fs::OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open(&fifo)
        .unwrap();
    writer.join().unwrap().unwrap();
    assert!(!let_through, "the owner's writer was let through");
}
