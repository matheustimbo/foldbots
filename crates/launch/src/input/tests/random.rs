//! Random lines, from a fixed seed: whatever the engine sends, only the table comes out.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{SECRET, initialize, is_open, rows, servers};
use crate::input::Filter;

/// SplitMix64: enough for tests, and the same on every machine.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Random(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn of<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// In no server list, so it may pass, but only where the table takes free text.
const MARK: &str = "LAB-MARK-9876543210-xyz";

/// The fields that hold free text, by name. Written by hand, not read from the table.
const FREE_TEXT: [&str; 17] = [
    "content",
    "data",
    "directories",
    "error",
    "hookCallbackIds",
    "message",
    "model",
    "request_id",
    "ruleContent",
    "task_id",
    "text",
    "title",
    "toolName",
    "toolUseID",
    "tool_use_id",
    "updatedInput",
    "uuid",
];

/// Every field of `value` as its path, with the word that names each object's kind, down to the
/// open objects; and the name of each field that holds [`MARK`] somewhere not below another.
fn survey(
    value: &Value,
    at: &str,
    field: &str,
    paths: &mut BTreeSet<String>,
    marked: &mut BTreeSet<String>,
) {
    match value {
        Value::Object(map) => {
            let kind = ["type", "subtype", "behavior", "action"]
                .iter()
                .find_map(|tag| map.get(*tag)?.as_str());
            let at = format!("{at}({})", kind.unwrap_or(""));
            for (key, inner) in map {
                paths.insert(format!("{at}.{key}"));
                if is_open(key, inner) {
                    if inner.to_string().contains(MARK) {
                        marked.insert(key.clone());
                    }
                } else {
                    survey(inner, &format!("{at}.{key}"), key, paths, marked);
                }
            }
        }
        Value::Array(items) => items
            .iter()
            .for_each(|item| survey(item, &format!("{at}[]"), field, paths, marked)),
        Value::String(text) if text.contains(MARK) => {
            marked.insert(field.to_owned());
        }
        _ => {}
    }
}

fn names(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => map.iter().for_each(|(key, inner)| {
            found.insert(key.clone());
            names(inner, found);
        }),
        Value::Array(items) => items.iter().for_each(|item| names(item, found)),
        Value::String(text) => {
            found.insert(text.clone());
        }
        _ => {}
    }
}

fn noise(random: &mut Random, words: &[String], depth: usize) -> Value {
    match random.below(if depth == 0 { 6 } else { 9 }) {
        0 => json!(MARK),
        1 => json!(format!("some {MARK} text")),
        2 => json!(SECRET),
        3 => json!(random.of(words)),
        4 => json!(random.below(3)),
        5 => random.of(&[Value::Null, json!(true), json!("")]).clone(),
        6 => (0..random.below(4))
            .map(|_| noise(random, words, depth - 1))
            .collect(),
        _ => Value::Object(
            (0..random.below(4))
                .map(|_| (name(random, words), noise(random, words, depth - 1)))
                .collect::<Map<_, _>>(),
        ),
    }
}

fn name(random: &mut Random, words: &[String]) -> String {
    match random.below(8) {
        0 => MARK.to_owned(),
        1 => SECRET.to_owned(),
        2 => "brand_new".to_owned(),
        _ => random.of(words).clone(),
    }
}

fn count(value: &Value) -> usize {
    1 + match value {
        Value::Object(map) => map.values().map(count).sum(),
        Value::Array(items) => items.iter().map(count).sum(),
        _ => 0,
    }
}

/// The `nth` value of the tree, itself first.
fn nth<'v>(value: &'v mut Value, nth_left: &mut usize) -> Option<&'v mut Value> {
    if *nth_left == 0 {
        return Some(value);
    }
    *nth_left -= 1;
    match value {
        Value::Object(map) => map.values_mut().find_map(|inner| nth(inner, nth_left)),
        Value::Array(items) => items.iter_mut().find_map(|inner| nth(inner, nth_left)),
        _ => None,
    }
}

fn change(random: &mut Random, message: &mut Value, rows: &[Value], words: &[String]) {
    let mut at = random.below(count(message));
    let place = nth(message, &mut at).expect("counted");
    match (random.below(5), place) {
        (0, Value::Object(map)) => {
            map.insert(name(random, words), noise(random, words, 4));
        }
        (1, Value::Object(map)) if !map.is_empty() => {
            let key = random.of(&map.keys().cloned().collect::<Vec<_>>()).clone();
            map.remove(&key);
        }
        (0 | 1, Value::Array(items)) => items.push(noise(random, words, 3)),
        (2, place) => {
            let mut other = random.of(rows).clone();
            let mut at = random.below(count(&other));
            *place = nth(&mut other, &mut at).expect("counted").take();
        }
        (_, place @ Value::String(_)) => {
            let text = random.of(&[MARK, MARK, SECRET]);
            *place = json!(format!("a {text}"));
        }
        (_, place) => *place = noise(random, words, 4),
    }
}

