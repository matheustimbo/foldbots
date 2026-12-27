//! Bounds on memory, depth, time, size, count and bytes: a pack whose one delta grows to a
//! gibibyte, a tree nested past the bound on depth, an import past its deadline, a blob past the
//! bound on size, too many objects loose or packed, too many bytes in one object or in many. Each
//! control shows what git does with the same input when nothing bounds it, or the import going
//! through once the bound is raised.

use crate::support;

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use gitferry::Error;
use sha1::{Digest, Sha1};
use support::Lab;

const BASE: usize = 64 * 1024;
const GROWN: usize = 1024 * 1024 * 1024;

/// `bytes` as a zlib stream of stored blocks, which needs no compressor.
fn stored_zlib(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = bytes.chunks(0xffff).collect();
    for (n, chunk) in chunks.iter().enumerate() {
        out.push(u8::from(n + 1 == chunks.len()));
        let len = u16::try_from(chunk.len()).expect("chunk");
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

fn object_header(kind: u8, mut size: usize) -> Vec<u8> {
    let mut out = vec![(kind << 4) | (size & 0x0f) as u8];
    size >>= 4;
    while size > 0 {
        *out.last_mut().expect("byte") |= 0x80;
        out.push((size & 0x7f) as u8);
        size >>= 7;
    }
    out
}

fn varint(mut value: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

/// How far back an `OFS_DELTA`'s base is, in the pack's own encoding (`git help format-pack`).
fn base_offset(mut distance: usize) -> Vec<u8> {
    let mut out = vec![(distance & 0x7f) as u8];
    distance >>= 7;
    while distance > 0 {
        distance -= 1;
        out.insert(0, 0x80 | (distance & 0x7f) as u8);
        distance >>= 7;
    }
    out
}

/// A pack of two objects: a blob of 64 KiB of zeros, and a delta on it that copies the whole blob
/// again and again, one byte per copy, until it is a gibibyte. About 80 KiB on the wire.
fn delta_bomb() -> Vec<u8> {
    let mut pack = b"PACK".to_vec();
    pack.extend_from_slice(&2u32.to_be_bytes());
    pack.extend_from_slice(&2u32.to_be_bytes());
    let base_at = pack.len();
    pack.extend(object_header(3, BASE));
    pack.extend(stored_zlib(&vec![0; BASE]));
    let mut delta = varint(BASE);
    delta.extend(varint(GROWN));
    // 0x80 alone: copy from offset 0 a size of 0, which means 0x10000.
    delta.extend(std::iter::repeat_n(0x80u8, GROWN / BASE));
    let delta_at = pack.len();
    pack.extend(object_header(6, delta.len()));
    pack.extend(base_offset(delta_at - base_at));
    pack.extend(stored_zlib(&delta));
    let sum = Sha1::digest(&pack);
    pack.extend_from_slice(&sum);
    pack
}

#[test]
fn a_delta_that_grows_to_a_gibibyte() {
    let mut lab = Lab::new();
    let commit = lab.bot_commit("work", &[("a", b"a\n")]);
    let pack = delta_bomb();
    let dir = lab.bot.join("objects/pack");
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join(format!("pack-{}.pack", "a".repeat(40))), &pack).expect("pack");
    lab.limits.memory = 256 * 1024 * 1024;
    let before = lab.snapshot();
    assert_eq!(
        lab.import("work", false),
        Err(Error::Refused("a pack git does not take"))
    );
    lab.assert_untouched(&before);
    assert!(!lab.owner_has(&commit));
    // Control: git with no bound on memory builds the gibibyte from the 80 KiB pack.
    let naive = lab.root.join("naive.git");
    lab.run(&lab.root, &["init", "-q", "--bare", "naive.git"], None);
    let indexed = Command::new(&lab.git)
        .args(["index-pack", "--stdin", "--threads=1"])
        .env_clear()
        .env("GIT_DIR", &naive)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            child.stdin.take().expect("stdin").write_all(&pack)?;
            child.wait_with_output()
        })
        .expect("index-pack");
    assert!(indexed.status.success(), "control: git takes the bomb");
    let listed = lab.run(
        &lab.root,
        &[
            "cat-file",
            "--batch-all-objects",
            "--batch-check=%(objectsize)",
        ],
        Some(&naive),
    );
    let sizes = String::from_utf8_lossy(&listed.stdout).into_owned();
    assert!(sizes.lines().any(|s| s == GROWN.to_string()), "{sizes}");
}

#[test]
fn a_tree_nested_past_the_bound_on_depth() {
    let lab = Lab::new();
    let mut tree = lab.tree(&[("100644", "blob", &lab.blob(b"deep\n"), "f")]);
    for _ in 0..300 {
        tree = lab.tree(&[("040000", "tree", &tree, "d")]);
    }
    let commit = lab.bot_commit_plus("work", "040000", "tree", &tree, "deep");
    let before = lab.snapshot();
    assert_eq!(
        lab.import("work", false),
        Err(Error::Refused(
            "the commit's history does not reach the owner's, or nests past the bound on depth"
        ))
    );
    lab.assert_untouched(&before);
    assert!(
        lab.naive_import(&commit),
        "control: git's own bound on depth is 2048"
    );
}

