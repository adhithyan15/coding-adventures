//! Independent conformance checks for the bounded historical Web profile.
//!
//! The HTTP oracle below is intentionally a tiny framing model: it does not
//! call the production encoder/parser to decide whether a wire value is valid.
//! HTML fixtures are compared structurally, while tree integrity is checked
//! with an iterative graph walk so the verifier itself tolerates deep trees.

use coding_adventures_historical_web::{
    decode_http09_response, encode_http09_request, parse_html2_paragraphs_1995,
    parse_html_tags_1992, parse_http09_request, Html2ParagraphsError, HtmlDocument, HtmlNodeKind,
    Http09Address, Http09RequestError, Http09ResponseError,
};
use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target, CoverageBitmap, FuzzOptions, FuzzOutcome,
};
use coding_adventures_test_bootstrap::pbt::{check_property_with, shrink_bytes, Gen, PbtOptions};
use coding_adventures_test_bootstrap::Limits;
use coding_adventures_test_bootstrap::Verdict;
use serde_json::{json, Value};
use std::collections::VecDeque;

const FIXTURE: &str = "../../../specs/fixtures/historical-web-v1/vectors.json";

fn fixture() -> Value {
    let raw = std::fs::read_to_string(FIXTURE).expect("shared fixture must be readable");
    serde_json::from_str(&raw).expect("shared fixture must be valid JSON")
}

fn hex_bytes(raw: &str) -> Vec<u8> {
    let (pairs, remainder) = raw.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty(), "odd-length fixture hex: {raw}");
    pairs
        .iter()
        .map(|pair| {
            let digit = |b: u8| match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => panic!("invalid hex byte in {raw}"),
            };
            digit(pair[0]) * 16 + digit(pair[1])
        })
        .collect()
}

fn children(kind: &HtmlNodeKind) -> &[usize] {
    match kind {
        HtmlNodeKind::Text(_) => &[],
        HtmlNodeKind::Element { children, .. } => children,
    }
}

/// A JSON-shaped independent view of the public arena, preserving valueless
/// attributes as JSON null and retaining the child order.
fn node_json(doc: &HtmlDocument, id: usize) -> Value {
    match &doc.nodes[id].kind {
        HtmlNodeKind::Text(text) => json!(text),
        HtmlNodeKind::Element {
            tag,
            attributes,
            children,
        } => {
            let attrs: serde_json::Map<String, Value> = attributes
                .iter()
                .map(|a| {
                    (
                        a.name.clone(),
                        a.value.clone().map(Value::String).unwrap_or(Value::Null),
                    )
                })
                .collect();
            json!({
                "tag": tag,
                "attributes": attrs,
                "children": children.iter().map(|&child| node_json(doc, child)).collect::<Vec<_>>(),
            })
        }
    }
}

fn doc_json(doc: &HtmlDocument) -> Value {
    Value::Array(doc.roots.iter().map(|&id| node_json(doc, id)).collect())
}

fn assert_arena_well_formed(doc: &HtmlDocument) {
    let mut owners = vec![0usize; doc.nodes.len()];
    let mut seen = vec![false; doc.nodes.len()];
    let mut queue = VecDeque::new();
    for &root in &doc.roots {
        assert!(root < doc.nodes.len(), "root index out of bounds");
        owners[root] += 1;
        queue.push_back(root);
    }
    while let Some(id) = queue.pop_front() {
        assert!(!seen[id], "cycle or aliased child at node {id}");
        seen[id] = true;
        if let HtmlNodeKind::Element {
            tag, attributes, ..
        } = &doc.nodes[id].kind
        {
            assert!(!tag.is_empty());
            assert!(tag.bytes().all(|b| !b.is_ascii_uppercase()));
            let mut names = std::collections::HashSet::new();
            for attr in attributes {
                assert!(names.insert(&attr.name), "duplicate recognized attribute");
            }
        }
        for &child in children(&doc.nodes[id].kind) {
            assert!(child < doc.nodes.len(), "child index out of bounds");
            owners[child] += 1;
            queue.push_back(child);
        }
    }
    assert!(seen.iter().all(|x| *x), "unreachable arena node");
    assert!(
        owners.iter().all(|n| *n == 1),
        "each node has exactly one owner"
    );
}

