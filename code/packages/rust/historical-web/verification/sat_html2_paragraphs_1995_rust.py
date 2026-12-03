"""Source-pinned HWEB41 public replay and bounded P/H1 transition SAT.

The SAT model covers only structural markers and EOF. The Rust probe compiles
the committed semantic module through its public crate API and checks focused
arena, Unicode, entity, CRLF, and panic-safe tag-boundary cases.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
BRIDGE = REPO / "code/packages/python/historical-web/verification/go_sat"
SOURCE_RELATIVE = "code/packages/rust/historical-web/src/html2_paragraphs_1995.rs"
SOURCE_SHA256 = "9ca0537edda3e69e6750833248e396e2395ed50fcce1bd74b01cf5ba3070c3d3"
FIXTURE_RELATIVE = "code/specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json"
FIXTURE_SHA256 = "f5ce2adbea7f91c6d8fb0bda22fd148112bb11371caa73158bf036546fda3871"
STATES = ("OUT", "P", "H1")
EVENTS = ("P_START", "P_END", "H1_START", "H1_END", "EOF")


class CNF:
    """Small one-hot DIMACS builder for the Go CDCL bridge."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def exactly_one(self, variables: tuple[int, ...]) -> None:
        self.clause(*variables)
        for index, left in enumerate(variables):
            for right in variables[index + 1 :]:
                self.clause(-left, -right)

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _transitions(mutant: str | None) -> dict[tuple[str, str], str]:
    relation = {
        ("OUT", "P_START"): "P",
        ("OUT", "H1_START"): "H1",
        ("OUT", "EOF"): "OUT",
        ("P", "P_START"): "P",  # Start closes previous P, then opens a new P.
        ("P", "P_END"): "OUT",
        ("P", "H1_START"): "H1",  # H1 start implicitly closes P.
        ("P", "EOF"): "OUT",  # Paragraph end is optional.
        ("H1", "H1_END"): "OUT",
    }
    if mutant == "require-p-end":
        relation.pop(("P", "EOF"))
    elif mutant == "require-p-end-before-h1":
        relation.pop(("P", "H1_START"))
    elif mutant == "allow-h1-eof":
        relation[("H1", "EOF")] = "OUT"
    elif mutant == "allow-p-inside-h1":
        relation[("H1", "P_START")] = "H1"
    elif mutant == "allow-nested-h1":
        relation[("H1", "H1_START")] = "H1"
    elif mutant is not None:
        raise ValueError(f"unknown transition mutant: {mutant}")
    return relation


def _transition_model(
    *,
    length: int,
    trace: tuple[str, ...] | None = None,
    require: tuple[str, ...] = (),
    mutant: str | None = None,
    seek_nonroot_final: bool = False,
) -> CNF:
    if length < 1:
        raise ValueError("transition trace must contain final EOF")
    if trace is not None and (len(trace) != length or trace[-1] != "EOF"):
        raise ValueError("fixed trace length must match and end in EOF")
    relation = _transitions(mutant)
    formula = CNF()
    events = [{event: formula.var() for event in EVENTS} for _ in range(length)]
    states = [{state: formula.var() for state in STATES} for _ in range(length + 1)]
    for row in events:
        formula.exactly_one(tuple(row.values()))
    for row in states:
        formula.exactly_one(tuple(row.values()))
    formula.clause(states[0]["OUT"])

    formula.clause(events[-1]["EOF"])
    for row in events[:-1]:
        formula.clause(-row["EOF"])
    if trace is not None:
        for slot, event in enumerate(trace):
            if event not in EVENTS:
                raise ValueError(f"unknown transition event {event}")
            formula.clause(events[slot][event])
    for event in require:
        if event not in EVENTS:
            raise ValueError(f"unknown required event {event}")
        formula.clause(*(row[event] for row in events))

    for slot in range(length):
        for state in STATES:
            for event in EVENTS:
                following = relation.get((state, event))
                if following is None:
                    formula.clause(-states[slot][state], -events[slot][event])
                else:
                    formula.clause(
                        -states[slot][state],
                        -events[slot][event],
                        states[slot + 1][following],
                    )
    formula.clause(states[-1]["OUT"])
    if seek_nonroot_final:
        formula.clause(states[-1]["P"], states[-1]["H1"])
    return formula


