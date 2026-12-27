//! The Markdown report, made from the JSON results and nothing else.

use serde_json::Value;
use std::fmt::Write as _;

fn text(v: &Value) -> String {
    match v {
        Value::Null => "n/a".to_owned(),
        Value::String(s) => s.replace('|', "\\|").replace('\n', " "),
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            if x.abs() >= 100.0 {
                format!("{x:.0}")
            } else {
                format!("{x:.3}")
            }
        }
        other => other.to_string().replace('|', "\\|"),
    }
}

/// `median [low, high]`.
fn with_ci(v: &Value, median: &str) -> String {
    if v.is_null() {
        return "n/a".to_owned();
    }
    if v["ci_low"].is_null() {
        format!("{} [no CI]", text(&v[median]))
    } else {
        format!(
            "{} [{}, {}]",
            text(&v[median]),
            text(&v["ci_low"]),
            text(&v["ci_high"])
        )
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn pairs(out: &mut String, v: &Value) {
    let Some(map) = v.as_object() else { return };
    for (key, value) in map {
        let _ = writeln!(out, "- {key}: {}", text(value));
    }
}

/// The parts of schema 2 after the judged medians: the two pools apart, the
/// rows that are not judged, and how each row was classified.
fn rows_by_row(out: &mut String, h: &Value) {
    let ratios = &h["safex_time_over_pikevm"];
    for key in ["all_searches_workloads", "all_searches_corpus"] {
        let _ = writeln!(out, "- {key}: {}", with_ci(&ratios[key], "median"));
    }
    let _ = writeln!(out, "\n### Not judged\n");
    for key in ["unjudged_scan", "unjudged_sparse_vm", "unjudged_idle"] {
        let _ = writeln!(out, "- {key}: {}", with_ci(&ratios[key], "median"));
    }
    let _ = writeln!(
        out,
        "\n| pattern | prefilter | dense text | operation | PikeVM work | candidates | VM bytes | judged |\
         \n|---|---|---|---|---|---|---|---|"
    );
    for p in list(&h["patterns"]) {
        let Some(rows) = p["rows"].as_object() else {
            continue;
        };
        for (operation, row) in rows {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {operation} | {} | {} | {} | {} |",
                text(&p["name"]),
                text(&p["stratum_reason"]),
                text(&p["dense_kind"]),
                text(&row["pikevm_work"]),
                text(&row["pikevm_candidates"]),
                text(&row["pikevm_vm_bytes"]),
                text(&row["judged"])
            );
        }
    }
    let _ = writeln!(out);
}

fn h1(out: &mut String, h: &Value) {
    let _ = writeln!(out, "\n## H1: speed\n");
    let _ = writeln!(
        out,
        "Haystacks of {} bytes. SafeX budgets are raised for throughput. \
         Medians with 95% confidence intervals.\n",
        text(&h["haystack_bytes"])
    );
    // Old result files have no `baseline` field. Say what they measured, so
    // that a re-rendered report cannot be taken for a new one.
    let _ = writeln!(
        out,
        "Baseline: {}.\n",
        h["baseline"]
            .as_str()
            .unwrap_or("regex-pikevm without a prefilter (an earlier run)")
    );
    // Old result files have no `headline_texts`: their judged ratio was taken
    // over the sparse miss text.
    let dense = !h["headline_texts"].is_null();
    // Schema 2 judges row by row. A file without the field is rendered as
    // what it measured.
    let by_row = h["schema"].as_u64().is_some_and(|s| s >= 2);
    if by_row {
        let _ = writeln!(
            out,
            "`is_match` and `find` are timed on a sparse miss text, which holds \
             no digits, capitals or punctuation, and `is_match_dense` and \
             `find_dense` on a dense one of near misses. Each row (one pattern, \
             one operation) is classified on its own: `scan` if the PikeVM's \
             prefilter is exact for the pattern, else `vm` if it steps at least \
             half of the text's bytes with its VM. Below that, a row with a \
             prefilter is `scan` and one without is `idle` (an anchored pattern, \
             given up at once). \
             A `single-run` dense text measures sustained stepping, not \
             restarts. Only `vm` rows of the dense and hit texts are judged. \
             Intervals resample whole patterns.\n"
        );
    } else if dense {
        let _ = writeln!(
            out,
            "`is_match` and `find` are timed on a sparse miss text, which holds \
             no digits, capitals or punctuation, and `is_match_dense` and \
             `find_dense` on a dense one of near misses. On the sparse text a \
             PikeVM with a prefilter runs only a literal scan, and SafeX's \
             start-character skip, where it has one, is a scan too, so those \
             rows compare scanners. (`email-like` and `suffix` may begin with \
             any letter and have no prefilter, so their VM does run there.) The \
             sparse rows are not judged. The bar is judged on the dense rows and \
             `find_all` of the headline stratum. A pattern whose prefilter \
             finds only real matches makes the PikeVM only scan on any text \
             with no match, so all its rows are in the scan stratum.\n"
        );
    }
    let operations: &[&str] = if dense {
        &[
            "is_match",
            "find",
            "find_all",
            "is_match_dense",
            "find_dense",
        ]
    } else {
        &["is_match", "find", "find_all"]
    };
    for operation in operations {
        let _ = writeln!(out, "### {operation}, MB/s\n");
        let _ = writeln!(out, "| pattern | engine | MB/s |\n|---|---|---|");
        for p in list(&h["patterns"]) {
            let Some(engines) = p["engines"].as_object() else {
                continue;
            };
            for (engine, m) in engines {
                let _ = writeln!(
                    out,
                    "| {} | {engine} | {} |",
                    text(&p["name"]),
                    with_ci(&m[*operation], "median_mb_s")
                );
            }
        }
    }
    let _ = writeln!(out, "\n### Compile time, microseconds\n");
    const COLUMNS: [&str; 5] = [
        "safex_regex_dialect",
        "safex_ir_with_ambiguity_check",
        "safex_ir_without_ambiguity_check",
        "regex_meta",
        "regex_pikevm",
    ];
    let _ = writeln!(out, "| pattern | {} | verdict |", COLUMNS.join(" | "));
    let _ = writeln!(out, "|---|{}---|", "---|".repeat(COLUMNS.len()));
    for p in list(&h["patterns"]) {
        let cells: Vec<String> = COLUMNS
            .iter()
            .map(|c| {
                p["compile"][c]["median"]
                    .as_f64()
                    .map_or("n/a".to_owned(), |ns| format!("{:.2}", ns / 1_000.0))
            })
            .collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            text(&p["name"]),
            cells.join(" | "),
            text(&p["compile"]["ambiguity_verdict"])
        );
    }
    let ratios = &h["safex_time_over_pikevm"];
    let _ = writeln!(out, "\n### SafeX time over PikeVM time, median of ratios\n");
    let judged: &[&str] = if dense {
        &["is_match_dense", "find_dense", "find_all", "all_searches"]
    } else {
        &["is_match", "find", "find_all", "all_searches"]
    };
    for key in judged {
        let _ = writeln!(out, "- {key}: {}", with_ci(&ratios[*key], "median"));
    }
    if by_row {
        rows_by_row(out, h);
    } else if dense {
        let _ = writeln!(
            out,
            "\nScan stratum, not judged (`is_match` and `find` are on the sparse \
             miss text):\n"
        );
        for key in ["is_match", "find", "scan"] {
            let _ = writeln!(out, "- {key}: {}", with_ci(&ratios[key], "median"));
        }
        let _ = writeln!(out, "\n| pattern | stratum | reason |\n|---|---|---|");
        for p in list(&h["patterns"]) {
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                text(&p["name"]),
                text(&p["stratum"]),
                text(&p["stratum_reason"])
            );
        }
        let _ = writeln!(out);
    }
    if h["schema"].as_u64().is_some_and(|schema| schema >= 3) {
        let _ = writeln!(
            out,
            "No fixed performance target is applied. Ratios describe observed \
             costs; scan and idle cases remain reported separately.\n"
        );
    } else {
        let _ = writeln!(
            out,
            "- within the 1.5x bar: {}\n\nThe DFA engines (regex-meta, regex-automata-hybrid) are \
             reported above; no parity with them is claimed.",
            text(&ratios["within_bar"])
        );
    }
    let _ = writeln!(out, "\n### Corpus patterns\n");
    let c = &h["corpus"];
    for key in ["available", "tried", "not_expressible_by_all", "measured"] {
        let _ = writeln!(out, "- {key}: {}", text(&c[key]));
    }
    if !c["measured_with_prefilter"].is_null() {
        let _ = writeln!(
            out,
            "- measured_with_prefilter: {}",
            text(&c["measured_with_prefilter"])
        );
    }
    for key in [
        "measured_in_scan_stratum",
        "measured_in_headline_stratum",
        "rows_judged",
        "rows_dropped_as_scan",
        "rows_dropped_as_idle",
    ] {
        if !c[key].is_null() {
            let _ = writeln!(out, "- {key}: {}", text(&c[key]));
        }
    }
    let _ = writeln!(out, "- failures: {}", list(&c["failures"]).len());
    for f in list(&h["failures"]) {
        let _ = writeln!(
            out,
            "\n**Not measured:** {}: {}",
            text(&f["name"]),
            text(&f["why"])
        );
    }
    let it = &h["iteration"];
    let _ = writeln!(
        out,
        "\n### Single search against all matches: `.*[^A-Z]\\|[A-Z]` on AAAA\n"
    );
    if !it["failed"].is_null() {
        let _ = writeln!(out, "Not measured: {}", text(&it["failed"]));
        return;
    }
    let _ = writeln!(
        out,
        "| engine | n | find, ns | find_all, ns |\n|---|---|---|---|"
    );
    for e in list(&it["engines"]) {
        for s in list(&e["sizes"]) {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                text(&e["engine"]),
                text(&s["n"]),
                with_ci(&s["find_ns"], "median"),
                with_ci(&s["find_all_ns"], "median")
            );
        }
    }
    let _ = writeln!(out, "\nGrowth exponents (1 is linear, 2 quadratic):\n");
    for e in list(&it["engines"]) {
        let _ = writeln!(
            out,
            "- {}: find {}, find_all {}",
            text(&e["engine"]),
            text(&e["find_growth_exponent"]),
            text(&e["find_all_growth_exponent"])
        );
    }
}