#[test]
fn replay_every_shared_vector_and_fail_closed_on_missing_categories() {
    let v = fixture();
    let http = &v["http-0.9"];
    assert!(http["requests"].as_array().is_some_and(|x| !x.is_empty()));
    assert!(http["responses"].as_array().is_some_and(|x| !x.is_empty()));
    let docs = v["html-tags-1992"]
        .as_array()
        .expect("HTML vectors category");
    let exchanges = v["exchanges"]
        .as_array()
        .expect("exchange vectors category");
    assert!(!docs.is_empty() && !exchanges.is_empty());

    for tc in http["requests"].as_array().unwrap() {
        let address = tc["address"].as_str().expect("address string");
        let want = hex_bytes(tc["wire_hex"].as_str().expect("wire hex"));
        let address_value = Http09Address::new(address.to_owned()).unwrap();
        let lf_wire = [b"GET ".as_slice(), address.as_bytes(), b"\n"].concat();
        let crlf_wire = [b"GET ".as_slice(), address.as_bytes(), b"\r\n"].concat();
        assert!(
            want == lf_wire || want == crlf_wire,
            "fixture wire must match the shared LF/CRLF vector"
        );
        assert_eq!(
            encode_http09_request(&address_value),
            [b"GET ".as_slice(), address.as_bytes(), b"\r\n"].concat(),
            "encoder emits canonical CRLF even when fixture accepts LF: {tc}"
        );
        assert_eq!(
            parse_http09_request(&want).unwrap().as_str(),
            address,
            "{tc}"
        );
    }
    for address in http["invalid_addresses"].as_array().unwrap() {
        assert!(
            Http09Address::new(address.as_str().unwrap().to_owned()).is_err(),
            "{address}"
        );
    }
    for wire in http["invalid_request_hex"].as_array().unwrap() {
        assert!(
            parse_http09_request(&hex_bytes(wire.as_str().unwrap())).is_err(),
            "{wire}"
        );
    }
    for tc in http["responses"].as_array().unwrap() {
        assert_eq!(
            decode_http09_response(&hex_bytes(tc["wire_hex"].as_str().unwrap())).unwrap(),
            tc["body"].as_str().unwrap()
        );
    }
    for wire in http["invalid_response_hex"].as_array().unwrap() {
        assert!(
            decode_http09_response(&hex_bytes(wire.as_str().unwrap())).is_err(),
            "{wire}"
        );
    }

    for tc in docs {
        let doc = parse_html_tags_1992(tc["source"].as_str().unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", tc["id"]));
        assert_arena_well_formed(&doc);
        assert_eq!(doc_json(&doc), tc["tree"], "{}", tc["id"]);
    }
    for tc in exchanges {
        let request = hex_bytes(tc["request_hex"].as_str().unwrap());
        assert_eq!(
            parse_http09_request(&request).unwrap().as_str(),
            tc["address"].as_str().unwrap()
        );
        let body =
            decode_http09_response(&hex_bytes(tc["response_hex"].as_str().unwrap())).unwrap();
        let doc = parse_html_tags_1992(&body).unwrap();
        assert_arena_well_formed(&doc);
        assert_eq!(doc_json(&doc), tc["tree"]);
    }
}

fn independent_wire_oracle(wire: &[u8]) -> Option<&[u8]> {
    if wire.len() < 6 || !wire.starts_with(b"GET ") || wire.last() != Some(&b'\n') {
        return None;
    }
    let mut end = wire.len() - 1;
    if end > 0 && wire[end - 1] == b'\r' {
        end -= 1;
    }
    let address = &wire[4..end];
    if address.is_empty() || address.iter().any(|b| !(0x21..=0x7e).contains(b)) {
        None
    } else {
        Some(address)
    }
}

#[test]
fn exhaust_all_short_http_payloads_with_both_line_endings() {
    // 2 * (1 + 256 + 65,536) = 131,586 framing/payload pairs.
    let mut cases = 0usize;
    for len in 0..=2usize {
        let count = 256usize.pow(len as u32);
        for value in 0..count {
            let payload: Vec<u8> = (0..len).map(|i| (value >> (8 * i)) as u8).collect();
            for ending in [&b"\n"[..], &b"\r\n"[..]] {
                let mut wire = b"GET ".to_vec();
                wire.extend_from_slice(&payload);
                wire.extend_from_slice(ending);
                match independent_wire_oracle(&wire) {
                    Some(want) => assert_eq!(
                        parse_http09_request(&wire).unwrap().as_str().as_bytes(),
                        want,
                        "{wire:?}"
                    ),
                    None => assert!(parse_http09_request(&wire).is_err(), "accepted {wire:?}"),
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 131_586);
}

#[test]
fn deterministic_properties_cover_request_and_response_algebras() {
    // Small explicit PRNG makes this test reproducible without a dependency.
    let mut state = 0x1992_1103_d00d_f00du64;
    for _ in 0..1_000 {
        let len = (state as usize % 64) + 1;
        let mut address = String::with_capacity(len);
        for _ in 0..len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            address.push(char::from(0x21 + (state as u8 % 0x5e)));
        }
        let value = Http09Address::new(address.clone()).unwrap();
        let wire = encode_http09_request(&value);
        assert_eq!(wire, format!("GET {address}\r\n").into_bytes());
        assert_eq!(parse_http09_request(&wire).unwrap().as_str(), address);
    }
    for len in 0..=256usize {
        let body: Vec<u8> = (0..len)
            .map(|i| (i.wrapping_mul(37) & 0x7f) as u8)
            .collect();
        assert_eq!(decode_http09_response(&body).unwrap().as_bytes(), body);
    }
}

#[test]
fn public_errors_and_arena_node_accessor_return_typed_results() {
    assert_eq!(
        Http09Address::new("/bad address"),
        Err(Http09RequestError::InvalidAddress)
    );
    assert_eq!(
        Http09RequestError::InvalidAddress.to_string(),
        "invalid HTTP/0.9 document address"
    );
    assert_eq!(
        parse_http09_request(b"POST /\n"),
        Err(Http09RequestError::InvalidRequest)
    );
    assert_eq!(
        Http09RequestError::InvalidRequest.to_string(),
        "invalid HTTP/0.9 request"
    );
    assert_eq!(
        decode_http09_response(&[0x80]),
        Err(Http09ResponseError::NonAscii)
    );
    assert_eq!(
        Http09ResponseError::NonAscii.to_string(),
        "HTTP/0.9 response is not ASCII"
    );

    let doc = parse_html_tags_1992("<A>linked</A>").unwrap();
    let root = doc.roots[0];
    assert!(matches!(
        doc.node(root).map(|node| &node.kind),
        Some(HtmlNodeKind::Element { tag, .. }) if tag == "a"
    ));
    assert!(doc.node(doc.nodes.len()).is_none());
}

#[test]
fn recognized_anchor_attributes_keep_first_valueless_and_quoted_values() {
    let doc = parse_html_tags_1992("<A HREF HREF=/later NAME='a &amp; b' TYPE=\"UP>DOWN\">x</A>")
        .unwrap();
    let HtmlNodeKind::Element {
        tag, attributes, ..
    } = &doc.nodes[doc.roots[0]].kind
    else {
        panic!("expected anchor")
    };
    assert_eq!(tag, "a");
    assert_eq!(
        attributes.iter().find(|a| a.name == "href").unwrap().value,
        None
    );
    assert_eq!(
        attributes
            .iter()
            .find(|a| a.name == "name")
            .unwrap()
            .value
            .as_deref(),
        Some("a & b")
    );
    assert_eq!(
        attributes
            .iter()
            .find(|a| a.name == "type")
            .unwrap()
            .value
            .as_deref(),
        Some("UP>DOWN")
    );
}

#[test]
fn archived_sgml_list_omission_utf8_and_single_pass_entities_are_preserved() {
    let doc =
        parse_html_tags_1992("<UL><LI>one<LI>two</UL><P>café &amp; &lt; &unknown;</P>").unwrap();
    assert_arena_well_formed(&doc);
    let json = doc_json(&doc);
    assert_eq!(json[0]["children"][1]["children"][0], "two");
    assert_eq!(json[1], json!({"tag":"p", "attributes":{}, "children":[]}));
    assert_eq!(json[2], "café & < &unknown;");
    // HTML 1992 permits this local list-item omission; XML's explicit-end-tag
    // grammar would reject the same source, so do not route through XML here.
    assert_eq!(json[0]["tag"], "ul");
}

#[test]
fn raw_text_end_tag_search_handles_multibyte_unaligned_window_endpoints() {
    // Each multibyte `é` lands beside a candidate search-window boundary. A
    // byte-oriented scan must never slice the UTF-8 source at that boundary.
    // Both raw-text elements must retain the complete body and resume normal
    // tokenization immediately after their matching end tags.
    let source = "<XMP>aaaaaé</XMP><P>after-xmp</P><LISTING>aaaaaaaé</LISTING><P>after-listing</P>";
    let doc = parse_html_tags_1992(source).expect("raw-text scan must preserve UTF-8 boundaries");
    assert_arena_well_formed(&doc);
    assert_eq!(
        doc_json(&doc),
        json!([
            {"tag":"xmp", "attributes":{}, "children":["aaaaaé"]},
            {"tag":"p", "attributes":{}, "children":[]},
            "after-xmp",
            {"tag":"listing", "attributes":{}, "children":["aaaaaaaé"]},
            {"tag":"p", "attributes":{}, "children":[]},
            "after-listing"
        ])
    );
}

#[test]
fn deep_malformed_html_parses_and_arena_drop_is_non_recursive() {
    let mut source = String::new();
    for _ in 0..20_000 {
        source.push_str("<A>");
    }
    for _ in 0..20_000 {
        source.push_str("</TITLE>");
    }
    source.push_str("tail");
    let doc = parse_html_tags_1992(&source).expect("malformed closes should recover");
    assert_arena_well_formed(&doc);
    drop(doc);
}

#[test]
fn repository_fuzz_engine_exercises_wire_and_markup_with_independent_checks() {
    let seeds = [
        b"GET /\r\n".to_vec(),
        b"GET /bad path\n".to_vec(),
        b"POST /\n".to_vec(),
        b"<A HREF='x'>ok</A>".to_vec(),
        b"<!--x--><UL><LI>one<LI>two</UL>".to_vec(),
        vec![0xff, b'<', b'A', b'>'],
    ];
    let options = FuzzOptions {
        max_iterations: 2_048,
        seed: 0x4857_4542_3033,
        max_input_len: 256,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage: &mut CoverageBitmap| {
        coverage.record_edge(input.len().min(255));
        // Check the wire oracle for every mutation, including inputs that do
        // not begin with the method prefix. A prefix gate would leave most of
        // the generated byte space outside the parser's oracle.
        coverage.record_edge(256);
        let wire_matches = match (independent_wire_oracle(input), parse_http09_request(input)) {
            (Some(want), Ok(got)) => got.as_str().as_bytes() == want,
            (None, Err(_)) => true,
            _ => false,
        };
        if !wire_matches {
            return FuzzOutcome::Crash {
                kind: "wire-oracle-mismatch".into(),
                frames: vec!["assurance".into()],
            };
        }

        // HTML has a UTF-8 string API. Fuzz every valid UTF-8 mutation and
        // require parsing to succeed: malformed profile markup is recovered,
        // while parser errors are reserved for impossible internal states.
        // Invalid byte sequences remain covered by HTTP but are not silently
        // converted with replacement characters into different HTML inputs.
        if let Ok(source) = std::str::from_utf8(input) {
            coverage.record_edge(257);
            match parse_html_tags_1992(source) {
                Ok(doc) => {
                    assert_arena_well_formed(&doc);
                    FuzzOutcome::Pass
                }
                Err(_) => FuzzOutcome::Crash {
                    kind: "valid-utf8-html-error".into(),
                    frames: vec!["assurance".into()],
                },
            }
        } else {
            FuzzOutcome::Pass
        }
    });
    assert_eq!(report.iterations, options.max_iterations);
    assert!(
        report.crashes.is_empty(),
        "fuzz crashes: {:?}",
        report.crashes
    );
    assert_eq!(report.timeouts, 0);
    assert_eq!(report.ooms, 0);

    let response_seeds = [
        vec![],
        b"HTTP/1.0 500\r\n".to_vec(),
        vec![0x80],
        vec![0, 0x7f, b'\n'],
    ];
    let response_report = fuzz_target(
        &response_seeds,
        &options,
        |body, coverage: &mut CoverageBitmap| {
            coverage.record_edge(body.len().min(255));
            let ascii = body.iter().all(|b| *b < 0x80);
            match decode_http09_response(body) {
                Ok(text) if ascii && text.as_bytes() == body => FuzzOutcome::Pass,
                Err(_) if !ascii => FuzzOutcome::Pass,
                _ => FuzzOutcome::Crash {
                    kind: "response-oracle-mismatch".into(),
                    frames: vec!["assurance".into()],
                },
            }
        },
    );
    assert_eq!(response_report.iterations, options.max_iterations);
    assert!(
        response_report.crashes.is_empty(),
        "response fuzz crashes: {:?}",
        response_report.crashes
    );
    assert_eq!(response_report.timeouts, 0);
    assert_eq!(response_report.ooms, 0);
}

// HWEB41 keeps HWEB06's shared bytes and models only its four recognized tags,
// surrounding whitespace rule, one-pass archived entities, and flat P/H1 tree.
const HTML2_PARAGRAPHS_FIXTURE: &str =
    "../../../specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json";
const HWEB41_TOKENS: &[&str] = &[
    "<P>", "</P>", "<H1>", "</H1>", "x", "é", "&amp;", "\r\n", "<Q>", "<P x>",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hweb41ModelState {
    Outside,
    Paragraph,
    Heading,
}

fn hweb41_push_block(roots: &mut Vec<Value>, tag: &str, text: &mut String) {
    let children = if text.is_empty() {
        Vec::new()
    } else {
        vec![Value::String(std::mem::take(text))]
    };
    roots.push(json!({"tag": tag, "attributes": {}, "children": children}));
}

fn hweb41_decode_entities_once(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        let remaining = &bytes[cursor..];
        let entity = if remaining.starts_with(b"&lt;") {
            Some((4, "<"))
        } else if remaining.starts_with(b"&gt;") {
            Some((4, ">"))
        } else if remaining.starts_with(b"&amp;") {
            Some((5, "&"))
        } else {
            None
        };
        if let Some((width, replacement)) = entity {
            decoded.push_str(replacement);
            cursor += width;
        } else {
            let character = text[cursor..].chars().next().expect("valid UTF-8 boundary");
            decoded.push(character);
            cursor += character.len_utf8();
        }
    }
    decoded
}

fn hweb41_tag_at(source: &[u8], start: usize) -> Option<(&'static str, usize)> {
    [
        (b"<P>".as_slice(), "p-start"),
        (b"</P>".as_slice(), "p-end"),
        (b"<H1>".as_slice(), "h1-start"),
        (b"</H1>".as_slice(), "h1-end"),
    ]
    .into_iter()
    .find_map(|(tag, kind)| {
        let end = start.checked_add(tag.len())?;
        source
            .get(start..end)
            .filter(|candidate| candidate.eq_ignore_ascii_case(tag))
            .map(|_| (kind, end))
    })
}

fn hweb41_model(source: &str) -> Option<Value> {
    let normalized = source.replace("\r\n", "\n");
    let bytes = normalized.as_bytes();
    let mut roots = Vec::new();
    let mut state = Hweb41ModelState::Outside;
    let mut text = String::new();
    let mut tag = "";
    let mut cursor = 0;

    while cursor < bytes.len() {
        let Some(relative) = bytes[cursor..].iter().position(|byte| *byte == b'<') else {
            break;
        };
        let start = cursor + relative;
        if start > cursor {
            let segment = &normalized[cursor..start];
            match state {
                Hweb41ModelState::Outside => {
                    if !segment
                        .bytes()
                        .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c))
                    {
                        return None;
                    }
                }
                Hweb41ModelState::Paragraph | Hweb41ModelState::Heading => {
                    text.push_str(&hweb41_decode_entities_once(segment));
                }
            }
        }
        let (marker, end) = hweb41_tag_at(bytes, start)?;
        match marker {
            "p-start" => match state {
                Hweb41ModelState::Heading => return None,
                Hweb41ModelState::Paragraph => {
                    hweb41_push_block(&mut roots, tag, &mut text);
                    tag = "p";
                }
                Hweb41ModelState::Outside => tag = "p",
            },
            "p-end" => {
                if state != Hweb41ModelState::Paragraph {
                    return None;
                }
                hweb41_push_block(&mut roots, tag, &mut text);
                tag = "";
            }
            "h1-start" => match state {
                Hweb41ModelState::Heading => return None,
                Hweb41ModelState::Paragraph => {
                    hweb41_push_block(&mut roots, tag, &mut text);
                    tag = "h1";
                }
                Hweb41ModelState::Outside => tag = "h1",
            },
            "h1-end" => {
                if state != Hweb41ModelState::Heading {
                    return None;
                }
                hweb41_push_block(&mut roots, tag, &mut text);
                tag = "";
            }
            _ => unreachable!("the independent tag recognizer has a closed vocabulary"),
        }
        state = match marker {
            "p-start" => Hweb41ModelState::Paragraph,
            "p-end" | "h1-end" => Hweb41ModelState::Outside,
            "h1-start" => Hweb41ModelState::Heading,
            _ => unreachable!(),
        };
        cursor = end;
    }

    if cursor < bytes.len() {
        let segment = &normalized[cursor..];
        match state {
            Hweb41ModelState::Outside => {
                if !segment
                    .bytes()
                    .all(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c))
                {
                    return None;
                }
            }
            Hweb41ModelState::Paragraph | Hweb41ModelState::Heading => {
                text.push_str(&hweb41_decode_entities_once(segment));
            }
        }
    }
    if state == Hweb41ModelState::Heading {
        return None;
    }
    if state == Hweb41ModelState::Paragraph {
        hweb41_push_block(&mut roots, tag, &mut text);
    }
    Some(Value::Array(roots))
}