#[test]
fn an_import_past_its_deadline() {
    let mut lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    lab.limits.import_time = Duration::from_millis(1);
    let before = lab.snapshot();
    assert_eq!(lab.import("work", false), Err(Error::Deadline));
    lab.assert_untouched(&before);
    lab.limits.import_time = Duration::from_secs(60);
    lab.import("work", false)
        .expect("control: in time it goes through");
}

#[test]
fn a_blob_past_the_bound_on_size() {
    let mut lab = Lab::new();
    let big = vec![b'x'; 2 * 1024 * 1024];
    lab.bot_commit("work", &[("big", &big)]);
    lab.limits.object_bytes = 1024 * 1024;
    let before = lab.snapshot();
    assert_eq!(
        lab.import("work", false),
        Err(Error::Refused("an object past the bound on size"))
    );
    lab.assert_untouched(&before);
    lab.limits.object_bytes = 4 * 1024 * 1024;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

#[test]
fn too_many_objects() {
    let mut lab = Lab::new();
    let files: Vec<(String, Vec<u8>)> = (0..12)
        .map(|n| (format!("f{n}"), format!("{n}\n").into_bytes()))
        .collect();
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_slice()))
        .collect();
    lab.bot_commit("work", &borrowed);
    lab.limits.objects = 10;
    let before = lab.snapshot();
    assert!(matches!(
        lab.import("work", false),
        Err(Error::Refused("too many objects"))
    ));
    lab.assert_untouched(&before);
    lab.limits.objects = 100;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

#[test]
fn objects_past_the_bound_on_bytes() {
    let mut lab = Lab::new();
    let big: Vec<u8> = (0..300_000u32).flat_map(|n| n.to_le_bytes()).collect();
    lab.bot_commit("work", &[("noise", &big)]);
    lab.limits.total_bytes = 64 * 1024;
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
    lab.limits.total_bytes = 16 * 1024 * 1024;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

/// `len` bytes zlib cannot shrink, different for each `seed`.
fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut state = seed | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

#[test]
fn too_many_objects_in_a_pack() {
    let mut lab = Lab::new();
    let files: Vec<(String, Vec<u8>)> = (0..12)
        .map(|n| (format!("f{n}"), format!("{n}\n").into_bytes()))
        .collect();
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_slice()))
        .collect();
    lab.bot_commit("work", &borrowed);
    lab.pack_bot();
    lab.limits.objects = 10;
    let before = lab.snapshot();
    assert_eq!(
        lab.import("work", false),
        Err(Error::Refused("too many objects"))
    );
    lab.assert_untouched(&before);
    lab.limits.objects = 100;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

#[test]
fn loose_objects_each_small_and_too_many_bytes_together() {
    let mut lab = Lab::new();
    let files: Vec<(String, Vec<u8>)> = (0..12u32)
        .map(|n| (format!("f{n}"), noise(n + 7, 2000)))
        .collect();
    let borrowed: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_slice()))
        .collect();
    lab.bot_commit("work", &borrowed);
    lab.limits.total_bytes = 8 * 1024;
    let before = lab.snapshot();
    assert_eq!(
        lab.import("work", false),
        Err(Error::Refused(
            "the bot's objects are past the bound on bytes"
        ))
    );
    lab.assert_untouched(&before);
    lab.limits.total_bytes = 1024 * 1024;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

#[test]
fn too_many_packs() {
    let mut lab = Lab::new();
    lab.bot_commit("one", &[("a", b"1\n")]);
    lab.bot_git(&["repack", "-d", "-l", "-q"], b"");
    lab.bot_commit("work", &[("a", b"2\n")]);
    lab.bot_git(&["repack", "-d", "-l", "-q"], b"");
    lab.limits.packs = 1;
    let before = lab.snapshot();
    assert!(matches!(
        lab.import("work", false),
        Err(Error::Refused("too many packs"))
    ));
    lab.assert_untouched(&before);
    lab.limits.packs = 2;
    lab.import("work", false)
        .expect("control: within the bound it goes through");
}

#[test]
fn too_many_other_entries_beside_the_packs() {
    let lab = Lab::new();
    lab.bot_commit("work", &[("a", b"a\n")]);
    lab.pack_bot();
    let packs = lab.bot.join("objects/pack");
    // The pack's `.idx` (and `.rev`) are other entries already.
    let present = std::fs::read_dir(&packs)
        .expect("packs")
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().ends_with(".pack"))
        .count();
    for n in present..gitferry::limits::OTHER_ENTRIES {
        std::fs::write(packs.join(format!("tmp_{n}")), b"").expect("write");
    }
    lab.import("work", false)
        .expect("control: up to the bound, other entries are passed over");
    lab.owner_git(&["update-ref", "-d", "refs/foldbots/green/work"]);
    std::fs::write(packs.join("tmp_one_more"), b"").expect("write");
    let before = lab.snapshot();
    assert!(matches!(lab.import("work", false), Err(Error::Refused(_))));
    lab.assert_untouched(&before);
}