fn h2(out: &mut String, h: &Value) {
    let _ = writeln!(out, "\n## H2: safety\n");
    let _ = writeln!(out, "- patterns: {}", text(&h["patterns"]));
    let _ = writeln!(
        out,
        "- translated by SafeX: {}",
        text(&h["safex_translated"])
    );
    let _ = writeln!(out, "- attack strings: {}", text(&h["attack_strings"]));
    let _ = writeln!(out, "\n### Modelled bound\n");
    pairs(out, &h["bound"]);
    let _ = writeln!(out, "\n### Backtracking engine (PCRE2)\n");
    if h["backtracker"].is_null() {
        let _ = writeln!(out, "Not run: built without the `pcre2` feature.");
        return;
    }
    if h["backtracker"]["controls"]["passed"] != true {
        let _ = writeln!(
            out,
            "**The controls failed: the findings below are not valid.**\n"
        );
    }
    pairs(out, &h["backtracker"]);
    let _ = writeln!(
        out,
        "\n`super_linear` counts patterns whose time grew more than 8 times over a four times \
         longer text, or on which PCRE2 reached one of its limits (`of_those_at_its_limit`). A \
         limit is not a measured growth. The match limit applies to each start position, not to \
         a whole search, so it does not bound a search's time: a search is also stopped at \
         `deadline_ns`. A stopped search counts as growth only if the time it ran is already \
         more than 8 times the short one's; otherwise the pattern is in \
         `not_screened_deadline`, not shown to be linear. A pattern in \
         `safex_growth_unknown` had a SafeX run end in an error: it is not shown to be linear."
    );
}