fn hweb41_matches_model(source: &str) -> bool {
    match (hweb41_model(source), parse_html2_paragraphs_1995(source)) {
        (Some(expected), Ok(actual)) => {
            assert_arena_well_formed(&actual);
            doc_json(&actual) == expected
        }
        (None, Err(Html2ParagraphsError::InvalidMarkup)) => true,
        _ => false,
    }
}

#[test]
fn hweb41_replays_every_unchanged_hweb06_paragraph_vector() {
    let raw = std::fs::read_to_string(HTML2_PARAGRAPHS_FIXTURE)
        .expect("canonical HWEB06 paragraph fixture is readable");
    let vectors: Value = serde_json::from_str(&raw).expect("canonical fixture is valid JSON");
    assert_eq!(vectors["format"], "historical-web-html2-paragraphs-v1");
    assert_eq!(vectors["profile"], "html2-paragraphs-1995");
    let positives = vectors["positive"].as_array().expect("positive vectors");
    let negatives = vectors["negative"].as_array().expect("negative vectors");
    assert_eq!(positives.len(), 9);
    assert_eq!(negatives.len(), 12);

    for vector in positives {
        let source = vector["source"].as_str().expect("source string");
        let expected = &vector["tree"];
        assert_eq!(
            hweb41_model(source).as_ref(),
            Some(expected),
            "{}",
            vector["id"]
        );
        let document = parse_html2_paragraphs_1995(source)
            .unwrap_or_else(|error| panic!("{}: {error}", vector["id"]));
        assert_arena_well_formed(&document);
        assert_eq!(doc_json(&document), *expected, "{}", vector["id"]);
    }
    for vector in negatives {
        let source = vector["source"].as_str().expect("source string");
        assert!(
            hweb41_model(source).is_none(),
            "oracle accepted {}",
            vector["id"]
        );
        assert_eq!(
            parse_html2_paragraphs_1995(source),
            Err(Html2ParagraphsError::InvalidMarkup),
            "{}",
            vector["id"]
        );
    }
}

