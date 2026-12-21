//! The bounds of the rule, where a hostile client through a socket is too slow to sweep them.

use super::*;

fn nested(depth: usize) -> Vec<u8> {
    let mut body = br#"{"metadata":{"user_id":"#.to_vec();
    // The body and `metadata` are two levels; the rest are arrays.
    body.extend(std::iter::repeat_n(b'[', depth - 2));
    body.extend(std::iter::repeat_n(b']', depth - 2));
    body.extend_from_slice(b"}}");
    body
}

#[test]
fn nesting_is_bounded_at_its_limit() {
    let policy = ModelPolicy::default();
    // `user_id` is a scalar, so an allowed depth is refused for its shape, not its depth.
    assert_eq!(
        body(&policy, &nested(MAX_JSON_DEPTH)),
        Err(Stop::Refused(Refusal::Shape { place: "metadata" }))
    );
    assert_eq!(
        body(&policy, &nested(MAX_JSON_DEPTH + 1)),
        Err(Stop::Refused(Refusal::TooDeep))
    );
}

#[test]
fn values_are_bounded_at_their_limit() {
    let policy = ModelPolicy::default();
    // The body, the list, and its items.
    let list = |items: usize| {
        let mut text = String::from(r#"{"stop_sequences":["#);
        text.push_str(&vec!["0"; items].join(","));
        text.push_str("]}");
        text.into_bytes()
    };
    assert_eq!(body(&policy, &list(MAX_JSON_VALUES - 2)), Ok(None));
    assert_eq!(
        body(&policy, &list(MAX_JSON_VALUES - 1)),
        Err(Stop::Refused(Refusal::TooManyValues))
    );
}

#[test]
fn a_compact_body_is_forwarded_as_sent_and_any_other_is_written() {
    let policy = ModelPolicy::default();
    for sent in [
        r#"{}"#,
        r#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":"é \"q\" \\ \n"}]}"#,
        r#"{"temperature":0.7,"top_k":-1}"#,
    ] {
        assert_eq!(body(&policy, sent.as_bytes()), Ok(None), "{sent}");
    }
    for (sent, written) in [
        (r#"{ }"#, r#"{}"#),
        ("{\"model\":\"m\"}\n", r#"{"model":"m"}"#),
        (r#"{"max_tokens":1e3}"#, r#"{"max_tokens":1000.0}"#),
        (r#"{"max_tokens":1.50}"#, r#"{"max_tokens":1.5}"#),
        (r#"{"model":"\/"}"#, r#"{"model":"/"}"#),
    ] {
        let out = body(&policy, sent.as_bytes()).expect(sent);
        assert_eq!(out.as_deref(), Some(written.as_bytes()), "{sent}");
    }
}

#[test]
fn a_number_written_anew_grows_by_at_most_its_bound() {
    // Every number token of up to five bytes.
    let alphabet = b"0123456789eE.-+";
    let mut tokens: Vec<Vec<u8>> = vec![Vec::new()];
    let mut widest = 0;
    for _ in 0..5 {
        tokens = tokens
            .iter()
            .flat_map(|t| alphabet.iter().map(move |c| [t.as_slice(), &[*c]].concat()))
            .collect();
        for token in &tokens {
            let sent = [b"[".as_slice(), token, b"]"].concat();
            if let Ok(value) = json::parse(&sent)
                && let Ok(Some(out)) = json::written(&value, &sent, usize::MAX)
            {
                widest = widest.max(out.len().saturating_sub(sent.len()));
            }
        }
    }
    assert!(widest <= json::NUMBER_GROWTH, "{widest}");
    // The longest a number is written: a million f64 bit patterns spread over the whole range,
    // and the integers at the ends of 64 bits.
    let mut bits: u64 = 0x9e37_79b9_7f4a_7c15;
    let longest = (0..1_000_000)
        .filter_map(|_| {
            bits = bits
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let n = f64::from_bits(bits);
            n.is_finite()
                .then(|| serde_json::to_string(&n).expect("number").len())
        })
        .chain([i64::MIN.to_string().len(), u64::MAX.to_string().len()])
        .max()
        .expect("lengths");
    assert_eq!(longest, json::NUMBER_GROWTH + 1);
}

#[test]
fn a_body_written_anew_past_the_cap_is_too_large() {
    let policy = ModelPolicy::default();
    // Four bytes each, eighteen once written anew.
    let numbers = vec!["1e15"; 1000].join(",");
    let sent = format!(r#"{{"stop_sequences":[{numbers}]}}"#);
    let value = json::parse(sent.as_bytes()).expect("json");
    let grown = json::written(&value, sent.as_bytes(), usize::MAX)
        .expect("written")
        .expect("anew");
    assert_eq!(grown.len(), sent.len() + 14 * 1000);
    assert_eq!(
        json::written(&value, sent.as_bytes(), grown.len()),
        Ok(Some(grown.clone()))
    );
    assert_eq!(
        json::written(&value, sent.as_bytes(), grown.len() - 1),
        Err(json::TooLarge)
    );
    assert!(body(&policy, sent.as_bytes()).is_ok());
}

#[test]
fn the_largest_judgment_fits_the_process_budget() {
    let largest = cost(crate::MAX_MODEL_BODY);
    assert!(largest <= crate::JUDGING_BUDGET, "{largest}");
    assert!(u32::try_from(largest).is_ok());
    // Two of the largest at once.
    assert!(2 * largest <= crate::JUDGING_BUDGET, "{largest}");
}

#[test]
fn every_name_a_refusal_can_carry_is_the_exits_own() {
    for name in REFUSED_NAMES
        .iter()
        .chain(BETAS)
        .chain(REFUSED_BETAS)
        .chain(["mcp_servers", "tool_result", "input_schema", "url"].iter())
    {
        assert_eq!(known(name), *name);
    }
    for name in [
        "",
        "MCP_SERVERS",
        "web_search_20990101",
        "a\u{0}b",
        "unknown-x",
    ] {
        assert_eq!(known(name), "unknown", "{name:?}");
    }
}

#[test]
fn the_beta_sets_do_not_overlap() {
    for tool in ServerTool::ALL {
        for beta in tool.betas() {
            assert!(!BETAS.contains(beta), "{beta} is open by default");
        }
    }
    for beta in REFUSED_BETAS {
        assert!(!BETAS.contains(beta), "{beta} is on both lists");
    }
}

/// A beta and the field or type it turns on are allowed together or not at all.
#[test]
fn each_beta_comes_with_what_it_turns_on() {
    // The server tool types that need a beta, and the beta: opening the tool opens both.
    for (kind, beta) in [
        ("web_search_20250305", "web-search-2025-03-05"),
        ("web_fetch_20250910", "web-fetch-2025-09-10"),
        ("code_execution_20250522", "code-execution-2025-05-22"),
        ("tool_search_tool_regex", "tool-search-tool-2025-10-19"),
        ("tool_search_tool_bm25", "tool-search-tool-2025-10-19"),
    ] {
        let variant = grammar::SERVER_TOOLS
            .variants
            .iter()
            .find(|v| v.tag == kind)
            .expect(kind);
        let Gate::Server(tool) = variant.gate else {
            panic!("{kind} is not gated on a server tool");
        };
        assert!(tool.betas().contains(&beta), "{kind} without {beta}");
    }
    // Betas that change only how the answer comes back are open; the one whose field neither
    // the reference nor a real call shows is refused, and so is a tool given by definition.
    for open in [
        "fine-grained-tool-streaming-2025-05-14",
        "token-efficient-tools-2025-02-19",
    ] {
        assert!(BETAS.contains(&open), "{open}");
    }
    for shut in ["prompt-caching-scope-2026-01-05", "inline-tools-2026-09-15"] {
        assert!(REFUSED_BETAS.contains(&shut), "{shut}");
    }
    assert!(REFUSED_NAMES.contains(&"tool_definition"));
    assert!(REFUSED_NAMES.contains(&"diagnostics"));
}

#[test]
fn server_tool_names_belong_to_one_tool_each() {
    let (mut types, mut uses) = (HashSet::new(), HashSet::new());
    for variant in grammar::SERVER_TOOLS.variants {
        let kind = variant.tag;
        assert!(types.insert(kind), "{kind} twice");
        assert!(
            !CLIENT_TOOLS.variants.iter().any(|v| v.tag == kind),
            "{kind} is also a client tool"
        );
    }
    for tool in ServerTool::ALL {
        for name in tool.uses() {
            assert!(uses.insert(*name), "{name} twice");
            assert!(
                grammar::SERVER_TOOL_NAMES.contains(name),
                "{name} is not a server tool name"
            );
        }
    }
}

/// Bodies at [`MAX_MODEL_BODY`](crate::MAX_MODEL_BODY), each judged as a model call is.
fn bodies_at_the_cap() -> Vec<(&'static str, Vec<u8>)> {
    let cap = crate::MAX_MODEL_BODY;
    let head = r#"{"model":"m","max_tokens":1,"messages":[{"role":"user","content":["#;
    let image_open =
        r#"{"type":"image","source":{"type":"base64","media_type":"image/png","data":""#;
    let image_close = r#""}}]}]}"#;
    let mut image = format!("{head}{image_open}").into_bytes();
    image.extend(std::iter::repeat_n(
        b'A',
        cap - image.len() - image_close.len(),
    ));
    image.extend_from_slice(image_close.as_bytes());

    // Text blocks of 400 bytes: as many values as the cap on values allows at this size.
    let block = format!(r#"{{"type":"text","text":"{}"}},"#, "a".repeat(400));
    let mut text = head.as_bytes().to_vec();
    while text.len() + block.len() + 64 < cap {
        text.extend_from_slice(block.as_bytes());
    }
    let last = r#"{"type":"text","text":""}]}]}"#;
    let pad = cap - text.len() - last.len();
    text.extend_from_slice(
        format!(r#"{{"type":"text","text":"{}"}}]}}]}}"#, "a".repeat(pad)).as_bytes(),
    );

    // The image body with a space after its first brace and one byte less of image: judged,
    // then written anew.
    let mut spaced = image.clone();
    spaced.remove(spaced.len() - image_close.len() - 1);
    spaced.insert(1, b' ');
    let mut text_spaced = text.clone();
    text_spaced.remove(text_spaced.len() - 8);
    text_spaced.insert(1, b' ');
    vec![
        ("one image", image),
        ("text blocks", text),
        ("image, rewritten", spaced),
        ("text blocks, rewritten", text_spaced),
    ]
}

#[test]
#[ignore = "a measurement, not a check: cargo test --release -p node --lib cost_at_the_cap -- --ignored --nocapture"]
fn cost_at_the_cap() {
    let policy = ModelPolicy::default();
    let bodies = bodies_at_the_cap();
    let mut times: Vec<Vec<std::time::Duration>> = vec![Vec::new(); bodies.len()];
    // Seven rounds, the shapes alternating, so warm-up and drift favor none.
    for _ in 0..7 {
        for (i, (what, bytes)) in bodies.iter().enumerate() {
            let start = std::time::Instant::now();
            let judged = std::hint::black_box(body(&policy, std::hint::black_box(bytes)));
            times[i].push(start.elapsed());
            let written = judged.unwrap_or_else(|stop| panic!("{what}: {stop:?}"));
            assert!(
                written.as_ref().is_none_or(|w| w.len() + 2 >= bytes.len()),
                "{what}"
            );
        }
    }
    for ((what, bytes), mut runs) in bodies.iter().zip(times) {
        runs.sort();
        eprintln!(
            "{what}: {} bytes, median {:?}, range {:?} to {:?}, 7 runs",
            bytes.len(),
            runs[3],
            runs[0],
            runs[6]
        );
    }
}