def _solve(formula: CNF) -> str:
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=BRIDGE,
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    return result.stdout.strip().upper()


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _pin_sources() -> None:
    module_path = PACKAGE / "src/html2_paragraphs_1995.rs"
    committed = subprocess.run(
        ["git", "show", f"HEAD:{SOURCE_RELATIVE}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    actual = module_path.read_bytes()
    if actual != committed or hashlib.sha256(actual).hexdigest() != SOURCE_SHA256:
        raise RuntimeError("HWEB41 semantic source differs from its exact pin")

    fixture = subprocess.run(
        ["git", "show", f"HEAD:{FIXTURE_RELATIVE}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    if hashlib.sha256(fixture).hexdigest() != FIXTURE_SHA256:
        raise RuntimeError("shared HWEB06 fixture changed")

    lib_path = PACKAGE / "src/lib.rs"
    lib_current = lib_path.read_bytes()
    lib_committed = subprocess.run(
        ["git", "show", "HEAD:code/packages/rust/historical-web/src/lib.rs"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    if lib_current != lib_committed:
        raise RuntimeError("Rust crate lib.rs differs from committed HEAD")
    lib_text = lib_current.decode("utf-8")
    if "mod html2_paragraphs_1995;" not in lib_text or (
        "pub use html2_paragraphs_1995::{Html2ParagraphsError, parse_html2_paragraphs_1995};"
        not in lib_text
    ):
        raise RuntimeError("HWEB41 module is not exported through the public crate API")


def _rust_api_probe() -> int:
    _pin_sources()
    harness = r"""use coding_adventures_historical_web::{
    parse_html2_paragraphs_1995, Html2ParagraphsError, HtmlDocument, HtmlNode,
    HtmlNodeKind,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn expected(rows: &[(&str, &str)]) -> HtmlDocument {
    let mut document = HtmlDocument::default();
    for (tag, text) in rows {
        let element_id = document.nodes.len();
        let children = if text.is_empty() { vec![] } else { vec![element_id + 1] };
        document.roots.push(element_id);
        document.nodes.push(HtmlNode { kind: HtmlNodeKind::Element {
            tag: (*tag).to_owned(), attributes: vec![], children,
        }});
        if !text.is_empty() {
            document.nodes.push(HtmlNode { kind: HtmlNodeKind::Text((*text).to_owned()) });
        }
    }
    document
}

fn main() {
    let samples: &[(&str, &[(&str, &str)])] = &[
        ("", &[]),
        (" \t\r\n\x0c", &[]),
        ("<P>one", &[("p", "one")]),
        ("<P>one<P>two", &[("p", "one"), ("p", "two")]),
        ("<P>one<H1>two</H1>", &[("p", "one"), ("h1", "two")]),
        ("<H1></H1>", &[("h1", "")]),
        ("<p>case</P><h1>lower</h1>", &[("p", "case"), ("h1", "lower")]),
        ("<P>left\r\nright &lt;&gt;&amp; &bogus;</P>", &[("p", "left\nright <>& &bogus;")]),
        ("<P>&amp;lt;</P>", &[("p", "&lt;")]),
        ("<P>α🙂</P><h1>é🧪</h1>", &[("p", "α🙂"), ("h1", "é🧪")]),
        ("\r\n<P>a\rb</P>\t", &[("p", "a\rb")]),
    ];
    let mut checks = 0usize;
    for (source, rows) in samples {
        let actual = parse_html2_paragraphs_1995(source).unwrap_or_else(|error| panic!("{source:?}: {error}"));
        assert_eq!(actual, expected(rows), "arena mismatch for {source:?}");
        checks += 1;
    }

    let invalid = [
        "outside", "</P>", "</H1>", "<H1>open", "<H1><P>x</P></H1>",
        "<H1><H1>x</H1></H1>", "<P><H1>x</P></H1>", "<P attr>x</P>",
        "<!--comment-->", "<!DOCTYPE html>", "<P/>x", "<P>ok</P>tail",
        "<P>é<bad</P>", "é<P>x</P>",
    ];
    for source in invalid {
        let result = catch_unwind(AssertUnwindSafe(|| parse_html2_paragraphs_1995(source)));
        assert!(result.is_ok(), "parser panicked on {source:?}");
        assert_eq!(result.unwrap(), Err(Html2ParagraphsError::InvalidMarkup), "accepted {source:?}");
        checks += 1;
    }

    let tags = ["<P>", "</P>", "<H1>", "</H1>"];
    for tag in tags {
        for cut in 1..tag.len() {
            let source = format!("<P>α{}tail</P>", &tag[..cut]);
            let result = catch_unwind(AssertUnwindSafe(|| parse_html2_paragraphs_1995(&source)));
            assert!(result.is_ok(), "tag-width panic for {source:?}");
            assert_eq!(result.unwrap(), Err(Html2ParagraphsError::InvalidMarkup), "accepted truncated tag {source:?}");
            checks += 1;
        }
    }
    println!("HWEB41_CHECKS {checks}");
}
"""
    cargo_toml = f'''[package]
name = "hweb41-source-probe"
version = "0.1.0"
edition = "2024"

[dependencies]
coding_adventures_historical_web = {{ path = "{PACKAGE.as_posix()}" }}
'''
    with tempfile.TemporaryDirectory(prefix="hweb41-rust-probe-") as directory:
        scratch = Path(directory)
        (scratch / "src").mkdir()
        (scratch / "Cargo.toml").write_text(cargo_toml)
        (scratch / "src/main.rs").write_text(harness)
        environment = {
            **os.environ,
            "CARGO_TARGET_DIR": str(scratch / "target"),
            "CARGO_NET_OFFLINE": "true",
            "CARGO_INCREMENTAL": "0",
        }
        result = subprocess.run(
            [
                "cargo",
                "+1.100.0",
                "run",
                "--offline",
                "--quiet",
                "--manifest-path",
                str(scratch / "Cargo.toml"),
            ],
            cwd=REPO / "code/packages/rust",
            text=True,
            capture_output=True,
            check=True,
            timeout=300,
            env=environment,
        )
    for line in result.stdout.splitlines():
        if line.startswith("HWEB41_CHECKS "):
            return int(line.removeprefix("HWEB41_CHECKS "))
    raise RuntimeError("public Rust API harness did not report a count")


def run() -> None:
    transition_rows = (
        ("OUT/P_START", ("P_START", "EOF"), "SAT"),
        ("OUT/P_END", ("P_END", "EOF"), "UNSAT"),
        ("OUT/H1_START", ("H1_START", "H1_END", "EOF"), "SAT"),
        ("OUT/H1_END", ("H1_END", "EOF"), "UNSAT"),
        ("OUT/EOF", ("EOF",), "SAT"),
        ("P/P_START", ("P_START", "P_START", "EOF"), "SAT"),
        ("P/P_END", ("P_START", "P_END", "EOF"), "SAT"),
        ("P/H1_START", ("P_START", "H1_START", "H1_END", "EOF"), "SAT"),
        ("P/H1_END", ("P_START", "H1_END", "EOF"), "UNSAT"),
        ("P/EOF", ("P_START", "EOF"), "SAT"),
        ("H1/P_START", ("H1_START", "P_START", "H1_END", "EOF"), "UNSAT"),
        ("H1/P_END", ("H1_START", "P_END", "EOF"), "UNSAT"),
        ("H1/H1_START", ("H1_START", "H1_START", "H1_END", "EOF"), "UNSAT"),
        ("H1/H1_END", ("H1_START", "H1_END", "EOF"), "SAT"),
        ("H1/EOF", ("H1_START", "EOF"), "UNSAT"),
    )
    for label, trace, expected in transition_rows:
        _expect(
            label,
            _transition_model(length=len(trace), trace=trace),
            expected,
        )

    weakened = (
        ("required-P-end mutant", ("P_START", "EOF"), "require-p-end", "UNSAT"),
        ("optional-H1-end mutant", ("H1_START", "EOF"), "allow-h1-eof", "SAT"),
        (
            "P implicit-close weakened",
            ("P_START", "H1_START", "H1_END", "EOF"),
            "require-p-end-before-h1",
            "UNSAT",
        ),
        (
            "P-inside-H1 weakened",
            ("H1_START", "P_START", "H1_END", "EOF"),
            "allow-p-inside-h1",
            "SAT",
        ),
        (
            "nested-H1 weakened",
            ("H1_START", "H1_START", "H1_END", "EOF"),
            "allow-nested-h1",
            "SAT",
        ),
    )
    for label, trace, mutant, expected in weakened:
        _expect(
            label,
            _transition_model(length=len(trace), trace=trace, mutant=mutant),
            expected,
        )

    symbolic = (
        ("any strict complete marker trace", 4, (), None, "SAT"),
        ("H1 cannot reach EOF open", 2, ("H1_START",), None, "UNSAT"),
        ("H1 EOF weakened witness", 2, ("H1_START",), "allow-h1-eof", "SAT"),
        ("P may reach EOF open", 2, ("P_START",), None, "SAT"),
        ("required P-end weakened relation", 2, ("P_START",), "require-p-end", "UNSAT"),
        (
            "P closes at following H1",
            4,
            ("P_START", "H1_START", "H1_END"),
            None,
            "SAT",
        ),
    )
    for label, length, require, mutant, expected in symbolic:
        _expect(
            label,
            _transition_model(
                length=length,
                require=require,
                mutant=mutant,
                seek_nonroot_final=False,
            ),
            expected,
        )

    replay_count = _rust_api_probe()
    print(
        "Independent 3-mode × 5-event SAT relation covered all 15 state/event "
        "pairs, 5 weakened controls, and 6 symbolic queries."
    )
    print(
        f"Exact-source Rust public API replay passed {replay_count} focused arena, "
        "UTF-8 boundary, CRLF/entity, truncated-tag, and panic-safety checks."
    )
    print(
        "The transition model covers structural markers only; source replay "
        "covers selected scanner/text boundaries. HWEB06 fixture replay and "
        "broader finite/fuzz corpora are separate native assurance evidence."
    )


if __name__ == "__main__":
    run()