#[test]
fn hweb41_exhausts_short_marker_text_and_unicode_token_histories() {
    let alphabet = HWEB41_TOKENS;
    let mut checked = 0usize;
    let mut invalid = 0usize;
    for length in 0..=4usize {
        let cases = alphabet.len().pow(length as u32);
        for encoded in 0..cases {
            let mut value = encoded;
            let mut source = String::new();
            for _ in 0..length {
                source.push_str(alphabet[value % alphabet.len()]);
                value /= alphabet.len();
            }
            let expected = hweb41_model(&source);
            let parsed = parse_html2_paragraphs_1995(&source);
            match (expected, parsed) {
                (Some(expected), Ok(document)) => {
                    assert_arena_well_formed(&document);
                    assert_eq!(doc_json(&document), expected, "source={source:?}");
                }
                (None, Err(Html2ParagraphsError::InvalidMarkup)) => invalid += 1,
                pair => panic!("model/parser disagreement for {source:?}: {pair:?}"),
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 11_111);
    assert!(invalid > 0 && invalid < checked);
}

#[test]
fn hweb41_checks_unicode_crlf_entity_and_atomic_error_boundaries() {
    for character in ["é", "e\u{301}", "\u{a0}", "雪", "🛰️", "𐀀"] {
        let source = format!("<P>{character}</P>");
        assert!(hweb41_matches_model(&source), "{source:?}");
        assert!(
            hweb41_model(&format!("{character}<P>x</P>")).is_none(),
            "non-ASCII outside text must remain invalid"
        );
    }
    for source in [
        "<P>line1\r\nline2</P>",
        "<P>line1\rline2\nline3</P>",
        "<P>&lt;&gt;&amp;</P>",
        "<P>&amp;lt; &unknown; &#65;</P>",
        "<P>&amp;</P>",
        "<P><H1>paragraph closes first</H1>",
        "<P>first<P>second",
        " \t\r\n<P>inside</P>\x0c ",
    ] {
        assert!(hweb41_matches_model(source), "{source:?}");
    }
    for source in [
        "<H1>open",
        "<H1>outer<H1>inner</H1>",
        "<H1>paragraph forbidden<P>x</P>",
        "</P>",
        "</H1>",
        "<P>complete</P><DIV>reject the whole source</DIV>",
        "<P>partial\r\n< P>x</P>",
        "<P>partial</P>\u{a0}",
    ] {
        assert!(hweb41_model(source).is_none(), "oracle accepted {source:?}");
        assert!(
            hweb41_matches_model(source),
            "parser disagrees on {source:?}"
        );
        assert_eq!(
            parse_html2_paragraphs_1995(source),
            Err(Html2ParagraphsError::InvalidMarkup),
            "invalid input must not expose a partial document: {source:?}"
        );
    }
}

#[test]
fn hweb41_ver05_raw_and_constructive_properties() {
    let options = PbtOptions {
        num_tests: 512,
        max_retries: 100,
        max_shrink_steps: 256,
        is_ci: false,
    };
    let raw = Gen::<Vec<u8>>::bytes_gen(0, 256);
    let raw_verdict = check_property_with(
        0x4857_4542_3431,
        &options,
        Limits::default(),
        |rng| raw.sample(rng),
        |bytes: &Vec<u8>, _| hweb41_matches_model(&String::from_utf8_lossy(bytes)),
        |candidate, property| shrink_bytes(&candidate, |smaller| property(&smaller.to_vec()), 256),
    );
    assert_eq!(raw_verdict, Verdict::Pass, "raw property: {raw_verdict:?}");

    let constructive = Gen::<Vec<u8>>::bytes_gen(0, 128);
    let valid_verdict = check_property_with(
        0x1995_4101,
        &options,
        Limits::default(),
        |rng| constructive.sample(rng),
        |bytes: &Vec<u8>, _| {
            let source = hweb41_constructive_source(bytes);
            hweb41_model(&source).is_some() && hweb41_matches_model(&source)
        },
        |candidate, property| shrink_bytes(&candidate, |smaller| property(&smaller.to_vec()), 256),
    );
    assert_eq!(
        valid_verdict,
        Verdict::Pass,
        "constructive property: {valid_verdict:?}"
    );
}

fn hweb41_constructive_source(bytes: &[u8]) -> String {
    let text = |slice: &[u8]| {
        slice
            .iter()
            .map(|byte| match byte % 6 {
                0 => "é",
                1 => "🛰️",
                2 => "&amp;lt;",
                3 => "&lt;",
                4 => "\r\n",
                _ => "text",
            })
            .collect::<String>()
    };
    let split = bytes.len() / 2;
    let first = text(&bytes[..split]);
    let second = text(&bytes[split..]);
    match bytes.first().copied().unwrap_or(0) % 4 {
        0 => format!("<P>{first}</P><H1>{second}</H1>"),
        1 => format!("<P>{first}<P>{second}"),
        2 => format!("<P>{first}<H1>{second}</H1>"),
        _ => format!("<H1>{first}</H1><P>{second}"),
    }
}

fn hweb41_fuzz_outcome(source: &str) -> FuzzOutcome {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        hweb41_matches_model(source)
    })) {
        Ok(true) => FuzzOutcome::Pass,
        Ok(false) => FuzzOutcome::Crash {
            kind: "hweb41-oracle-mismatch".into(),
            frames: vec!["HWEB41 independent model".into()],
        },
        Err(_) => FuzzOutcome::Crash {
            kind: "hweb41-panic".into(),
            frames: vec!["HWEB41 parser or arena projection".into()],
        },
    }
}

