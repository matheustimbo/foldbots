//! What `read` leaves in this process's memory. One test, in a binary of its own: another's
//! allocations would write over what is looked for.
//!
//! It proves that the buffer the file is read into is overwritten. It also finds a copy of the
//! refresh token alone that is freed as it is, while nothing else has taken its block: glibc writes
//! over the first 16 bytes of a freed block, so only what comes after them is looked for. It cannot
//! find a copy whose block was used again before the look.

#![cfg(target_os = "linux")]

use std::fs;
use std::hint::black_box;
use std::io::Read;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::process::Command;

const ACCESS: &str = "sk-ant-oat01-MADE-UP-ACCESS";

/// A made-up refresh token as `tr` turns it into the real one, which this program never writes.
const MASKED: &[u8] = b"znqrhcersfrugbxragungbapvafurzrzbel";

/// How much of a freed block glibc writes over at once.
const LOST: usize = 16;

/// The size of the buffer [`claude_login::read`] reads into.
const BUFFER: usize = 64 * 1024 + 1;

fn masked(byte: u8) -> u8 {
    match byte {
        b'a'..=b'z' => (byte - b'a' + 13) % 26 + b'a',
        other => other,
    }
}

/// Whether what this process can write in memory holds the token behind [`MASKED`], but for its
/// first [`LOST`] bytes. It allocates
/// nothing, so it writes over nothing that was just freed.
fn in_memory() -> bool {
    const PIECE: usize = 64 * 1024;
    let (mut list, mut length) = ([0; PIECE], 0);
    let mut maps = fs::File::open("/proc/self/maps").expect("maps");
    while let read @ 1.. = maps.read(&mut list[length..]).expect("maps") {
        length += read;
    }
    assert!(length < PIECE, "more mappings than there is room for");
    let maps = std::str::from_utf8(&list[..length]).expect("maps");
    let memory = fs::File::open("/proc/self/mem").expect("memory");
    let mut piece = [0; PIECE];
    maps.lines().filter(|l| l.contains(" rw-p ")).any(|line| {
        let range = line.split(' ').next().and_then(|r| r.split_once('-'));
        let (start, end) = range.expect("a range");
        let at = |hex| u64::from_str_radix(hex, 16).expect("an address");
        (at(start)..at(end)).step_by(PIECE).any(|from| {
            // A thread's guard page reads as an error.
            let read = memory.read_at(&mut piece, from).unwrap_or(0);
            piece[..read]
                .windows(MASKED.len() - LOST)
                .any(|w| w.iter().zip(&MASKED[LOST..]).all(|(b, m)| masked(*b) == *m))
        })
    })
}

/// The control reads the same file into a buffer of the same size and drops it as it is. With
/// `MALLOC_PERTURB_` set glibc fills what is freed, and the control finds nothing: then this runs
/// again without it.
#[test]
fn the_refresh_token_is_gone_from_memory_once_read() {
    const PERTURB: &str = "MALLOC_PERTURB_";
    if std::env::var_os(PERTURB).is_some() {
        let again = Command::new(std::env::current_exe().expect("this test"))
            .env_remove(PERTURB)
            .status();
        assert!(again.expect("this test").success());
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let around = [
        format!(r#"{{"claudeAiOauth":{{"accessToken":"{ACCESS}","refreshToken":""#).into_bytes(),
        br#""}}"#.to_vec(),
    ]
    .map(|text| text.into_iter().map(masked).collect::<Vec<u8>>());
    let turned = dir.path().join("turned");
    fs::write(&turned, [&around[0], MASKED, &around[1]].concat()).expect("write");
    let path = dir.path().join(claude_login::FILE);
    let mut private = fs::OpenOptions::new();
    private.write(true).create_new(true).mode(0o600);
    let status = Command::new("/usr/bin/tr")
        .args(["a-z", "n-za-m"])
        .stdin(fs::File::open(&turned).expect("open"))
        .stdout(private.open(&path).expect("create"))
        .status();
    assert!(status.expect("tr").success());

    // Both buffers below go in this gap. At the end of the heap the allocator would give a freed
    // one back to the kernel, and nothing could be found in it. From 128 KiB on it uses no heap.
    let gap = Vec::<u8>::with_capacity(BUFFER + 16 * 1024);
    let behind = black_box(vec![1_u8; 4096]);
    drop(black_box(gap));

    let login = claude_login::read(&path);
    assert!(login.expect("a login").token.expose() == ACCESS);
    assert!(!in_memory(), "read left the refresh token in memory");

    let mut bytes = Vec::with_capacity(BUFFER);
    let mut open = fs::File::open(&path).expect("open");
    open.read_to_end(&mut bytes).expect("read");
    drop(black_box(bytes));
    assert!(in_memory(), "control: a buffer that is only dropped stays");
    drop(behind);
}
