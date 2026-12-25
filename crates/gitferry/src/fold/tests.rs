use super::*;

fn fold(text: &[u8], max: usize) -> Folded {
    let mut part = Part::new(max);
    text.iter().for_each(|b| part.push(*b));
    part.take()
}

fn name(text: &str) -> Folded {
    Folded::Name(text.as_bytes().to_vec())
}

#[test]
fn a_part_is_folded_and_bounded() {
    let fold = |text: &str, max: usize| fold(text.as_bytes(), max);
    assert_eq!(
        fold(".Git\u{200c}Attributes. .", 20),
        name(".gitattributes")
    );
    assert_eq!(fold("a. b::$DATA", 20), name("a. b"));
    assert_eq!(fold("abcdef", 5), Folded::Long);
    assert_eq!(fold("abcde.....", 5), name("abcde"));
    let trailing = format!("abcde{}", ". ".repeat(5000));
    assert_eq!(fold(&trailing, 5), name("abcde"));
    assert_eq!(
        fold("abc...x", 5),
        Folded::Long,
        "the dots count once more follows"
    );
    assert_eq!(fold(&format!("a{}b", ".".repeat(5000)), 5), Folded::Long);
    assert_eq!(parts(b"A\\b/C."), [name("a"), name("b"), name("c")]);
}

#[test]
fn code_points_unicode_turns_into_ascii_letters_fold_to_them() {
    // The reviewers' names, which this machine's casefold tmpfs opens as the ASCII ones
    // (r4/exp/casefold-names.log).
    for (text, folded) in [
        (".gitattribute\u{17f}", ".gitattributes"),
        (".lf\u{17f}config", ".lfsconfig"),
        (".lfscon\u{fb01}g", ".lfsconfig"),
        (".hus\u{212a}y", ".husky"),
        (".g\u{131}tattributes", ".gitattributes"),
        (".G\u{130}TATTRIBUTES", ".gitattributes"),
        (".gitmodule\u{df}", ".gitmoduless"),
        (".gitmodule\u{1e9e}", ".gitmoduless"),
        (".gitattribut\u{e9}s", ".gitattributes"),
        (".gitattribute\u{301}s", ".gitattributes"),
        ("\u{ff0e}\u{ff47}\u{ff29}tattributes", ".gitattributes"),
        (".gitattributes\u{a0}", ".gitattributes"),
        (".gitattributes\u{3000}\u{ff0e}", ".gitattributes"),
        (".git\u{ad}attributes\u{fe0f}", ".gitattributes"),
        (".\u{1d58c}itattributes", ".gitattributes"),
    ] {
        assert_eq!(fold(text.as_bytes(), 64), name(folded), "{text:?}");
    }
    // Every ligature U+FB00 to U+FB06 is its letters.
    for (lig, letters) in ["ff", "fi", "fl", "ffi", "ffl", "st", "st"]
        .iter()
        .enumerate()
    {
        let c = char::from_u32(0xfb00 + lig as u32).expect("char");
        assert_eq!(fold(c.to_string().as_bytes(), 8), name(letters), "{c:?}");
    }
    // A code point Unicode makes no ASCII of is dropped, and so are bytes that are not UTF-8,
    // whatever follows them.
    assert_eq!(
        fold(".git\u{3b1}attributes".as_bytes(), 64),
        name(".gitattributes")
    );
    for bytes in [
        &b".git\xffattributes"[..],
        b".git\xc3attributes",
        b".git\xe2\x84attributes",
        b".git\xed\xa0\x80attributes",
        b".git\xc0\xafattributes",
        b".git\xf8\x88\x80\x80\x80attributes",
        // A sequence cut by an ASCII byte is dropped whole: its tail does not join a later lead.
        b".gitattr\xc3i\xa9butes",
    ] {
        assert_eq!(fold(bytes, 64), name(".gitattributes"), "{bytes:?}");
    }
}