#[test]
fn hweb41_ver06_fuzzes_marker_histories_with_explicit_transition_edges() {
    let seeds = [
        vec![],
        vec![0],
        vec![0, 4, 1],
        vec![0, 4, 0, 5],
        vec![2, 5, 3],
        vec![2, 2, 3],
        vec![6, 7, 8, 9],
        vec![0, 1, 2, 3],
    ];
    let options = FuzzOptions {
        max_iterations: 2_048,
        seed: 0x4857_4542_3431,
        max_input_len: 64,
        base_energy: 10,
    };
    let tokens = HWEB41_TOKENS;
    let mut observed = std::collections::HashSet::new();
    let report = fuzz_target(&seeds, &options, |data, coverage: &mut CoverageBitmap| {
        coverage.record_edge(data.len().min(255));
        let mut source = String::new();
        let mut state = 0usize; // outside, P, H1
        for byte in data {
            let token_id = *byte as usize % tokens.len();
            observed.insert((state, token_id));
            coverage.record_edge(1_000 + state * tokens.len() + token_id);
            coverage.record_edge(1_100 + token_id);
            source.push_str(tokens[token_id]);
            state = match (state, token_id) {
                (0, 0) | (1, 0) | (1, 4) => 1,
                (0, 2) | (1, 2) => 2,
                (1, 1) | (2, 3) => 0,
                (outside, _) => outside,
            };
        }
        if source.contains('&') {
            coverage.record_edge(1_200);
        }
        if source.contains("\r\n") {
            coverage.record_edge(1_201);
        }
        if source.contains('é') {
            coverage.record_edge(1_202);
        }
        if source.contains("<Q>") || source.contains("<P x>") {
            coverage.record_edge(1_203);
        }
        hweb41_fuzz_outcome(&source)
    });
    assert_eq!(report.iterations, options.max_iterations);
    assert!(report.is_clean(), "fuzz report: {report:?}");
    assert!(report.total_edges >= 20, "coverage feedback: {report:?}");
    for required in [
        (0, 0),
        (1, 4),
        (1, 1),
        (0, 2),
        (2, 5),
        (2, 3),
        (0, 8),
        (0, 9),
    ] {
        assert!(
            observed.contains(&required),
            "missing marker/state edge {required:?}"
        );
    }
}

