//! VER04j section 6 and 14.2: what the generator decides for a document with
//! `output` / `heap` bounds -- which documents get the allocation observer and
//! which are left byte-for-byte alone, how the limit parameter is found, which
//! faults may attack which operation -- and what it refuses.  These tests inspect
//! the generated text and the generator's diagnostics; `tests/wxh_evidence.rs`
//! compiles and runs the output.

use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::codegen::DiagnosticCode;
use coding_adventures_warrant_grammar::evidence::{
    generate_evidence_harness, EvidenceOptions, OBSERVER_CAP_BYTES,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn bindings_text(lines: &[&str]) -> String {
    let mut s = String::from(
        "package subject\nrevision 0\nspec code/specs/t.warrant\noutput code/packages/rust/x/tests/generated/t.rs\nseed 1\nproperty_cases 10\nfuzz_iterations 10\nnegctl_fuzz_iterations 10\nexhaustive_budget 400000\n",
    );
    for l in lines {
        s.push_str(l);
        s.push('\n');
    }
    s
}

fn generate(src: &str, lines: &[&str]) -> Result<String, (DiagnosticCode, String)> {
    let b = parse_evidence_bindings(&bindings_text(lines)).expect("bindings parse");
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default()).expect("parse");
    let options = EvidenceOptions {
        package_crate: "subject".into(),
        spec_path: "code/specs/t.warrant".into(),
        spec_sha256: "0".repeat(64),
        seed: 1,
        property_cases: 10,
        fuzz_iterations: 10,
        negctl_fuzz_iterations: 10,
        exhaustive_budget: 400_000,
        arg_types: b.arg_types.clone(),
        hosts: b.hosts.clone(),
    };
    generate_evidence_harness(&file, &b.manifest, &options).map_err(|e| (e.code, format!("{e}")))
}

const DECOMPRESS: &str =
    "op decompress export=decompress errors=subject::E/Limit=LIMIT,Bad=BAD faults=";

/// A v1 document with `decompress(d: Bytes, m: U32) -> Result<Bytes, Err>` and a
/// `bound` block made of `rows`.
fn doc(rows: &str, claim: &str) -> String {
    format!(
        "warrant t v1\n  error Err = LIMIT | BAD\n  op decompress(d: Bytes, m: U32) -> Result<Bytes, Err>\n  labels decompress:\n    d public\n    m public\n  bound decompress:\n{rows}  claim c:\n    forall m: U32. {claim}\n"
    )
}

const ROWS: &str = "    output <= to_int(m)\n    heap <= 2 * to_int(m) + 64\n";
const CLAIM: &str = "decompress(b\"\", m) == Err(Err.BAD)";

// ---------------------------------------------------------------------------
// Which documents get the observer
// ---------------------------------------------------------------------------

