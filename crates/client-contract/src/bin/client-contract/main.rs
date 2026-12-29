//! Writes and checks the contract's committed artifacts.
//!
//! ```text
//! client-contract write
//!     Writes schema.json and sequences/, and records the fixtures under
//!     golden/v<CONTRACT_VERSION>/ unless they are recorded already. Refuses to change fixtures
//!     that are recorded.
//! client-contract sizes
//!     Prints the most bytes each kind of command, event, and reply can take (see sizes.rs).
//! client-contract verify [--client <lang>=<dir>]...
//!     Checks every recorded version: the current contract decodes each fixture to the recorded
//!     kinds and writes back everything it read. Then checks what each client wrote after
//!     decoding and re-encoding the same fixtures (`<dir>/v<N>/<name>.json`, `<dir>/v<N>/labels.json`).
//!     Then checks that the current contract refuses every input in must-reject/, and so does
//!     each client (`<dir>/must-reject.json`).
//! client-contract differential <cases.json> [--client <lang>=<results.json>]...
//!     Reads every frame of the differential set (`scripts/client-contract-differential.mjs`)
//!     and checks that Rust and each client take exactly the frames the scan's rule takes.
//! ```

#[cfg(test)]
mod coverage;
mod fixtures;
mod label;
mod sequences;
mod sizes;

use client_contract::{
    CONTRACT_VERSION, CommandEnvelope, EntryRefused, EventEnvelope, FileRequest, PairAnswer,
    PairRequest, ReplyEnvelope, ServiceFrame, SessionRequest,
};
use fixtures::Case;
#[cfg(test)]
use fixtures::Envelope;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("write") => write(&crate_dir()),
        Some("sizes") => {
            print!("{}", size_table());
            Ok(())
        }
        Some("verify") => clients(&args[1..]).and_then(|clients| {
            let mut report = verify(&crate_dir().join("golden"), &clients)?;
            verify_must_reject(&crate_dir().join("must-reject"), &clients, &mut report)?;
            println!("{}", report.summary());
            if report.failures.is_empty() {
                Ok(())
            } else {
                Err(report.failures.join("\n"))
            }
        }),
        Some("differential") => match args.get(1) {
            Some(cases) => clients(&args[2..]).and_then(|clients| {
                let (summary, failures) = differential(Path::new(cases), &clients)?;
                println!("{summary}");
                if failures.is_empty() {
                    Ok(())
                } else {
                    Err(failures.join("\n"))
                }
            }),
            None => Err("usage: client-contract differential <cases.json> [--client <lang>=<results.json>]...".into()),
        },
        _ => Err("usage: client-contract write | sizes | verify [--client <lang>=<dir>]... | differential <cases.json> [--client <lang>=<results.json>]...".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn clients(args: &[String]) -> Result<Vec<(String, PathBuf)>, String> {
    args.chunks(2)
        .map(|pair| match pair {
            [flag, value] if flag == "--client" => value
                .split_once('=')
                .map(|(lang, dir)| (lang.to_string(), PathBuf::from(dir)))
                .ok_or_else(|| format!("expected <lang>=<dir>, got {value}")),
            _ => Err(format!("unexpected arguments {pair:?}")),
        })
        .collect()
}

// ---------- recording ----------

/// Every file of one recorded version, by file name.
type Recording = BTreeMap<String, String>;

fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

/// The most bytes each kind of frame takes, largest first, against the frame's bound.
fn size_table() -> String {
    let schema = client_contract::schema();
    let mut table = format!(
        "frame bound: {} bytes\n| frame | kind | worst case, bytes |\n|---|---|---:|\n",
        client_contract::bounds::FRAME_BYTES_MAX
    );
    for row in sizes::Sizes::new(&schema).rows() {
        table += &format!("| {} | {} | {} |\n", row.root, row.kind, row.bytes);
    }
    table
}

pub fn schema_text() -> String {
    pretty(&client_contract::schema())
}

/// The sequences the current contract writes, by file name. Unlike a golden set they describe
/// the current rules only, so `write` rewrites them.
pub fn sequence_files() -> Recording {
    sequences::all()
        .into_iter()
        .map(|s| (format!("{}.json", s.name), pretty(&s.json)))
        .collect()
}

/// What the current contract records for its own version.
pub fn recording() -> Recording {
    let mut manifest = Map::new();
    let mut files = Recording::new();
    for fixture in fixtures::all() {
        let label = Decoded::read(fixture.envelope.name(), &fixture.json)
            .unwrap_or_else(|e| panic!("{}: {e}", fixture.name))
            .label();
        manifest.insert(
            fixture.name.into(),
            json!({
                "envelope": fixture.envelope.name(),
                "label": label,
                "cases": fixture.cases.iter().map(|c| c.name()).collect::<Vec<_>>(),
            }),
        );
        files.insert(format!("{}.json", fixture.name), pretty(&fixture.json));
    }
    files.insert(
        "manifest.json".into(),
        pretty(&json!({ "contractVersion": CONTRACT_VERSION, "fixtures": manifest })),
    );
    files
}

fn read_recording(dir: &Path) -> Result<Recording, String> {
    let mut files = Recording::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        files.insert(
            name,
            fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?,
        );
    }
    Ok(files)
}

