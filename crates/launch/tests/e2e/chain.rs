//! What passes along the launcher's chain of processes (the launcher, its namespace's
//! bubblewrap, its inner half, the filter, the jail's bubblewrap, the entry) and what must not:
//! the provider's standard input and output pass; descriptors, command lines and environments
//! of the chain do not reach the provider.

use std::fs;
use std::process::Command;
use std::time::Duration;

use crate::lab::{Lab, assert_nothing_left, finish, nonce, sh, text, wait_for_file};

/// The provider reads the launcher's standard input and writes to its standard output and
/// error, as a provider that talks over stdio does. The jail's filter goes to bubblewrap on a
/// descriptor of its own.
pub fn stdio_passes_through() {
    let lab = Lab::new();
    let input = lab.root.join("tmp/input");
    let payload = format!("{{\"jsonrpc\":\"2.0\",\"id\":\"{}\"}}\n", nonce());
    fs::write(&input, &payload).expect("the input");
    let mut command = lab.launch(&["-c", "cat; echo end; echo to-stderr >&2"]);
    command.stdin(fs::File::open(&input).expect("the input"));
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        out.stdout == format!("{payload}end\n").as_bytes(),
        "the provider's output is its input and `end`"
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("to-stderr"),
        "the provider's standard error reaches the launcher's"
    );
}

/// Looks for each needle of a file in the command line or the environment of every process it
/// may read, and writes only whether it found it. With `lab` it reads only processes whose
/// command line names the lab, so the host control never reads the owner's own processes; with
/// `all` it reads every process it sees, and lists each by name and by what it could read.
const SEEK: &str = r#"
MODE=$1 NEEDLES=$2 OUT=$3 LAB=$4
found=
seen=0
listing=
for d in /proc/[0-9]*; do
  cmd=$(tr '\0' '\n' 2>/dev/null <"$d/cmdline") || continue
  if [ "$MODE" = lab ]; then
    case "$cmd" in *"$LAB"*) ;; *) continue ;; esac
  fi
  env=$(tr '\0' '\n' 2>/dev/null <"$d/environ") && readable=1 || readable=0
  seen=$((seen + 1))
  listing="$listing
proc	$(cat "$d/comm" 2>/dev/null)	cmdline	environ:$readable"
  while IFS='	' read -r kind name needle; do
    case "$kind" in cmdline) text=$cmd ;; *) text=$env ;; esac
    case "$text" in *"$needle"*) found="$found $kind:$name" ;; esac
  done <"$NEEDLES"
done
{
  while IFS='	' read -r kind name needle; do
    case " $found " in *" $kind:$name "*) echo "$kind:$name	1" ;; *) echo "$kind:$name	0" ;; esac
  done <"$NEEDLES"
  echo "seen	$seen"
  if [ "$MODE" = all ]; then printf '%s\n' "$listing"; fi
} >"$OUT"
"#;

const WAIT: &str = r#"touch "$P/.lab-up"; while [ ! -e "$P/.lab-stop" ]; do sleep 0.1; done"#;

/// What the provider reads of the processes it sees: never the command line of the launcher,
/// its namespace's bubblewrap, its inner half, the filter or the jail's bubblewrap, and never
/// the launcher's environment. The host, reading the same processes, finds every needle.
pub fn what_the_provider_reads_of_any_process() {
    let mut lab = Lab::new();
    let named = nonce();
    lab.add_env("LAB_NAMED", &named);
    let secret = nonce();
    let needles = [
        (
            "cmdline",
            "launcher",
            lab.settings_file.display().to_string(),
        ),
        ("cmdline", "outer-bwrap", "CAP_SYS_ADMIN".to_owned()),
        ("cmdline", "inner-half", "\"daemon\":[".to_owned()),
        ("cmdline", "filter", "--bot-git".to_owned()),
        ("cmdline", "mount-point", lab.mount().display().to_string()),
        (
            "cmdline",
            "owner-objects",
            lab.project.join(".git/objects").display().to_string(),
        ),
        ("cmdline", "jail-env-value", named.clone()),
        ("environ", "launcher-env", secret.clone()),
    ];
    assert!(
        needles.iter().all(|(_, _, n)| !n.contains(['\n', '\t'])),
        "a needle is one line"
    );
    let file = lab.root.join("tmp/needles");
    let lines: String = needles
        .iter()
        .map(|(kind, name, needle)| format!("{kind}\t{name}\t{needle}\n"))
        .collect();
    fs::write(&file, lines).expect("the needles");
    lab.settings["read_only"]
        .as_array_mut()
        .expect("read_only")
        .push(serde_json::json!(lab.root.join("tmp")));

    let inside = lab.root.join("state/inside-report");
    let mut command = lab.launch(&["-c", SEEK, "provider", "all"]);
    command
        .arg(&file)
        .arg(&inside)
        .arg("-")
        .env("LAB_LAUNCHER_SECRET", &secret);
    let out = finish(
        command.spawn().expect("the launcher"),
        Duration::from_secs(60),
    );
    assert!(out.status.success(), "{}", text(&out));
    let inside = fs::read_to_string(&inside).expect("the provider's report");

    let mut command = lab.launch(&["-c", WAIT]);
    command.env("LAB_LAUNCHER_SECRET", &secret);
    let mut child = command.spawn().expect("the launcher");
    wait_for_file(&lab.project.join(".lab-up"), &mut child);
    let host_report = lab.root.join("tmp/host-report");
    let status = Command::new(sh())
        .args(["-c", SEEK, "control", "lab"])
        .arg(&file)
        .arg(&host_report)
        .arg(&lab.root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .status()
        .expect("the control");
    fs::write(lab.project.join(".lab-stop"), "").expect("stop");
    let out = finish(child, Duration::from_secs(60));
    assert!(status.success() && out.status.success(), "{}", text(&out));
    assert_nothing_left(&lab);
    let host = fs::read_to_string(&host_report).expect("the host's report");

    let verdict = |report: &str, name: &str| report.lines().any(|l| l == format!("{name}\t1"));
    println!("  what the provider sees:");
    for line in inside
        .lines()
        .filter(|l| l.starts_with("proc\t") || l.starts_with("seen\t"))
    {
        println!("    {line}");
    }
    let mut wrong = Vec::new();
    for (kind, name, _) in &needles {
        let key = format!("{kind}:{name}");
        let (c, j) = (verdict(&host, &key), verdict(&inside, &key));
        println!("  {key:<24} host {:<6} provider {}", word(c), word(j));
        if !c {
            wrong.push(format!("the host control did not find {key}"));
        }
        if j {
            wrong.push(format!("the provider found {key}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn word(found: bool) -> &'static str {
    if found { "found" } else { "not" }
}