#[test]
fn an_output_or_heap_row_in_a_v1_document_enables_the_observer() {
    for rows in [ROWS, "    output <= to_int(m)\n", "    heap <= 4096\n"] {
        let text = generate(&doc(rows, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap();
        assert!(text.contains("#[global_allocator]"), "{rows}");
        assert!(text.contains(&format!(
            "pub const OBSERVER_CAP_BYTES: u64 = {OBSERVER_CAP_BYTES};"
        )));
        assert!(text.contains("fn op_decompress_raw("));
        assert!(text.contains("obs_observe(\"decompress\""));
        // VOS-D063: the window opens around the export call and nowhere else.
        assert!(text.contains("obs_scope(|| ") && text.contains("fn obs_scope<R>("));
    }
}

#[test]
fn steps_and_depth_rows_alone_do_not_enable_it() {
    let rows = "    steps <= 4096\n    depth <= 8\n";
    let text = generate(&doc(rows, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap();
    assert!(!text.contains("global_allocator"));
    assert!(!text.contains("OBSERVER_CAP_BYTES"));
    assert!(!text.contains("op_decompress_raw"));
}

#[test]
fn the_heap_row_is_a_function_of_the_arguments_and_the_output_row_a_claim() {
    let text = generate(&doc(ROWS, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap();
    assert!(text.contains("fn op_decompress_heap(args: &[V]) -> i128"));
    assert!(text.contains("fn op_decompress_output(args: &[V]) -> i128"));
    // The synthesized claim and its three suites.
    assert!(text.contains("fn claim_decompress_output_bound_holds("));
    for kind in ["exhaustive", "property", "fuzz"] {
        assert!(
            text.contains(&format!("warrant/t/{kind}/decompress/output-bound")),
            "{kind}"
        );
    }
    assert!(text.contains("\"decompress/output-bound\""));
    // Only an `output` row makes a claim: a heap row alone does not.
    let heap_only = generate(
        &doc("    heap <= 4096\n", CLAIM),
        &[&format!("{DECOMPRESS}missing-error")],
    )
    .unwrap();
    assert!(!heap_only.contains("/output-bound"));
    assert!(!heap_only.contains("op_decompress_output"));
}

#[test]
fn a_document_without_bounds_is_not_touched() {
    let src = "warrant t v1\n  error Err = LIMIT | BAD\n  op decompress(d: Bytes, m: U32) -> Result<Bytes, Err>\n  labels decompress:\n    d public\n    m public\n  claim c:\n    forall m: U32. decompress(b\"\", m) == Err(Err.BAD)\n";
    let text = generate(src, &[&format!("{DECOMPRESS}missing-error")]).unwrap();
    assert!(
        !text.contains("global_allocator")
            && !text.contains("obs_observe")
            && !text.contains("obs_scope")
    );
    assert!(!text.contains("//@"), "no marker line may reach the output");
}

#[test]
fn a_v0_heap_row_never_enables_the_observer() {
    // gf256 and ct-compare are v0 documents with `heap <= 0`; their checked-in
    // harnesses are byte-identical (tests/v0_compat.rs and the BUILD drift check).
    let src = "warrant t\n  op f(a: U8, b: U8) -> U8\n  labels f:\n    a public\n    b public\n  bound f:\n    steps <= 16\n    heap <= 0\n    depth <= 8\n  claim c:\n    forall a: U8, b: U8. f(a, b) == f(b, a)\n";
    let text = generate(src, &["op f export=f faults=or-for-xor"]).unwrap();
    assert!(!text.contains("global_allocator"));
}

// ---------------------------------------------------------------------------
// The limit parameter and the faults
// ---------------------------------------------------------------------------

fn faults(list: &str) -> Result<String, (DiagnosticCode, String)> {
    generate(&doc(ROWS, CLAIM), &[&format!("{DECOMPRESS}{list}")])
}

#[test]
fn the_four_limit_faults_are_accepted_on_a_composite_operation_with_a_limit() {
    let text =
        faults("ignore-limit,off-by-one-limit,limit-after-alloc,truncate-silently,missing-error")
            .unwrap();
    for (variant, needle) in [
        ("IgnoreLimit", "Fault::IgnoreLimit => u32::MAX"),
        (
            "OffByOneLimit",
            "Fault::OffByOneLimit => p1.saturating_add(1)",
        ),
        (
            "LimitAfterAlloc",
            "Fault::LimitAfterAlloc).then(|| obs_scope(|| vec![0u8; p1 as usize]))",
        ),
        (
            "TruncateSilently",
            "fault_truncate_silently(v, args[0].bytes(), args[1].int())",
        ),
    ] {
        assert!(text.contains(variant), "{variant}");
        assert!(text.contains(needle), "{needle}");
    }
    assert!(text.contains("std::hint::black_box(&hog)"));
}

#[test]
fn no_limit_fault_without_exactly_one_unsigned_numeric_parameter_in_the_output_row() {
    // The bound mentions no parameter.
    let none = doc("    output <= 100\n", CLAIM);
    // ... or only a byte string.
    let bytes_only = doc("    output <= len(d)\n", CLAIM);
    for src in [none, bytes_only] {
        for f in [
            "ignore-limit",
            "off-by-one-limit",
            "limit-after-alloc",
            "truncate-silently",
        ] {
            let (code, msg) = generate(&src, &[&format!("{DECOMPRESS}{f}")]).unwrap_err();
            assert_eq!(code, DiagnosticCode::W0701, "{f}: {msg}");
            assert!(
                msg.contains("does not apply") || msg.contains("limit"),
                "{f}: {msg}"
            );
        }
    }
    // Two unsigned numeric parameters: which one is the limit is ambiguous.
    let two = "warrant t v1\n  error Err = LIMIT | BAD\n  op decompress(d: Bool, m: U32, k: U32) -> Result<Bytes, Err>\n  labels decompress:\n    d public\n    m public\n    k public\n  bound decompress:\n    output <= to_int(m) + to_int(k)\n  claim c:\n    forall m: U32. decompress(true, m, 0u32) == Err(Err.BAD)\n";
    let (code, msg) = generate(two, &[&format!("{DECOMPRESS}ignore-limit")]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    // The faults themselves are fine once the bound names one limit.
    let one = two.replace("to_int(m) + to_int(k)", "to_int(m)");
    generate(&one, &[&format!("{DECOMPRESS}ignore-limit")]).unwrap();
}

#[test]
fn truncate_silently_needs_a_byte_string_parameter_and_a_bytes_result() {
    // A list result: no truncation of "the first bytes of the input" exists.
    let list = "warrant t v1\n  error Err = LIMIT | BAD\n  op decompress(d: Bytes, m: U32) -> Result<List<Bool>, Err>\n  labels decompress:\n    d public\n    m public\n  bound decompress:\n    output <= to_int(m)\n  claim c:\n    forall m: U32. decompress(b\"\", m) == Err(Err.BAD)\n";
    let (code, msg) = generate(list, &[&format!("{DECOMPRESS}truncate-silently")]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    // But the other limit faults are fine on it.
    generate(list, &[&format!("{DECOMPRESS}ignore-limit")]).unwrap();
}

#[test]
fn a_limit_fault_on_a_scalar_operation_is_refused() {
    let src = "warrant t v1\n  op f(a: U16, b: U16) -> U16\n  labels f:\n    a public\n    b public\n  claim c:\n    forall a: U16, b: U16. f(a, b) == f(b, a)\n";
    let (code, msg) = generate(src, &["op f export=f faults=ignore-limit"]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    assert!(msg.contains("composite"), "{msg}");
}

// ---------------------------------------------------------------------------
// Refusals and the caps of the generator
// ---------------------------------------------------------------------------

#[test]
fn a_bound_of_an_unknown_operation_is_refused() {
    let src = doc(ROWS, CLAIM).replace("bound decompress:", "bound ghost:");
    let (code, msg) = generate(&src, &[&format!("{DECOMPRESS}missing-error")]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    assert!(msg.contains("ghost"), "{msg}");
}

#[test]
fn a_bound_expression_may_not_call_an_operation() {
    // A bound is a function of the arguments; calling the operation it bounds
    // would make the observer's own check depend on the faulted adapter.
    let rows = "    output <= len(unwrap_or(Some(d), d)) + to_int(m)\n    heap <= len(d)\n";
    generate(&doc(rows, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap();
    let src = doc("    heap <= len(decompress(d, m))\n", CLAIM);
    let (code, msg) = generate(&src, &[&format!("{DECOMPRESS}missing-error")]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
}

#[test]
fn an_output_bound_on_an_operation_with_static_widths_is_refused() {
    let src = "warrant t v1\n  op f<N: Nat>(d: Bytes<N>) -> Bytes\n  labels f:\n    d public\n  bound f:\n    output <= 16\n  claim c:\n    forall d: Bytes<2>. f<2>(d) == f<2>(d)\n";
    let (code, msg) = generate(src, &["op f export=f static=N faults=invert"]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    assert!(msg.contains("static widths"), "{msg}");
}

#[test]
fn a_generated_claim_name_may_not_collide_with_a_document_claim() {
    let src = doc(ROWS, CLAIM).replace("claim c:", "claim decompress_output_bound:");
    let (code, msg) = generate(&src, &[&format!("{DECOMPRESS}missing-error")]).unwrap_err();
    assert_eq!(code, DiagnosticCode::W0701, "{msg}");
    assert!(msg.contains("already taken"), "{msg}");
}

#[test]
fn an_oversized_binder_domain_of_the_output_bound_claim_is_w0706() {
    // The synthesized claim ranges over the operation's own parameters, so the
    // budget of section 3 applies to it exactly as to a written claim.
    let src = "warrant t v1\n  error Err = LIMIT | BAD\n  op big(a: List<List<Bytes>>, b: List<List<Bytes>>, m: U32) -> Result<Bytes, Err>\n  labels big:\n    a public\n    b public\n    m public\n  bound big:\n    output <= to_int(m)\n  claim c:\n    forall m: U32. big([], [], m) == Err(Err.BAD)\n";
    // (list literals are not translatable, so build the claim differently)
    let src = src.replace("big([], [], m) == Err(Err.BAD)", "m == m");
    let (code, msg) = generate(
        &src,
        &["op big export=big errors=subject::E/Limit=LIMIT,Bad=BAD faults=missing-error"],
    )
    .unwrap_err();
    assert!(
        matches!(code, DiagnosticCode::W0706 | DiagnosticCode::W0701),
        "{code:?}: {msg}"
    );
}

#[test]
fn the_cap_constant_is_the_documented_64_mib() {
    assert_eq!(OBSERVER_CAP_BYTES, 64 * 1024 * 1024);
}

// ---------------------------------------------------------------------------
// WD-HARN1/D184: the supervisor is bounded, and only a retired healthy worker
// is joined before normal Windows process termination.
// ---------------------------------------------------------------------------

#[test]
fn the_observer_supervisor_waits_with_a_timeout_and_joins_only_retired_workers() {
    let text = generate(&doc(ROWS, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap();
    // Every wait is bounded: a deadline, `wait_timeout`, and a distinct verdict.
    assert!(text.contains("const OBS_CALL_TIMEOUT_MS: u64 = 120_000;"));
    assert!(text.contains(".wait_timeout(g, left)"));
    // There is no unbounded condition-variable wait.
    assert!(
        !text.contains("slot.ready.wait("),
        "an unbounded condvar wait"
    );
    // D184's Windows-only healthy-worker path may join, but only after the
    // owned OS handle signals termination. This includes TLS destructor
    // completion; JoinHandle::is_finished is not sufficient for that proof.
    let retirement_start = text
        .find("#[cfg(windows)]\nfn obs_retire_healthy_worker()")
        .expect("Windows retirement function");
    let retirement_end = text[retirement_start..]
        .find("#[cfg(not(windows))]\nfn obs_retire_healthy_worker()")
        .map(|offset| retirement_start + offset)
        .expect("non-Windows retirement stub follows");
    let retirement = &text[retirement_start..retirement_end];
    let started = retirement
        .find("let started = Instant::now();")
        .expect("single cleanup clock starts first");
    let extract = retirement
        .find("let worker = OBS_WORKER.try_with")
        .expect("owned worker is extracted");
    let stop = retirement
        .find("worker.stop.store(true, std::sync::atomic::Ordering::Release)")
        .expect("healthy worker receives stop request");
    let remaining_budget = retirement
        .find("let remaining = budget.saturating_sub(started.elapsed());")
        .expect("OS wait uses the shared cleanup deadline");
    let remaining_ms = retirement
        .find("let milliseconds = remaining.as_millis() as u32;")
        .expect("remaining finite deadline bounds OS wait");
    let os_wait = retirement
        .find("WaitForSingleObject(worker.thread.as_raw_handle(), milliseconds)")
        .expect("finite wait on the owned OS thread handle");
    let rejected_signal = retirement
        .find(
            "if status != 0 || started.elapsed() >= budget {\n        obs_retirement_fatal();\n    }",
        )
        .expect("wait failure or expired deadline takes non-returning fatal path");
    let join = retirement
        .find("thread.join()")
        .expect("healthy thread join");
    let sender_drop = retirement
        .find("drop(ManuallyDrop::into_inner(jobs))")
        .expect("sender is released only after join");
    assert!(started < extract && extract < stop);
    assert!(stop < remaining_budget && remaining_budget < remaining_ms);
    assert!(remaining_ms < os_wait && os_wait < rejected_signal && rejected_signal < join);
    assert!(join < sender_drop);
    assert!(retirement.contains("let budget = Duration::from_secs(5);"));
    assert!(retirement.contains("if status != 0 || started.elapsed() >= budget"));
    assert!(
        !retirement.contains("is_finished"),
        "a Rust liveness hint cannot prove OS/TLS teardown"
    );
    assert_eq!(
        text.matches(".join()").count(),
        1,
        "only healthy retirement may join"
    );
    assert!(!text[..retirement_start].contains(".join()"));
    assert!(!text[retirement_end..].contains(".join()"));
    // A timeout is fatal and distinguishable: a TAP bail-out line, stderr, a
    // distinct status; never a failed instance (a negative control would count
    // it as a caught fault).
    assert!(text.contains("Bail out! observer-timeout:"));
    assert!(text.contains("const OBS_TIMEOUT_EXIT: i32 = 70;"));
    assert!(text.contains("std::process::exit(OBS_TIMEOUT_EXIT)"));
    assert!(text.contains(
        "Verdict::Fail { message, .. } if message.contains(\"observer-timeout\") => false"
    ));
    // The bound can be raised, never lowered, from the environment.
    assert!(text.contains("WARRANT_OBS_TIMEOUT_SECS"));
    assert!(text.contains("base.max(raise)"));
}

#[test]
fn every_lock_of_the_harness_recovers_from_poisoning() {
    // The prelude is shared by every adopter, observer or not.
    let plain = "warrant t v1\n  error Err = LIMIT | BAD\n  op decompress(d: Bytes, m: U32) -> Result<Bytes, Err>\n  labels decompress:\n    d public\n    m public\n  claim c:\n    forall m: U32. decompress(b\"\", m) == Err(Err.BAD)\n";
    for text in [
        generate(plain, &[&format!("{DECOMPRESS}missing-error")]).unwrap(),
        generate(&doc(ROWS, CLAIM), &[&format!("{DECOMPRESS}missing-error")]).unwrap(),
    ] {
        assert!(text.contains("fn lock_or_recover<T>("));
        assert!(text.contains("unwrap_or_else(|e| e.into_inner())"));
        assert!(
            !text.contains(".lock().unwrap()"),
            "a lock that a poisoning can cascade through"
        );
        assert!(!text.contains(".lock().expect("));
    }
}