#[test]
fn hweb41_ver06_fuzzes_valid_utf8_sources_with_explicit_byte_classes() {
    let vectors = std::fs::read_to_string(HTML2_PARAGRAPHS_FIXTURE).unwrap();
    let vectors: Value = serde_json::from_str(&vectors).unwrap();
    let mut seeds: Vec<Vec<u8>> = vectors["positive"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["source"].as_str().unwrap().as_bytes().to_vec())
        .collect();
    seeds.extend([
        b"<P>&lt; &gt; &amp; &amp;lt;</P>".to_vec(),
        b"<P>line1\r\nline2</P>".to_vec(),
        "<P>é🛰️</P>".as_bytes().to_vec(),
        b"outside<P>x</P>".to_vec(),
        b"<H1>unclosed".to_vec(),
        b"<P x>unsupported</P>".to_vec(),
    ]);
    let options = FuzzOptions {
        max_iterations: 2_048,
        seed: 0x4857_4542_3432,
        max_input_len: 512,
        base_energy: 10,
    };
    let mut dimensions = std::collections::HashSet::new();
    let report = fuzz_target(&seeds, &options, |bytes, coverage: &mut CoverageBitmap| {
        coverage.record_edge(bytes.len().min(255));
        if bytes.contains(&b'<') {
            dimensions.insert("less-than");
            coverage.record_edge(2_000);
        }
        if bytes.contains(&b'&') {
            dimensions.insert("entity");
            coverage.record_edge(2_001);
        }
        if bytes.windows(2).any(|pair| pair == b"\r\n") {
            dimensions.insert("crlf");
            coverage.record_edge(2_002);
        }
        match std::str::from_utf8(bytes) {
            Ok(source) => {
                dimensions.insert("valid-utf8");
                coverage.record_edge(2_003);
                if !source.is_ascii() {
                    dimensions.insert("unicode");
                    coverage.record_edge(2_004);
                }
                if source.starts_with('<') {
                    coverage.record_edge(2_005);
                }
                if source
                    .chars()
                    .all(|character| character.is_ascii_whitespace())
                {
                    coverage.record_edge(2_006);
                }
                hweb41_fuzz_outcome(source)
            }
            Err(_) => {
                dimensions.insert("invalid-utf8-outside-api-domain");
                coverage.record_edge(2_007);
                FuzzOutcome::Pass
            }
        }
    });
    assert_eq!(report.iterations, options.max_iterations);
    assert!(report.is_clean(), "fuzz report: {report:?}");
    assert!(report.total_edges >= 12, "coverage feedback: {report:?}");
    assert!(dimensions.contains("valid-utf8"));
    assert!(dimensions.contains("entity"));
    assert!(dimensions.contains("crlf"));
    assert!(dimensions.contains("unicode"));
    assert!(dimensions.contains("less-than"));
}