#[test]
fn every_ascii_letter_is_reached_from_its_look_alikes() {
    // For each letter, the code points the table folds to it: the fullwidth and mathematical
    // forms at least, so a name spelled in them reads as the ASCII one.
    for letter in b'a'..=b'z' {
        let alikes: Vec<char> = table::ASCII_OF
            .iter()
            .filter(|(_, to)| to.as_bytes() == [letter])
            .map(|(from, _)| *from)
            .collect();
        let fullwidth = char::from_u32(0xff41 + u32::from(letter - b'a')).expect("char");
        let fullwidth_upper = char::from_u32(0xff21 + u32::from(letter - b'a')).expect("char");
        assert!(alikes.contains(&fullwidth), "{}", letter as char);
        assert!(alikes.contains(&fullwidth_upper), "{}", letter as char);
        assert!(alikes.len() >= 20, "{}: {}", letter as char, alikes.len());
        for c in alikes {
            let text = format!("x{c}y");
            let expected = format!("x{}y", letter as char);
            assert_eq!(fold(text.as_bytes(), 8), name(&expected), "{c:?}");
        }
    }
    assert!(table::ASCII_OF.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(table::ASCII_OF.iter().all(|(from, to)| !from.is_ascii()
        && !to.is_empty()
        && to.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase())));
    assert_eq!(table::UNICODE_VERSION, "16.0.0");
}

#[test]
fn dots_and_empty_parts_are_told_apart_from_names() {
    let fold = |text: &str| fold(text.as_bytes(), 64);
    for here in ["", ".", " ", ". ", ":x", ":\u{200c}"] {
        assert_eq!(fold(here), Folded::Here, "{here:?}");
    }
    // Nothing once folded, from bytes that are not ASCII: the bytes, up to a `:`.
    for (raw, bytes) in [
        ("\u{200c}", "\u{200c}"),
        ("\u{6587}\u{6863}", "\u{6587}\u{6863}"),
        (". \u{3b1}:x", ". \u{3b1}"),
    ] {
        assert_eq!(fold(raw), Folded::Raw(bytes.as_bytes().to_vec()), "{raw:?}");
    }
    assert_eq!(fold(&"\u{3b1}".repeat(40)), Folded::Long);
    for up in ["..", "...", ". .", "..:x", "\u{ff0e}\u{ff0e}", ".\u{200c}."] {
        assert_eq!(fold(up), Folded::Up, "{up:?}");
    }
    assert_eq!(fold("..a"), name("..a"));
    assert!(climbs("x\\..\\y") && climbs("../x") && !climbs("./x/.") && !climbs("a..b"));
}

/// Run by [`a_casefold_filesystem_opens_no_name_the_fold_reads_otherwise`] in a mount namespace
/// of its own, where the folder `FOLDBOTS_CASEFOLD_PROBE` names is a casefold tmpfs folder.
#[test]
#[ignore = "run on a casefold tmpfs by a_casefold_filesystem_opens_no_name_the_fold_reads_otherwise"]
fn casefold_probe() {
    let Some(dir) = std::env::var_os("FOLDBOTS_CASEFOLD_PROBE") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    // `x`, then nothing, one ASCII letter or digit, two letters, or three letters that the table
    // makes of a code point (`ffi`, `ffl`), then nothing or `y`: each file holding its own name.
    let letters: Vec<String> = (b'a'..=b'z')
        .chain(b'0'..=b'9')
        .map(|b| (b as char).to_string())
        .collect();
    let mut names = vec![String::new()];
    names.extend(letters.iter().cloned());
    for a in &letters[..26] {
        names.extend(letters[..26].iter().map(|b| format!("{a}{b}")));
    }
    names.extend(
        table::ASCII_OF
            .iter()
            .map(|(_, to)| *to)
            .filter(|to| to.len() == 3 && to.bytes().all(|b| b.is_ascii_lowercase()))
            .map(str::to_owned),
    );
    assert!(names.iter().any(|n| n == "ffi") && names.iter().any(|n| n == "ffl"));
    for name in &names {
        for file in [format!("x{name}"), format!("x{name}y")] {
            std::fs::write(dir.join(&file), &file).expect("write");
        }
    }
    assert!(dir.join("X").exists(), "the folder is not casefold");
    // Over a million code points, and a name that is not there may cost a look at the whole folder:
    // the lookups are shared out among the processors.
    let points: Vec<char> = (0x80..=0x10ffff).filter_map(char::from_u32).collect();
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let (folded, wrong) = std::thread::scope(|scope| {
        let shares: Vec<_> = points
            .chunks(points.len().div_ceil(workers))
            .map(|share| scope.spawn(|| misread(&dir, share)))
            .collect();
        let mut all = (0, Vec::new());
        for share in shares {
            let (folded, wrong) = share.join().expect("a share of the code points");
            all.0 += folded;
            all.1.extend(wrong);
        }
        all
    });
    eprintln!("{folded} names with a code point open an ASCII name here");
    assert!(folded > 0);
    // Outside the mount, so the test that ran this sees it.
    std::fs::write(dir.join("../../probe-ran"), "").expect("mark");
    assert!(
        wrong.is_empty(),
        "{} not folded: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(40)]
    );
}

