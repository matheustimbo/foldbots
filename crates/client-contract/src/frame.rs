//! What every reader checks on a whole frame and on an unknown union member, the same in Rust,
//! TypeScript, and Dart.
//!
//! JSON parsers disagree at the edges: TypeScript and Dart keep a lone surrogate that Rust
//! refuses, read `1e400` as infinity, and nest as deep as the stack allows, while Rust stops at
//! 127 levels. These rules decide each edge once:
//!
//! - **Depth.** A frame nests at most [`FRAME_DEPTH_MAX`] objects and arrays, the envelope
//!   included.
//! - **Numbers.** A number is read by its value: `1`, `1.0`, `1e0` and `-0` are the same whole
//!   number, which every writer spells `1` or `0`. A number that is not finite is refused.
//! - **Text.** Every string and every key is Unicode. Rust's parser refuses a lone surrogate, and
//!   the other languages check for one.
//!
//! An unknown union member is kept as it arrived, within its union's [`UnknownBound`]: a depth,
//! a weight, and only whole numbers TypeScript holds exactly. The bound is a promise both ways: a
//! newer contract never adds a member that an older reader would refuse for its size.

use crate::bounds::{FRAME_DEPTH_MAX, SAFE_INTEGER_MAX, UnknownBound};
use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer, Error};
use serde_json::{Map, Number, Value};

/// Reads a whole frame: checks it, then decodes its fields. Every envelope reads through here,
/// whatever parser feeds it, so the rules hold for a frame read straight from text too. A key
/// that appears twice keeps its last value, as in TypeScript and Dart.
pub(crate) fn read_root<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<T, D::Error> {
    let mut value = Value::deserialize(d)?;
    check_frame(&mut value).map_err(D::Error::custom)?;
    serde_json::from_value(value).map_err(D::Error::custom)
}

/// Checks a whole frame, and writes each whole number that arrived as a float (`1.0`, `-0`)
/// as the integer it is.
pub(crate) fn check_frame(value: &mut Value) -> Result<(), String> {
    walk(value, 1)
}

/// Checks an unknown member against its union's bound. The member itself is at depth 1.
pub(crate) fn check_unknown(
    fields: &mut Map<String, Value>,
    bound: UnknownBound,
) -> Result<(), String> {
    let mut weight = 1;
    let mut add = |n: usize| {
        weight += n;
        if weight > bound.weight {
            Err(format!("an unknown member weighs at most {}", bound.weight))
        } else {
            Ok(())
        }
    };
    for (key, value) in fields.iter_mut() {
        add(key.chars().count())?;
        visit_unknown(value, 2, bound, &mut add)?;
    }
    Ok(())
}

fn visit_unknown(
    value: &mut Value,
    depth: usize,
    bound: UnknownBound,
    add: &mut impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    add(1)?;
    match value {
        Value::String(s) => add(s.chars().count()),
        Value::Number(n) => {
            normalize(n);
            match n.as_i64() {
                Some(i) if i.unsigned_abs() <= SAFE_INTEGER_MAX => Ok(()),
                _ => Err(format!(
                    "an unknown member holds only whole numbers from -{SAFE_INTEGER_MAX} to {SAFE_INTEGER_MAX}, got {n}"
                )),
            }
        }
        Value::Array(items) => {
            nest(depth, bound.depth, "an unknown member")?;
            items
                .iter_mut()
                .try_for_each(|item| visit_unknown(item, depth + 1, bound, add))
        }
        Value::Object(fields) => {
            nest(depth, bound.depth, "an unknown member")?;
            fields.iter_mut().try_for_each(|(key, item)| {
                add(key.chars().count())?;
                visit_unknown(item, depth + 1, bound, add)
            })
        }
        Value::Null | Value::Bool(_) => Ok(()),
    }
}

fn nest(depth: usize, max: usize, what: &str) -> Result<(), String> {
    if depth > max {
        Err(format!(
            "{what} nests at most {max} levels of objects and arrays"
        ))
    } else {
        Ok(())
    }
}

fn walk(value: &mut Value, depth: usize) -> Result<(), String> {
    match value {
        Value::Number(n) => {
            normalize(n);
            Ok(())
        }
        Value::Array(items) => {
            nest(depth, FRAME_DEPTH_MAX, "a frame")?;
            items.iter_mut().try_for_each(|item| walk(item, depth + 1))
        }
        Value::Object(fields) => {
            nest(depth, FRAME_DEPTH_MAX, "a frame")?;
            fields
                .values_mut()
                .try_for_each(|item| walk(item, depth + 1))
        }
        Value::Null | Value::Bool(_) | Value::String(_) => Ok(()),
    }
}

/// A float that holds a whole number within the safe range becomes that integer, as TypeScript
/// reads it. serde_json refuses a number that is not finite while it parses.
fn normalize(n: &mut Number) {
    if let Some(f) = n.as_f64().filter(|_| n.is_f64())
        && f.fract() == 0.0
        && f.abs() <= SAFE_INTEGER_MAX as f64
    {
        // In range, so the cast is exact. -0.0 becomes 0.
        *n = Number::from(f as i64);
    }
}