#[test]
fn hweb41_large_flat_inputs_and_errors_remain_atomic() {
    let paragraph_count = 30_000;
    let source = "<P>x".repeat(paragraph_count);
    let document = parse_html2_paragraphs_1995(&source).expect("flat P sequence parses");
    assert_arena_well_formed(&document);
    assert_eq!(document.roots.len(), paragraph_count);
    assert_eq!(document.nodes.len(), paragraph_count * 2);
    for root in document.roots.iter().copied() {
        assert!(matches!(
            document.nodes[root].kind,
            HtmlNodeKind::Element { .. }
        ));
    }

    let large = "é&amptest\r\n".repeat(100_000);
    let source = format!("<P>{large}</P>");
    let document = parse_html2_paragraphs_1995(&source).expect("large text parses");
    assert_arena_well_formed(&document);
    assert_eq!(document.roots.len(), 1);
    let HtmlNodeKind::Element { children, .. } = &document.nodes[document.roots[0]].kind else {
        panic!("P root must be an element")
    };
    assert_eq!(children.len(), 1);
    let HtmlNodeKind::Text(text) = &document.nodes[children[0]].kind else {
        panic!("P child must be text")
    };
    assert_eq!(text, &large.replace("\r\n", "\n"));

    let invalid = format!("<P>committed prefix</P><H1>{large}");
    assert_eq!(
        parse_html2_paragraphs_1995(&invalid),
        Err(Html2ParagraphsError::InvalidMarkup)
    );
}

#[test]
fn hweb41_public_error_variants_keep_their_stable_display_text() {
    assert_eq!(
        Html2ParagraphsError::InvalidMarkup.to_string(),
        "invalid HTML 2.0 paragraph markup"
    );
    assert_eq!(
        Html2ParagraphsError::InvalidTreeState.to_string(),
        "invalid HTML 2.0 paragraph tree state"
    );
}