fn write(crate_dir: &Path) -> Result<(), String> {
    fs::write(crate_dir.join("schema.json"), schema_text()).map_err(|e| e.to_string())?;
    let sequences = crate_dir.join("sequences");
    if sequences.exists() {
        fs::remove_dir_all(&sequences).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&sequences).map_err(|e| e.to_string())?;
    for (name, text) in sequence_files() {
        fs::write(sequences.join(name), text).map_err(|e| e.to_string())?;
    }
    let dir = crate_dir
        .join("golden")
        .join(format!("v{CONTRACT_VERSION}"));
    let now = recording();
    if dir.exists() {
        let recorded = read_recording(&dir)?;
        if recorded == now {
            return Ok(());
        }
        let changed: std::collections::BTreeSet<&String> = now
            .keys()
            .chain(recorded.keys())
            .filter(|name| now.get(*name) != recorded.get(*name))
            .collect();
        return Err(format!(
            "The fixtures the contract writes now differ from the ones recorded in {}: {changed:?}.\n\
             Recorded fixtures never change. Increase CONTRACT_VERSION in src/lib.rs and run again.\n\
             If this branch created {} and it was never merged, delete it and run again.",
            dir.display(),
            dir.display(),
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, text) in &now {
        fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------- verifying ----------

/// A fixture as the current contract reads it. An event or a reply is read as a client reads
/// any frame from the service, as a [`ServiceFrame`], and must be the envelope recorded.
#[derive(PartialEq, Debug)]
enum Decoded {
    Command(Box<CommandEnvelope>),
    Event(Box<EventEnvelope>),
    Reply(Box<ReplyEnvelope>),
    PairRequest(PairRequest),
    SessionRequest(SessionRequest),
    PairAnswer(PairAnswer),
    EntryRefused(EntryRefused),
    FileRequest(FileRequest),
}

/// What a recorded or refused input can be: see [`Envelope`](fixtures::Envelope).
const ENVELOPES: [&str; 8] = [
    "command",
    "event",
    "reply",
    "pairRequest",
    "sessionRequest",
    "pairAnswer",
    "entryRefused",
    "fileRequest",
];

impl Decoded {
    fn read(envelope: &str, value: &Value) -> Result<Self, String> {
        Self::from_text(envelope, &value.to_string())
    }
    /// Reads a frame from its text, as a reader on the wire does: the scan, then the types.
    fn from_text(envelope: &str, text: &str) -> Result<Self, String> {
        let error = |e: client_contract::FrameError| e.to_string();
        match envelope {
            "command" => CommandEnvelope::from_text(text)
                .map(|c| Decoded::Command(Box::new(c)))
                .map_err(error),
            "event" | "reply" => match (envelope, ServiceFrame::from_text(text).map_err(error)?) {
                ("event", ServiceFrame::Event(e)) => Ok(Decoded::Event(Box::new(e))),
                ("reply", ServiceFrame::Reply(r)) => Ok(Decoded::Reply(Box::new(r))),
                _ => Err(format!("recorded as {envelope}, read as the other frame")),
            },
            "pairRequest" => PairRequest::from_text(text)
                .map(Decoded::PairRequest)
                .map_err(error),
            "sessionRequest" => SessionRequest::from_text(text)
                .map(Decoded::SessionRequest)
                .map_err(error),
            "pairAnswer" => PairAnswer::from_text(text)
                .map(Decoded::PairAnswer)
                .map_err(error),
            "entryRefused" => EntryRefused::from_text(text)
                .map(Decoded::EntryRefused)
                .map_err(error),
            "fileRequest" => FileRequest::from_text(text)
                .map(Decoded::FileRequest)
                .map_err(error),
            other => Err(format!("unknown envelope {other}")),
        }
    }
    fn label(&self) -> String {
        match self {
            Decoded::Command(c) => label::command(c),
            Decoded::Event(e) => label::event(e),
            Decoded::Reply(r) => label::reply(r),
            Decoded::PairRequest(_) => "pairRequest".into(),
            Decoded::SessionRequest(_) => "sessionRequest".into(),
            Decoded::PairAnswer(_) => "pairAnswer".into(),
            Decoded::EntryRefused(r) => label::entry_refused(r),
            Decoded::FileRequest(_) => "fileRequest".into(),
        }
    }
    fn encode(&self) -> Result<Value, String> {
        match self {
            Decoded::Command(c) => serde_json::to_value(c),
            Decoded::Event(e) => serde_json::to_value(e),
            Decoded::Reply(r) => serde_json::to_value(r),
            Decoded::PairRequest(b) => serde_json::to_value(b),
            Decoded::SessionRequest(b) => serde_json::to_value(b),
            Decoded::PairAnswer(b) => serde_json::to_value(b),
            Decoded::EntryRefused(b) => serde_json::to_value(b),
            Decoded::FileRequest(b) => serde_json::to_value(b),
        }
        .map_err(|e| format!("the current contract cannot encode it: {e}"))
    }
}

/// Whether `wider` holds everything in `narrower`, with the same values. Extra fields are fine.
fn holds(wider: &Value, narrower: &Value) -> bool {
    match (wider, narrower) {
        (Value::Object(w), Value::Object(n)) => n
            .iter()
            .all(|(k, v)| w.get(k).is_some_and(|wv| holds(wv, v))),
        (Value::Array(w), Value::Array(n)) => {
            w.len() == n.len() && w.iter().zip(n).all(|(wv, nv)| holds(wv, nv))
        }
        _ => wider == narrower,
    }
}

#[derive(Default)]
pub struct Report {
    /// Recorded fixtures each language read as recorded.
    pub passed: BTreeMap<String, usize>,
    /// Must-reject inputs each language refused.
    pub rejected: BTreeMap<String, usize>,
    pub failures: Vec<String>,
}

impl Report {
    fn check(&mut self, who: &str, at: &str, result: Result<(), String>) {
        match result {
            Ok(()) => *self.passed.entry(who.into()).or_default() += 1,
            Err(why) => self.failures.push(format!("FAIL {who} {at}: {why}")),
        }
    }
    fn refuse(&mut self, who: &str, at: &str, result: Result<(), String>) {
        match result {
            Ok(()) => *self.rejected.entry(who.into()).or_default() += 1,
            Err(why) => self.failures.push(format!("FAIL {who} {at}: {why}")),
        }
    }
    fn summary(&self) -> String {
        let counts = |counts: &BTreeMap<String, usize>, what: &str| {
            counts
                .iter()
                .map(|(who, n)| format!("{who} {n} {what}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "golden: {}\nmust reject: {}\n{} failed",
            counts(&self.passed, "passed"),
            counts(&self.rejected, "rejected"),
            self.failures.len()
        )
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The recorded versions, oldest first. They must run from v1 to the current version.
fn versions(golden: &Path) -> Result<Vec<u32>, String> {
    let mut found: Vec<u32> = fs::read_dir(golden)
        .map_err(|e| format!("{}: {e}", golden.display()))?
        .filter_map(|entry| {
            entry
                .ok()?
                .file_name()
                .to_str()?
                .strip_prefix('v')?
                .parse()
                .ok()
        })
        .collect();
    found.sort_unstable();
    let expected: Vec<u32> = (1..=CONTRACT_VERSION).collect();
    if found == expected {
        Ok(found)
    } else {
        Err(format!(
            "golden/ must hold v1 to v{CONTRACT_VERSION}, found {found:?}"
        ))
    }
}

pub fn verify(golden: &Path, clients: &[(String, PathBuf)]) -> Result<Report, String> {
    let mut report = Report::default();
    for version in versions(golden)? {
        let dir = golden.join(format!("v{version}"));
        let manifest = read_json(&dir.join("manifest.json"))?;
        let entries = manifest["fixtures"]
            .as_object()
            .ok_or("manifest without fixtures")?;
        let client_labels: Vec<(&String, &PathBuf, Value)> = clients
            .iter()
            .map(|(lang, out)| {
                (
                    lang,
                    out,
                    read_json(&out.join(format!("v{version}/labels.json"))).unwrap_or(Value::Null),
                )
            })
            .collect();
        for (name, entry) in entries {
            let at = format!("v{version}/{name}");
            let envelope = entry["envelope"].as_str().unwrap_or_default();
            let recorded_label = entry["label"].as_str().unwrap_or_default();
            let keeps_every_field = !entry["cases"]
                .as_array()
                .is_some_and(|cases| cases.iter().any(|c| c == Case::UnknownField.name()));
            let golden_json = read_json(&dir.join(format!("{name}.json")))?;
            let ours = Decoded::read(envelope, &golden_json);
            report.check(
                "rust",
                &at,
                match &ours {
                    Err(e) => Err(format!("the current contract cannot decode it: {e}")),
                    Ok(decoded) if decoded.label() != recorded_label => Err(format!(
                        "decodes to `{}`, recorded as `{recorded_label}`",
                        decoded.label()
                    )),
                    Ok(decoded) => match decoded.encode() {
                        Err(e) => Err(e),
                        Ok(written) if keeps_every_field && !holds(&written, &golden_json) => Err(
                            format!("writes back {written} and loses part of what it read"),
                        ),
                        Ok(_) => Ok(()),
                    },
                },
            );
            let canonical = ours
                .as_ref()
                .map_err(String::clone)
                .and_then(Decoded::encode);
            for (lang, out, labels) in &client_labels {
                let result = (|| {
                    let label = labels
                        .get(name)
                        .and_then(Value::as_str)
                        .ok_or("no label written")?;
                    if label != recorded_label {
                        return Err(format!(
                            "decodes to `{label}`, recorded as `{recorded_label}`"
                        ));
                    }
                    // Without Rust's own reading there is nothing to compare the output with.
                    let (Ok(ours), Ok(canonical)) = (&ours, &canonical) else {
                        return Ok(());
                    };
                    let written = read_json(&out.join(format!("v{version}/{name}.json")))?;
                    let theirs = Decoded::read(envelope, &written)
                        .map_err(|e| format!("wrote something the contract cannot decode: {e}"))?;
                    if &theirs != ours {
                        return Err(format!("value changed: wrote {written}"));
                    }
                    if &written != canonical {
                        return Err(format!(
                            "JSON changed: wrote {written}, expected {canonical}"
                        ));
                    }
                    Ok(())
                })();
                report.check(lang, &at, result);
            }
        }
    }
    Ok(report)
}

/// Checks that the current contract refuses every input in the must-reject corpus, and so does
/// every client. Each client writes `<dir>/must-reject.json`: for each case, `rejected: <why>` or
/// `accepted: <label>`.
pub fn verify_must_reject(
    dir: &Path,
    clients: &[(String, PathBuf)],
    report: &mut Report,
) -> Result<(), String> {
    let manifest = read_json(&dir.join("manifest.json"))?;
    let cases = manifest["cases"]
        .as_object()
        .ok_or("must-reject/manifest.json without cases")?;
    let mut files: Vec<String> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name != "manifest.json")
        .collect();
    let mut listed: Vec<String> = cases.keys().map(|name| format!("{name}.json")).collect();
    files.sort();
    listed.sort();
    if files != listed {
        return Err(format!(
            "must-reject/manifest.json lists {listed:?}, the folder holds {files:?}"
        ));
    }
    let client_results: Vec<(&String, Value)> = clients
        .iter()
        .map(|(lang, out)| {
            (
                lang,
                read_json(&out.join("must-reject.json")).unwrap_or(Value::Null),
            )
        })
        .collect();
    for (name, case) in cases {
        let at = format!("must-reject/{name}");
        let envelope = case["envelope"].as_str().unwrap_or_default();
        if !ENVELOPES.contains(&envelope) {
            return Err(format!("{at}: unknown envelope {envelope:?}"));
        }
        let path = dir.join(format!("{name}.json"));
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        // A frame is UTF-8 JSON text: a byte that is not UTF-8 is refused, not replaced.
        let ours = std::str::from_utf8(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|text| Decoded::from_text(envelope, text));
        report.refuse(
            "rust",
            &at,
            match ours {
                Ok(decoded) => Err(format!("accepted it as `{}`", decoded.label())),
                Err(_) => Ok(()),
            },
        );
        for (lang, results) in &client_results {
            let result = match results.get(name).and_then(Value::as_str) {
                None => Err("no result written".into()),
                Some(result) if result.starts_with("rejected: ") => Ok(()),
                Some(result) => Err(result.into()),
            };
            report.refuse(lang, &at, result);
        }
    }
    Ok(())
}

/// Reads every frame of the differential set, and checks that Rust and each client take exactly
/// the frames the scan's rule takes. Returns the counts, and one line for each disagreement.
pub fn differential(
    cases: &Path,
    clients: &[(String, PathBuf)],
) -> Result<(String, Vec<String>), String> {
    let set = read_json(cases)?;
    let cases = set["cases"]
        .as_array()
        .ok_or("a differential set without cases")?;
    let results: Vec<(&String, Value)> = clients
        .iter()
        .map(|(lang, path)| read_json(path).map(|r| (lang, r)))
        .collect::<Result<_, _>>()?;
    let mut failures = Vec::new();
    let mut families: BTreeMap<&str, usize> = BTreeMap::new();
    let mut taken = 0;
    for case in cases {
        let (Some(name), Some(family), Some(envelope), Some(text), Some(takes)) = (
            case["name"].as_str(),
            case["family"].as_str(),
            case["envelope"].as_str(),
            case["text"].as_str(),
            case["takes"].as_bool(),
        ) else {
            return Err(format!("a malformed case: {case}"));
        };
        *families.entry(family).or_default() += 1;
        taken += usize::from(takes);
        let expected = if takes { "accepted" } else { "rejected" };
        let ours = Decoded::from_text(envelope, text);
        let mut verdicts = vec![("rust", if ours.is_ok() { "accepted" } else { "rejected" })];
        for (lang, results) in &results {
            verdicts.push((
                lang.as_str(),
                results[name].as_str().unwrap_or("no result written"),
            ));
        }
        for (lang, verdict) in verdicts {
            if verdict != expected {
                let shown: String = text.chars().take(160).collect();
                failures.push(format!(
                    "FAIL {lang} {name}: {verdict}, the rule says {expected}: {shown}{}",
                    ours.as_ref()
                        .err()
                        .map(|e| format!(" (rust: {e})"))
                        .unwrap_or_default()
                ));
            }
        }
    }
    let langs: Vec<&str> = ["rust"]
        .into_iter()
        .chain(results.iter().map(|(lang, _)| lang.as_str()))
        .collect();
    let summary = format!(
        "differential: {} frames ({}), the rule takes {taken} and refuses {}; {} checked, {} disagree",
        cases.len(),
        families
            .iter()
            .map(|(family, n)| format!("{family} {n}"))
            .collect::<Vec<_>>()
            .join(", "),
        cases.len() - taken,
        langs.join(", "),
        failures.len()
    );
    Ok((summary, failures))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const REGENERATE: &str = "Run `mise run client-contract-gen` and commit the result.";

    #[test]
    fn schema_json_is_up_to_date() {
        let committed = fs::read_to_string(crate_dir().join("schema.json")).unwrap_or_default();
        assert!(
            committed == schema_text(),
            "schema.json is stale. {REGENERATE}"
        );
    }

    #[test]
    fn the_sequences_are_up_to_date() {
        let committed = read_recording(&crate_dir().join("sequences")).unwrap_or_default();
        assert!(
            committed == sequence_files(),
            "sequences/ is stale. {REGENERATE}"
        );
    }

    /// Every envelope in a sequence is one the current contract reads.
    #[test]
    fn every_sequence_step_decodes() {
        for sequence in sequences::all() {
            let steps = sequence.json["steps"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(!steps.is_empty(), "{}", sequence.name);
            for step in steps {
                let envelope = match step["step"].as_str() {
                    Some("send") => "command",
                    Some("receive") => step["envelope"].get("seq").map_or("reply", |_| "event"),
                    Some("connect" | "disconnect" | "holds") => continue,
                    Some("silence") if step["ms"].is_u64() => continue,
                    other => panic!("{}: unknown step {other:?}", sequence.name),
                };
                Decoded::read(envelope, &step["envelope"])
                    .unwrap_or_else(|e| panic!("{}: {e}", sequence.name));
            }
        }
    }

    #[test]
    fn the_current_version_is_recorded_as_the_contract_writes_it() {
        let dir = crate_dir().join(format!("golden/v{CONTRACT_VERSION}"));
        let recorded = read_recording(&dir).unwrap_or_default();
        assert!(
            recorded == recording(),
            "{} differs from the fixture set. {REGENERATE}",
            dir.display()
        );
    }

    /// Every kind of frame fits the frame's bound at its worst, with 5% of it to spare, so a
    /// writer never makes a frame a reader refuses for its size.
    #[test]
    fn every_frame_fits_its_bound_at_its_worst() {
        let schema = client_contract::schema();
        let rows = sizes::Sizes::new(&schema).rows();
        // 5% of the bound stays to spare, for what a later version adds.
        let max = client_contract::bounds::FRAME_BYTES_MAX as u64 * 95 / 100;
        let over: Vec<String> = rows
            .iter()
            .filter(|r| r.bytes > max)
            .map(|r| format!("{} {}: {} bytes", r.root, r.kind, r.bytes))
            .collect();
        assert!(
            rows.len() > 30 && over.is_empty(),
            "over {max} bytes: {over:?}"
        );
    }

    /// A state at its worst has little room left, so what it says of an update is held to a bound of
    /// its own.
    #[test]
    fn an_update_fits_its_bound_at_its_worst() {
        let schema = client_contract::schema();
        let bytes = sizes::Sizes::new(&schema).of("Update");
        let max = client_contract::bounds::UPDATE_BYTES_MAX as u64;
        assert!(bytes < max, "{bytes} bytes, and {max} is the bound");
    }

    /// The count holds for a frame the contract writes: one whose every string is at its bound
    /// in control characters, measured as serde_json writes it.
    #[test]
    fn the_size_of_a_frame_is_counted_at_its_worst() {
        let schema = client_contract::schema();
        let rows = sizes::Sizes::new(&schema).rows();
        let bytes = |kind: &str| rows.iter().find(|r| r.kind == kind).map(|r| r.bytes);
        let at_bound = |n: usize| "\u{1}".repeat(n);
        let rename = CommandEnvelope {
            command_id: client_contract::CommandId(at_bound(client_contract::bounds::ID_MAX)),
            command: client_contract::Command::RenameBot(client_contract::RenameBot {
                bot_id: client_contract::BotId(at_bound(client_contract::bounds::ID_MAX)),
                name: client_contract::Text::new(at_bound(client_contract::bounds::BOT_NAME_MAX))
                    .unwrap_or_else(|e| panic!("{e}")),
            }),
        };
        fn written<T: serde::Serialize>(frame: &T) -> u64 {
            serde_json::to_string(frame)
                .unwrap_or_else(|e| panic!("{e}"))
                .len() as u64
        }
        assert_eq!(bytes("renameBot"), Some(written(&rename)));
        let unread = client_contract::EventEnvelope {
            seq: client_contract::Uint64(u64::MAX),
            // A timestamp holds one shape, of ASCII only, which JSON writes as is: counted at its
            // bound in one-byte characters.
            at: client_contract::Timestamp("0".repeat(client_contract::bounds::TIMESTAMP_MAX)),
            event: client_contract::Event::UnreadChanged(client_contract::UnreadChanged {
                channel_id: client_contract::ChannelId(at_bound(client_contract::bounds::ID_MAX)),
                unread: u32::MAX,
                read_up_to: Some(client_contract::MessageId(at_bound(
                    client_contract::bounds::ID_MAX,
                ))),
            }),
        };
        assert_eq!(bytes("unreadChanged"), Some(written(&unread)));
        // The name of a folder is held to a shape, and still holds control characters.
        let folders = CommandEnvelope {
            command_id: client_contract::CommandId(at_bound(client_contract::bounds::ID_MAX)),
            command: client_contract::Command::ReadFolders(client_contract::ReadFolders {
                path: Some(client_contract::FolderPath(at_bound(
                    client_contract::bounds::FOLDER_PATH_MAX,
                ))),
                after: Some(client_contract::FolderName(at_bound(
                    client_contract::bounds::FOLDER_NAME_MAX,
                ))),
            }),
        };
        assert_eq!(bytes("readFolders"), Some(written(&folders)));
    }

    #[test]
    fn every_must_reject_input_fails_in_rust() {
        let mut report = Report::default();
        verify_must_reject(&crate_dir().join("must-reject"), &[], &mut report)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(report.failures.is_empty(), "{}", report.failures.join("\n"));
        assert!(report.rejected.get("rust").is_some_and(|n| *n > 0));
    }

    #[test]
    fn every_recorded_version_still_decodes_in_rust() {
        let report = verify(&crate_dir().join("golden"), &[]).unwrap_or_else(|e| panic!("{e}"));
        assert!(report.failures.is_empty(), "{}", report.failures.join("\n"));
    }

    /// No version adds a field to a member of `RequestDetail`: a new need is a new member. An
    /// older client ignores a field it does not know, so it would show the member without it and
    /// could approve what it never showed. Each member's fields, as the schema gives them now,
    /// are exactly the fields of that member in the oldest recorded version that holds it, which
    /// never changes once published.
    #[test]
    fn no_version_adds_a_field_to_a_request_detail() {
        let schema = client_contract::schema();
        let defs = schema["$defs"].as_object().expect("$defs");
        let mut now = BTreeMap::<String, BTreeSet<String>>::new();
        for member in schema["$defs"]["RequestDetail"]["anyOf"]
            .as_array()
            .expect("RequestDetail is a union")
        {
            let Some(kind) = member["properties"]["kind"]["const"].as_str() else {
                continue; // the unknown member
            };
            let mut paths = BTreeSet::new();
            schema_paths(defs, member, "", &mut paths);
            paths.remove("kind");
            now.insert(kind.into(), paths);
        }
        let mut recorded = BTreeMap::<String, (String, BTreeSet<String>)>::new();
        let mut versions: Vec<PathBuf> = fs::read_dir(crate_dir().join("golden"))
            .expect("golden")
            .map(|e| e.expect("entry").path())
            .collect();
        versions.sort_by_key(|v| {
            v.file_name()
                .and_then(|n| n.to_str()?.strip_prefix('v')?.parse::<u32>().ok())
        });
        for version in versions {
            let name = version.display().to_string();
            let mut found = BTreeMap::<String, BTreeSet<String>>::new();
            for file in fs::read_dir(&version).expect("version") {
                let text = fs::read_to_string(file.expect("file").path()).expect("fixture");
                let fixture: Value = serde_json::from_str(&text).expect("JSON");
                details(&fixture, &mut found);
            }
            for (kind, paths) in found {
                recorded
                    .entry(kind)
                    .or_insert_with(|| (name.clone(), paths));
            }
        }
        for (kind, paths) in &now {
            let (version, frozen) = recorded
                .get(kind)
                .unwrap_or_else(|| panic!("no recorded version holds {kind}"));
            assert_eq!(
                paths, frozen,
                "{kind} has other fields than in {version}: add a new member instead"
            );
        }
    }

    /// The field paths a schema node holds, as `a`, `a.b`, and `a[].b`, through `$ref`s.
    fn schema_paths(
        defs: &serde_json::Map<String, Value>,
        node: &Value,
        prefix: &str,
        out: &mut BTreeSet<String>,
    ) {
        if let Some(r) = node["$ref"].as_str() {
            let def = &defs[r.trim_start_matches("#/$defs/")];
            schema_paths(defs, def, prefix, out);
        }
        for member in node["anyOf"].as_array().into_iter().flatten() {
            schema_paths(defs, member, prefix, out);
        }
        if node["type"] == "array" {
            schema_paths(defs, &node["items"], &format!("{prefix}[]"), out);
        }
        for (key, field) in node["properties"].as_object().into_iter().flatten() {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            out.insert(path.clone());
            schema_paths(defs, field, &path, out);
        }
    }

    /// The field paths of every request detail in a fixture, by kind.
    fn details(value: &Value, found: &mut BTreeMap<String, BTreeSet<String>>) {
        fn paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
            match value {
                Value::Object(o) => {
                    for (key, field) in o {
                        let path = if prefix.is_empty() {
                            key.clone()
                        } else {
                            format!("{prefix}.{key}")
                        };
                        out.insert(path.clone());
                        paths(field, &path, out);
                    }
                }
                Value::Array(items) => {
                    for item in items {
                        paths(item, &format!("{prefix}[]"), out);
                    }
                }
                _ => {}
            }
        }
        match value {
            Value::Object(o) => {
                for (key, field) in o {
                    if key == "detail"
                        && let Some(kind) = field["kind"].as_str()
                    {
                        let entry = found.entry(kind.into()).or_default();
                        paths(field, "", entry);
                        entry.remove("kind");
                    }
                    details(field, found);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| details(item, found)),
            _ => {}
        }
    }

    /// Every case, every union member, and every enum value appears in some fixture, so the
    /// round trip exercises all of them in every language.
    #[test]
    fn the_fixtures_cover_every_case_kind_and_value() {
        let fixtures = fixtures::all();
        let used: BTreeSet<Case> = fixtures
            .iter()
            .flat_map(|f| f.cases.iter().copied())
            .collect();
        let missing: Vec<&str> = Case::ALL
            .iter()
            .filter(|c| !used.contains(c))
            .map(|c| c.name())
            .collect();
        assert!(missing.is_empty(), "no fixture covers {missing:?}");

        let schema = client_contract::schema();
        let seen = seen(&schema);
        let mut kinds = coverage::Schema::new(&schema).kinds();
        // No frame holds a close reason. `cases.json` covers each one (`tests/integration/cases.rs`).
        kinds.retain(|kind| !kind.starts_with("CloseReason."));
        let uncovered: Vec<&String> = kinds.difference(&seen.kinds).collect();
        assert!(
            !kinds.is_empty() && uncovered.is_empty(),
            "no fixture holds {uncovered:?}"
        );
    }

    /// Every integer field holds its lowest and its highest value in some fixture, and so does
    /// the Uint64. A change that narrows the range then fails the compatibility gate.
    #[test]
    fn the_fixtures_hold_the_bounds_of_every_integer() {
        let schema = client_contract::schema();
        let seen = seen(&schema);
        let missing: Vec<String> = coverage::Schema::new(&schema)
            .integer_bounds()
            .into_iter()
            .flat_map(|(field, bounds)| {
                let held = seen.integers.get(&field).cloned().unwrap_or_default();
                bounds
                    .into_iter()
                    .filter(move |b| !held.contains(b))
                    .map(move |b| format!("{field} = {b}"))
            })
            .chain(
                ["0", "18446744073709551615"]
                    .into_iter()
                    .filter(|b| !seen.uint64s.contains(*b))
                    .map(|b| format!("Uint64 = {b}")),
            )
            .collect();
        assert!(missing.is_empty(), "no fixture holds {missing:?}");
    }

    /// Two unions that share a tag are covered apart.
    #[test]
    fn coverage_names_each_kind_with_its_type() {
        let member = |tag: &str| json!({ "type": "object", "properties": { "kind": { "type": "string", "const": tag } }, "required": ["kind"] });
        let open = json!({ "type": "object", "additionalProperties": true });
        let schema = json!({ "$defs": {
            "Root": { "type": "object", "properties": { "a": { "$ref": "#/$defs/A" }, "b": { "$ref": "#/$defs/B" } } },
            "A": { "anyOf": [member("bot"), open.clone()] },
            "B": { "anyOf": [member("bot"), member("person"), open] },
        } });
        let schema = coverage::Schema::new(&schema);
        let mut seen = coverage::Seen::default();
        schema.walk(
            "Root",
            &json!({ "a": { "kind": "bot" }, "b": { "kind": "person" } }),
            &mut seen,
        );
        let uncovered: Vec<String> = schema.kinds().difference(&seen.kinds).cloned().collect();
        assert_eq!(uncovered, ["B.bot"]);
    }

    /// What every fixture holds.
    fn seen(schema: &Value) -> coverage::Seen {
        let schema = coverage::Schema::new(schema);
        let mut seen = coverage::Seen::default();
        for fixture in fixtures::all() {
            let root = match fixture.envelope {
                Envelope::Command => "CommandEnvelope",
                Envelope::Event => "EventEnvelope",
                Envelope::Reply => "ReplyEnvelope",
                Envelope::PairRequest => "PairRequest",
                Envelope::SessionRequest => "SessionRequest",
                Envelope::PairAnswer => "PairAnswer",
                Envelope::EntryRefused => "EntryRefused",
                Envelope::FileRequest => "FileRequest",
            };
            schema.walk(root, &fixture.json, &mut seen);
        }
        seen
    }

    /// A name the fixtures give to something unknown can never become a real kind, value, or
    /// field, so a recorded fixture keeps meaning "unknown" when the contract grows. Every real
    /// name is camelCase: serde writes it so, and the generator refuses anything else. Every
    /// unknown name starts with `x-unknown-`.
    #[test]
    fn unknown_names_in_the_fixtures_can_never_become_real() {
        let schema = client_contract::schema();
        let kinds: Vec<String> = coverage::Schema::new(&schema)
            .kinds()
            .into_iter()
            .filter_map(|k| Some(k.split_once('.')?.1.to_string()))
            .collect();
        let camel_case = |name: &str| {
            name.starts_with(|c: char| c.is_ascii_lowercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric())
        };
        let odd: Vec<&String> = kinds.iter().filter(|k| !camel_case(k)).collect();
        assert!(
            odd.is_empty(),
            "kinds and values that are not camelCase: {odd:?}"
        );

        let mut unknown = Vec::new();
        for fixture in fixtures::all() {
            let decoded = Decoded::read(fixture.envelope.name(), &fixture.json)
                .unwrap_or_else(|e| panic!("{e}"));
            let label = decoded.label();
            unknown.extend(
                label
                    .split(' ')
                    .filter_map(|t| t.strip_prefix('?'))
                    .map(String::from),
            );
            let written = decoded.encode().unwrap_or_else(|e| panic!("{e}"));
            dropped_keys(&fixture.json, &written, &mut unknown);
        }
        let real: Vec<&String> = unknown
            .iter()
            .filter(|name| !name.starts_with(fixtures::UNKNOWN))
            .collect();
        assert!(
            !unknown.is_empty() && real.is_empty(),
            "unknown names a contract could use: {real:?}"
        );
    }

    /// The keys in `read` that `written` does not have: the fields the contract does not know.
    fn dropped_keys(read: &Value, written: &Value, into: &mut Vec<String>) {
        match (read, written) {
            (Value::Object(r), Value::Object(w)) => {
                for (key, value) in r {
                    match w.get(key) {
                        Some(kept) => dropped_keys(value, kept, into),
                        None => into.push(key.clone()),
                    }
                }
            }
            (Value::Array(r), Value::Array(w)) => {
                r.iter().zip(w).for_each(|(r, w)| dropped_keys(r, w, into));
            }
            _ => {}
        }
    }

    /// A fixture the current Rust cannot decode is reported for every language that cannot
    /// decode it either, not for Rust alone.
    #[test]
    fn clients_are_checked_even_when_rust_cannot_decode() {
        let root =
            std::env::temp_dir().join(format!("client-contract-verify-{}", std::process::id()));
        let golden = root.join("golden/v1");
        let client = root.join("ts/v1");
        fs::create_dir_all(&golden).unwrap_or_default();
        fs::create_dir_all(&client).unwrap_or_default();
        let manifest = json!({ "fixtures": { "old": { "envelope": "event", "label": "messageDelta", "cases": [] } } });
        let write =
            |path: PathBuf, value: Value| fs::write(path, value.to_string()).unwrap_or_default();
        // Every version up to the current one must exist. Only v1 holds a fixture here.
        for version in (1..=CONTRACT_VERSION).skip(1) {
            let dir = root.join(format!("golden/v{version}"));
            fs::create_dir_all(&dir).unwrap_or_default();
            write(dir.join("manifest.json"), json!({ "fixtures": {} }));
        }
        write(golden.join("manifest.json"), manifest);
        write(
            golden.join("old.json"),
            json!({ "seq": "1", "at": "2026-12-19T10:00:00Z", "event": { "type": "messageDelta", "chunk": "x" } }),
        );
        write(
            client.join("labels.json"),
            json!({ "old": "error: $.event: missing field delta" }),
        );

        let report = verify(&root.join("golden"), &[("ts".into(), root.join("ts"))]);
        fs::remove_dir_all(&root).unwrap_or_default();
        let failures = report.map(|r| r.failures).unwrap_or_else(|e| vec![e]);
        assert_eq!(failures.len(), 2, "{failures:#?}");
        assert!(failures[0].starts_with("FAIL rust v1/old"), "{failures:#?}");
        assert!(
            failures[1]
                .starts_with("FAIL ts v1/old: decodes to `error: $.event: missing field delta`"),
            "{failures:#?}"
        );
    }

    #[test]
    fn holds_allows_extra_fields_and_nothing_else() {
        let read = json!({ "a": 1, "b": [{ "c": null }] });
        assert!(holds(
            &json!({ "a": 1, "b": [{ "c": null, "d": 2 }], "e": 3 }),
            &read
        ));
        assert!(
            !holds(&json!({ "a": 1, "b": [{}] }), &read),
            "null turned into absent"
        );
        assert!(
            !holds(&json!({ "a": "1", "b": [{ "c": null }] }), &read),
            "number turned into string"
        );
        assert!(
            !holds(&json!({ "b": [{ "c": null }] }), &read),
            "field lost"
        );
    }
}
