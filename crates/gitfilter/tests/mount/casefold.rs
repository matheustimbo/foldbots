//! Folders whose lookups ignore letter case (casefold), in a lab made by
//! [`support::in_casefold`].

use super::*;

/// A project on a case-insensitive folder is refused. In such a folder Linux also ignores some
/// Unicode characters: `.g\u{200d}it` and `.git\u{ad}` reach `.git` (measured on 7.3). The start
/// looks up a name of the folder with its letter case swapped, which also tells a filesystem that
/// ignores case without the casefold flag (XFS made with `-n version=ci`); a folder with no name
/// to try is refused by its flag.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn start_refuses_a_casefold_project() {
    let lab = Lab::new();
    // An empty folder whose own name has no letter leaves only the flag to tell.
    for (project, holds, why) in [
        ("p", ".git", "ignores letter case: .git"),
        ("1", "", "casefold"),
    ] {
        let out = support::in_casefold(
            &lab,
            &format!(
                r#"p="$CF/{project}"; mkdir "$p"; chattr +F "$p"; [ -z "{holds}" ] || mkdir "$p/{holds}"
exec timeout 20 "$BIN" --project "$p" --bot-git "$G" --mount "$MNT""#
            ),
        );
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{err}");
        assert!(err.contains(why), "expected {why:?} in {err}");
    }
}

/// Starts the filter over `$CF/p`, whose folder `cf` is casefold, runs `steps` with `$M` set to
/// that folder through the mount, stops the filter, and returns what `steps` printed. A step is
/// `name errno` (0 for success), as [`STEP_HELPERS`] print them.
fn in_a_casefold_folder(lab: &Lab, steps: &str) -> Vec<String> {
    let script = format!(
        r#"P="$CF/p"; mkdir -p "$P/cf"; chattr +F "$P/cf"
mkdir "$P/cf/d"; echo x > "$P/cf/d/f"; echo a > "$P/cf/a"; echo u > "$P/cf/u"
"$BIN" --project "$P" --bot-git "$G" --mount "$MNT" > "$CF/out" 2> "$CF/err" &
pid=$!
trap 'kill -TERM $pid; wait $pid' EXIT
for _ in $(seq 100); do [ -s "$CF/out" ] && break; sleep 0.1; done
[ -s "$CF/out" ] || {{ cat "$CF/err" >&2; exit 1; }}
M="$MNT/cf"
{STEP_HELPERS}
{steps}"#
    );
    let out = support::in_casefold(lab, &script);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// Shell functions that run one system call each and print `NAME ERRNO`.
const STEP_HELPERS: &str = r#"run() { name=$1; shift; rc=0; perl -e "$@" || rc=$?; echo "$name $rc"; }
look() { run "$1" 'lstat($ARGV[0]) or exit($!+0)' "$2"; }
move() { run "$1" 'rename($ARGV[0], $ARGV[1]) or exit($!+0)' "$2" "$3"; }
remove() { run "$1" 'unlink($ARGV[0]) or exit($!+0)' "$2"; }
make() { run "$1" 'open(my $f, ">>", $ARGV[0]) or exit($!+0)' "$2"; }"#;

/// D2: inside a casefold folder of the project, and below it, the bot changes nothing: the node
/// table compares names exactly, and these sequences used to corrupt it. Reads still work, by any
/// letter case.
#[test]
#[ignore = "mounts a filesystem: run with `mise run gitfilter`"]
fn a_casefold_folder_is_read_only_to_the_bot() {
    let lab = Lab::new();
    let seen = in_a_casefold_folder(
        &lab,
        r#"look look-a "$M/a"
move rename-A-b "$M/A" "$M/b"
look look-u "$M/u"
remove unlink-U "$M/U"
make create-new "$M/new"
look look-d-f "$M/d/f"
move rename-D-e "$M/D" "$M/e"
look look-e-f "$M/e/f"
make write-d-f "$M/d/f"
look look-D-F "$M/D/F"
echo "read $(cat "$M/A")""#,
    );
    let rofs = Errno::ROFS.raw_os_error();
    let noent = Errno::NOENT.raw_os_error();
    assert_eq!(
        seen,
        [
            "look-a 0".to_string(),
            format!("rename-A-b {rofs}"),
            "look-u 0".to_string(),
            format!("unlink-U {rofs}"),
            format!("create-new {rofs}"),
            "look-d-f 0".to_string(),
            format!("rename-D-e {rofs}"),
            format!("look-e-f {noent}"),
            format!("write-d-f {rofs}"),
            "look-D-F 0".to_string(),
            "read a".to_string(),
        ]
    );
}
