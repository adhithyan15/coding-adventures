//! Edge paths of tree construction, each pinned to the tree it produces:
//! fragment contexts, table and select recovery, ruby, templates, framesets
//! and foreign content.

use coding_adventures_html_lexer::HtmlScriptingMode;
use coding_adventures_html_tree_builder::{
    html5lib, parse_document, parse_fragment, FragmentContext, TreeBuilderOptions,
};
use dom_core::{Document, Node};

/// The html5lib lines of some nodes, without the `| ` margin.
fn outline(nodes: Vec<Node>) -> Vec<String> {
    let mut document = Document::new();
    for node in nodes {
        document.push_child(node);
    }
    html5lib::document_lines(&document)
        .iter()
        .map(|line| line[2..].to_string())
        .collect()
}

/// `(fragment context, or "" for a document; source; expected outline)`
const CASES: &[(&str, &str, &str)] = &[
    (
        "",
        r##"<!DOCTYPE html PUBLIC "-//W3C//DTD HTML 4.01 Frameset//EN">x"##,
        r##"<!DOCTYPE html "-//W3C//DTD HTML 4.01 Frameset//EN" "">
<html>
  <head>
  <body>
    "x""##,
    ),
    ("form", r##"<form><input>"##, r##"<input>"##),
    (
        "tbody",
        r##"<div>x</div>y"##,
        r##"<div>
  "x"
"y""##,
    ),
    (
        "tr",
        r##"x<a></tr></a>"##,
        r##""x"
<a>"##,
    ),
    (
        "tr",
        r##"</tr><td>c"##,
        r##"<td>
  "c""##,
    ),
    ("colgroup", r##"<col>x"##, r##"<col>"##),
    (
        "select",
        r##"a<select><input>b<keygen>"##,
        r##""ab"
<keygen>"##,
    ),
    (
        "select",
        r##"<option><optgroup><hr>"##,
        r##"<option>
<optgroup>
  <hr>"##,
    ),
    ("td", r##"</td>x"##, r##""x""##),
    ("th", r##"<td>y"##, r##""y""##),
    (
        "template",
        r##"<td>z"##,
        r##"<td>
  "z""##,
    ),
    (
        "head",
        r##"<meta>x"##,
        r##"<meta>
"x""##,
    ),
    (
        "html",
        r##"<body>q"##,
        r##"<head>
<body>
  "q""##,
    ),
    ("frameset", r##"<frame></frameset>"##, r##"<frame>"##),
    ("caption", r##"<tr>a"##, r##""a""##),
    (
        "table",
        r##"<td>a"##,
        r##"<tbody>
  <tr>
    <td>
      "a""##,
    ),
    ("body", r##"</body>x"##, r##""x""##),
    (
        "",
        r##"<template></head></template><head></head><template>x</template>"##,
        r##"<html>
  <head>
    <template>
      content
    <template>
      content
        "x"
  <body>"##,
    ),
    (
        "",
        r##"</head><template>x</template>"##,
        r##"<html>
  <head>
    <template>
      content
        "x"
  <body>"##,
    ),
    (
        "",
        r##"<a><table><a>x"##,
        r##"<html>
  <head>
  <body>
    <a>
      <a>
        "x"
      <table>"##,
    ),
    (
        "",
        r##"<select><option>a<optgroup><option><hr></select>"##,
        r##"<html>
  <head>
  <body>
    <select>
      <option>
        "a"
      <optgroup>
        <option>
      <hr>"##,
    ),
    (
        "",
        r##"<select><ruby><option>a<option>b"##,
        r##"<html>
  <head>
  <body>
    <select>
      <ruby>
        <option>
          "a"
        <option>
          "b""##,
    ),
    (
        "",
        r##"<ruby><div><rb>x<rt>y</ruby><span><rp>"##,
        r##"<html>
  <head>
  <body>
    <ruby>
      <div>
        <rb>
          "x"
        <rt>
          "y"
          <span>
            <rp>"##,
    ),
    (
        "",
        r##"<ruby><rtc><rb>a<rt></rtc>"##,
        r##"<html>
  <head>
  <body>
    <ruby>
      <rtc>
      <rb>
        "a"
      <rt>"##,
    ),
    (
        "",
        r##"</form><div></dd></dt></h1></li></x>"##,
        r##"<html>
  <head>
  <body>
    <div>"##,
    ),
    (
        "",
        r##"<table><form><input type=hidden><template></template></table>"##,
        r##"<html>
  <head>
  <body>
    <table>
      <form>
      <input>
        type="hidden"
      <template>
        content"##,
    ),
    (
        "",
        r##"<template><table><form></table></template>"##,
        r##"<html>
  <head>
    <template>
      content
        <table>
          <form>
  <body>"##,
    ),
    (
        "",
        r##"<math><mi><p>x</p></mi></math><math><mtext><![CDATA[a]]></mtext><!--[CDATA[no-->"##,
        r##"<html>
  <head>
  <body>
    <math math>
      <math mi>
        <p>
          "x"
    <math math>
      <math mtext>
        "a"
      <!-- [CDATA[no -->"##,
    ),
    (
        "",
        r##"<math><mi><svg></p>"##,
        r##"<html>
  <head>
  <body>
    <math math>
      <math mi>
        <svg svg>
        <p>"##,
    ),
    (
        "",
        r##"<svg><foreignObject><math></br>"##,
        r##"<html>
  <head>
  <body>
    <svg svg>
      <svg foreignObject>
        <math math>
        <br>"##,
    ),
    (
        "",
        r##"<svg><script></script><![CDATA[x]]>"##,
        r##"<html>
  <head>
  <body>
    <svg svg>
      <svg script>
      "x""##,
    ),
    (
        "",
        r##"<frameset><frameset></frameset></frameset>"##,
        r##"<html>
  <head>
  <frameset>
    <frameset>"##,
    ),
    ("tr", r##"<table><td>"##, r##"<td>"##),
];

#[test]
fn edge_inputs_build_the_expected_trees() {
    for (context, source, expected) in CASES {
        let nodes = if context.is_empty() {
            parse_document(source, TreeBuilderOptions::default())
                .expect("parses")
                .document
                .children
        } else {
            let context = FragmentContext::html(context);
            parse_fragment(source, &context, TreeBuilderOptions::default())
                .expect("parses")
                .nodes
        };
        assert_eq!(
            outline(nodes).join("\n"),
            *expected,
            "[{context}] {source:?}"
        );
    }
}

/// The context element chooses the tokenizer state (§13.4), and `noscript`
/// is raw text only when scripting is enabled.
#[test]
fn the_context_element_chooses_the_tokenizer_state() {
    let scripting = TreeBuilderOptions {
        scripting: HtmlScriptingMode::Enabled,
        ..TreeBuilderOptions::default()
    };
    let parsed = |name: &str, options| {
        let context = FragmentContext::html(name);
        let output = parse_fragment("<b>x</b>", &context, options).expect("parses");
        outline(output.nodes).join("\n")
    };
    let markup = "<b>\n  \"x\"";
    let text = "\"<b>x</b>\"";
    for name in ["title", "textarea", "style", "script", "plaintext"] {
        assert_eq!(parsed(name, TreeBuilderOptions::default()), text, "{name}");
    }
    assert_eq!(parsed("noscript", scripting), text);
    assert_eq!(parsed("noscript", TreeBuilderOptions::default()), markup);
    assert_eq!(parsed("div", scripting), markup);
}

/// Recovery that depends on something being open, or not: the parse must
/// finish and keep every `x`.
#[test]
fn recovery_keeps_the_text() {
    for source in [
        "<template><li><td></template>x",
        "<select><option><div><hr>x",
        "<select><optgroup><div><hr>x",
        "<select><option><div><option>x",
        "<select><option><div><optgroup>x",
        "<select><optgroup><div><optgroup>x",
        "<rb></rb><rtc></rtc><rp></rp><rt>x",
        "<template></form></template>x",
        "<dl><dd><p></dd><dt><b></dt></dl>x",
        "<form><template><table><form></table></template></form>x",
        "<table><tr><td><table></table>x",
        "<table><td><template></template>x",
        "<ol><li><object></li></object></li></ol>x",
        "<li><math><mrow></li>x",
        "<p><button><svg><g></p>x",
        "<svg></script>x",
        "</head></template>x",
        "</head><template></template>x",
    ] {
        let output = parse_document(source, TreeBuilderOptions::default()).expect("parses");
        let lines = outline(output.document.children);
        assert!(
            lines.iter().any(|line| line.trim_start() == "\"x\""),
            "{source:?}: {lines:?}"
        );
    }
    for (context, source) in [("tr", "</tbody>x"), ("frameset", "<frameset></frameset>")] {
        let context = FragmentContext::html(context);
        parse_fragment(source, &context, TreeBuilderOptions::default()).expect("parses");
    }
}

/// Seeded tag soup drawn from the tags whose rules interact: tables with
/// their foster parenting, formatting with the adoption agency, selects,
/// templates, framesets and foreign content. Nothing may panic, and the tree
/// stays within its depth.
#[test]
fn seeded_tag_soup_never_panics() {
    const TAGS: &[&str] = &[
        "a",
        "b",
        "i",
        "p",
        "div",
        "span",
        "table",
        "caption",
        "colgroup",
        "col",
        "tbody",
        "tr",
        "td",
        "th",
        "select",
        "option",
        "optgroup",
        "template",
        "form",
        "input",
        "button",
        "li",
        "ul",
        "dd",
        "h1",
        "svg",
        "math",
        "mi",
        "foreignObject",
        "desc",
        "annotation-xml",
        "frameset",
        "frame",
        "html",
        "head",
        "body",
        "br",
        "nobr",
        "object",
        "marquee",
        "ruby",
        "rt",
        "plaintext",
        "textarea",
        "script",
        "noframes",
        "address",
        "pre",
        "image",
        "xmp",
    ];
    const CONTEXTS: &[&str] = &[
        "div", "body", "table", "tbody", "tr", "td", "select", "template", "frameset", "html",
        "head", "colgroup", "caption", "form",
    ];
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    for round in 0..4_000 {
        let mut source = String::new();
        for _ in 0..next(40) {
            match next(10) {
                0..=4 => source += &format!("<{}>", TAGS[next(TAGS.len())]),
                5..=7 => source += &format!("</{}>", TAGS[next(TAGS.len())]),
                8 => source += ["x", " ", "\0", "<!--c-->"][next(4)],
                _ => source += ["<!DOCTYPE html>", "<![CDATA[y]]>", "<input type=hidden>"][next(3)],
            }
        }
        let output = if round % 2 == 0 {
            parse_document(&source, TreeBuilderOptions::default())
                .expect("parses")
                .document
                .children
        } else {
            let context = FragmentContext::html(CONTEXTS[next(CONTEXTS.len())]);
            parse_fragment(&source, &context, TreeBuilderOptions::default())
                .expect("parses")
                .nodes
        };
        assert!(outline(output).len() < 100_000);
    }
}