/// How many names with one of `points` open a file of `dir`, and those that the fold reads as another
/// name than the file's.
fn misread(dir: &std::path::Path, points: &[char]) -> (usize, Vec<String>) {
    let mut folded = 0;
    let mut wrong = Vec::new();
    for &c in points {
        // At the end of a name and in its middle.
        for candidate in [format!("x{c}"), format!("x{c}y")] {
            let Ok(real) = std::fs::read_to_string(dir.join(&candidate)) else {
                continue;
            };
            folded += 1;
            if parts(candidate.as_bytes()) != parts(real.as_bytes()) {
                wrong.push(format!(
                    "U+{:04X} in {candidate:?} opens {real}",
                    u32::from(c)
                ));
            }
        }
    }
    (folded, wrong)
}

/// Names a folder on a casefold filesystem the host prepared, such as CI's ext4 image made with
/// `mkfs.ext4 -O casefold`, which any kernel mounts: the probe then runs there, with no namespace.
const CASEFOLD: &str = "FOLDBOTS_GITFERRY_CASEFOLD";

#[test]
fn a_casefold_filesystem_opens_no_name_the_fold_reads_otherwise() {
    let prepared = std::env::var_os(CASEFOLD).filter(|dir| !dir.is_empty());
    let dir = match &prepared {
        Some(prepared) => tempfile::tempdir_in(prepared).expect(CASEFOLD),
        None => tempfile::tempdir().expect("tempdir"),
    };
    std::fs::create_dir(dir.path().join("cf")).expect("mkdir");
    let Some(prepared) = prepared else {
        // tmpfs takes `casefold` from Linux 6.13; a folder ignores case once it has the flag.
        let script = "mount -t tmpfs -o casefold lab \"$1/cf\" || exit 77\n\
                      mkdir \"$1/cf/f\" && chattr +F \"$1/cf/f\" || exit 77\n\
                      FOLDBOTS_CASEFOLD_PROBE=\"$1/cf/f\" exec \"$2\" --exact \
                      fold::tests::casefold_probe --ignored --quiet --nocapture";
        if crate::mounts::in_namespace("FOLDBOTS_CASEFOLD_DIR", dir.path(), script) {
            assert!(dir.path().join("probe-ran").exists(), "the probe ran");
        }
        return;
    };
    let probe = dir.path().join("cf/f");
    std::fs::create_dir(&probe).expect("mkdir");
    let chattr = std::process::Command::new("chattr")
        .arg("+F")
        .arg(&probe)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("chattr");
    assert!(
        chattr.status.success(),
        "{CASEFOLD}={prepared:?} must be on a filesystem made with casefold: chattr said {}",
        String::from_utf8_lossy(&chattr.stderr).trim()
    );
    let out = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args([
            "--exact",
            "fold::tests::casefold_probe",
            "--ignored",
            "--quiet",
            "--nocapture",
        ])
        .env_clear()
        .env("FOLDBOTS_CASEFOLD_PROBE", &probe)
        .output()
        .expect("probe");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.path().join("probe-ran").exists(), "the probe ran");
}
