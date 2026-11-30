//! Compiled writer evidence for the natural tuple successor and its targeted final-field fault.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    fn is_exact_id_checker_child() -> bool {
        std::env::var_os("D189_EMIT_FAULTED_TAP_CHILD").is_some()
    }

    pub mod d189_subject {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Impl {
            pub x: u8,
            pub choice: u8,
        }

        pub fn advance(s: Impl) -> (bool, Impl) {
            (
                true,
                Impl {
                    x: s.x,
                    choice: s.choice,
                },
            )
        }

        pub fn preserve_record(s: Impl) -> Impl {
            s
        }
    }

    include!("generated/d189_evidence.rs");

    /// Child-process entry used to exercise the same `run_main` filtered TAP path as BUILD.
    /// Every other test in this integration-test binary is a no-op in the private child,
    /// so this works without relying on libtest's ordering or passing argv to `run_main`.
    #[test]
    fn emit_faulted_filtered_run_for_exact_id_checker() {
        if is_exact_id_checker_child() {
            let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
            std::process::exit(run_main(&src_dir));
        }
    }

    #[test]
    fn targeted_tuple_slot_one_fault_fails_the_registered_owned_claim() {
        if is_exact_id_checker_child() {
            return;
        }
        let (honest, honest_rows) = build_suite(Fault::None)
            .run_recorded(
                &coding_adventures_test_bootstrap::run::Options::default(),
                &mut Vec::new(),
            )
            .expect("honest generated suite");
        assert_eq!(honest.failed, 0, "{honest_rows:#?}");

        let (faulted, faulted_rows) = build_suite(Fault::Tuple1FieldFlipLast)
            .run_recorded(
                &coding_adventures_test_bootstrap::run::Options::default(),
                &mut Vec::new(),
            )
            .expect("targeted fault suite");
        assert!(
            faulted.failed > 0,
            "fault must affect the actual pair result"
        );
        assert!(faulted_rows.iter().any(|row| {
            row.id == "warrant/d189/negctl/exhaustive/advance/tuple1-field-flip-last" && row.passed()
        }), "the exact registered claim control must detect the selected tuple-slot fault: {faulted_rows:#?}");
        assert!(
            faulted_rows.iter().any(|row| {
                row.id == "warrant/d189/exhaustive/preserve_choice" && !row.passed()
            }),
            "the contract-owned claim itself must fail under the fault: {faulted_rows:#?}"
        );
        assert!(faulted_rows.iter().any(|row| {
            row.id == "warrant/d189/negctl/exhaustive/preserve_record/field-flip-last" && row.passed()
        }), "the legacy direct-record control remains active in the same generated harness: {faulted_rows:#?}");
    }

    #[test]
    fn external_exact_id_checker_accepts_only_the_faulted_contract_point() {
        if is_exact_id_checker_child() {
            return;
        }
        // This checks the generated harness's registered point against the external
        // exact-ID judge. Component-side contract digest ownership is checked separately
        // by vos-link's D189 component tests; these two fixture boundaries are not joined
        // into one end-to-end digest artifact.
        use std::process::Command;

        const CLAIM_ID: &str = "warrant/d189/exhaustive/preserve_choice";
        let child = Command::new(std::env::current_exe().expect("current test executable"))
            .env("D189_EMIT_FAULTED_TAP_CHILD", "1")
            .env("RUST_TEST_NOCAPTURE", "1")
            .env("RUST_TEST_THREADS", "1")
            .env("WARRANT_EVIDENCE_FAULT", "tuple1-field-flip-last")
            .env("WARRANT_EVIDENCE_ATTACK", "advance")
            .env("WARRANT_EVIDENCE_FILTER", "/exhaustive/preserve_choice")
            .env_remove("WARRANT_EVIDENCE_OUT")
            .output()
            .expect("spawn generated run_main child");
        assert_eq!(child.status.code(), Some(1), "{child:?}");
        let tap = String::from_utf8_lossy(&child.stdout);
        assert!(tap.contains("1..1"), "{tap}");
        assert!(tap.contains(&format!("not ok 1 - {CLAIM_ID}")), "{tap}");

        let unique = format!(
            "vos-d189-negctl-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock before epoch")
                .as_nanos()
        );
        let stream_path = std::env::temp_dir().join(unique);
        let stderr_path = stream_path.with_extension("stderr");
        std::fs::write(&stream_path, child.stdout).expect("retain actual generated TAP stream");
        std::fs::write(&stderr_path, child.stderr).expect("retain child diagnostics");
        let checker = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../code/scripts/warrant_negctl.py");
        let python = if cfg!(windows) { "python" } else { "python3" };
        let replay = "import pathlib,sys; sys.stdout.buffer.write(pathlib.Path(sys.argv[1]).read_bytes()); sys.stderr.buffer.write(pathlib.Path(sys.argv[2]).read_bytes()); sys.exit(1)";
        let run_checker = |expected: &str| {
            Command::new(python)
                .arg(&checker)
                .arg("--expect-failure-id")
                .arg(expected)
                .arg("--")
                .arg(python)
                .arg("-c")
                .arg(replay)
                .arg(&stream_path)
                .arg(&stderr_path)
                .env("WARRANT_EVIDENCE_FAULT", "tuple1-field-flip-last")
                .env("WARRANT_EVIDENCE_ATTACK", "advance")
                .env("WARRANT_EVIDENCE_FILTER", "/exhaustive/preserve_choice")
                .output()
                .expect("run external exact-id checker")
        };
        let accepted = run_checker(CLAIM_ID);
        assert!(
            accepted.status.success(),
            "exact registered target should be accepted:\n{}\n{}",
            String::from_utf8_lossy(&accepted.stdout),
            String::from_utf8_lossy(&accepted.stderr)
        );

        let wrong_id = run_checker("warrant/d189/exhaustive/preserve_record_choice");
        assert_eq!(wrong_id.status.code(), Some(1));
        let diagnostic = format!(
            "{}{}",
            String::from_utf8_lossy(&wrong_id.stdout),
            String::from_utf8_lossy(&wrong_id.stderr)
        );
        assert!(diagnostic.contains("found 0"), "{diagnostic}");
        std::fs::remove_file(stream_path).expect("remove test TAP capture");
        std::fs::remove_file(stderr_path).expect("remove test diagnostics capture");
    }
}