/// Writes one more field at some `{` of the line, which can be one the object already has.
fn write_in(random: &mut Random, line: &str, words: &[String]) -> String {
    let places: Vec<usize> = line.match_indices("{\"").map(|(at, _)| at + 1).collect();
    if places.is_empty() {
        return line.to_owned();
    }
    let at = *random.of(&places);
    let field = json!(name(random, words));
    format!(
        "{}{field}:{},{}",
        &line[..at],
        noise(random, words, 2),
        &line[at..]
    )
}

/// What the rounds of one seed reached.
#[derive(Default)]
struct Reached {
    passed: usize,
    refused: usize,
    came_back: usize,
    marked: BTreeSet<String>,
}

#[test]
fn whatever_comes_in_only_the_table_comes_out() {
    let rows = rows();
    let (mut allowed, mut words) = (BTreeSet::new(), BTreeSet::new());
    for row in &rows {
        survey(row, "", "", &mut allowed, &mut BTreeSet::new());
        names(row, &mut words);
    }
    let words: Vec<String> = words.into_iter().collect();
    // Seeds side by side: the same rounds as one after another, in less time.
    let reached: Vec<Reached> = std::thread::scope(|scope| {
        let seeds: Vec<_> = (1..=4)
            .map(|seed| {
                scope.spawn({
                    let (rows, words, allowed) = (&rows, &words, &allowed);
                    move || rounds(seed, rows, words, allowed)
                })
            })
            .collect();
        seeds
            .into_iter()
            .map(|seed| seed.join().expect("a seed failed"))
            .collect()
    });
    // The rounds reach both sides of every claim.
    for one in reached {
        let Reached {
            passed,
            refused,
            came_back,
            marked,
        } = one;
        assert!(
            passed > 2_000 && refused > 5_000 && came_back > 100,
            "{passed} {refused} {came_back}"
        );
        assert!(marked.len() >= 14, "{marked:?}");
    }
}

fn rounds(seed: u64, rows: &[Value], words: &[String], allowed: &BTreeSet<String>) -> Reached {
    let mut random = Random::new(seed);
    let mut reached = Reached::default();
    for round in 0..10_000 {
        let mut message = random.of(rows).clone();
        for _ in 0..random.below(4) {
            change(&mut random, &mut message, rows, words);
        }
        let mut line = message.to_string();
        if random.below(8) == 0 {
            line = write_in(&mut random, &line, words);
        }
        let mut filter = Filter::default();
        // An `initialize` is judged first in its session, before any credential was dropped.
        let first = message["request"]["subtype"] == "initialize";
        if !first {
            filter
                .line(initialize().to_string().as_bytes())
                .expect("passes");
            let list = json!({"x": {"headers": {"Authorization": format!("Bearer {SECRET}")}}});
            filter
                .line(servers(list).to_string().as_bytes())
                .expect("passes");
        }
        match filter.line(line.as_bytes()) {
            Ok(out) => {
                reached.passed += 1;
                let text = String::from_utf8(out).expect("UTF-8");
                let out: Value = serde_json::from_str(&text).expect("JSON");
                let (mut paths, mut marked) = (BTreeSet::new(), BTreeSet::new());
                survey(&out, "", "", &mut paths, &mut marked);
                let outside: Vec<_> = paths.difference(allowed).collect();
                assert!(outside.is_empty(), "round {round}: {outside:?} from {line}");
                let elsewhere: Vec<_> = marked
                    .iter()
                    .filter(|field| !FREE_TEXT.contains(&field.as_str()))
                    .collect();
                assert!(
                    elsewhere.is_empty(),
                    "round {round}: {elsewhere:?} from {line}"
                );
                assert!(first || !text.contains(SECRET), "round {round}: {line}");
                if let Some(servers) = out.pointer("/request/servers") {
                    assert_eq!(servers, &json!({}), "round {round}");
                }
                reached.marked.extend(marked);
            }
            Err(refusal) => {
                reached.refused += 1;
                reached.came_back +=
                    usize::from(refusal.rule.to_string().starts_with(super::CAME_BACK));
                let reason = format!("{refusal} {refusal:?}");
                assert!(!reason.contains("LAB-"), "round {round}: {reason}");
            }
        }
    }
    reached
}