fn h4(out: &mut String, h: &Value) {
    let _ = writeln!(out, "\n## H4: fewer bugs\n");
    let _ = writeln!(
        out,
        "| format | built-in passes | patterns measured | core failures [95% CI] | \
         core false accept | with strict vectors |\n|---|---|---|---|---|---|"
    );
    for f in list(&h["formats"]) {
        let c = &f["hand_written"];
        let cell = |key: &str| {
            let r = &c[key];
            match (
                r["rate"].as_f64(),
                r["ci_low"].as_f64(),
                r["ci_high"].as_f64(),
            ) {
                (Some(p), Some(l), Some(h)) => {
                    format!("{:.1}% [{:.1}, {:.1}]", p * 100.0, l * 100.0, h * 100.0)
                }
                _ => "n/a".to_owned(),
            }
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            text(&f["format"]),
            text(&f["built_in_passes"]),
            text(&c["core_any_failure"]["of"]),
            cell("core_any_failure"),
            cell("core_false_accept"),
            cell("with_strict_any_failure"),
        );
    }
    for f in list(&h["formats"]) {
        if !f["built_in_problem"].is_null() {
            let _ = writeln!(
                out,
                "\n**{}: no comparison.** {}",
                text(&f["format"]),
                text(&f["built_in_problem"])
            );
        }
    }
}

/// Render a results document.
pub fn markdown(results: &Value) -> String {
    let mut out = String::from("# SafeX evaluation results\n\n");
    if results["mode"] != "full" {
        out.push_str(
            "**Smoke run.** It checks that the harness works. None of these numbers \
             is a result.\n\n",
        );
    }
    out.push_str("## Machine\n\n");
    pairs(&mut out, &results["machine"]);
    for (key, section) in [
        ("h1", h1 as fn(&mut String, &Value)),
        ("h2", h2),
        ("h4", h4),
    ] {
        if !results[key].is_null() {
            section(&mut out, &results[key]);
        }
    }
    out
}
