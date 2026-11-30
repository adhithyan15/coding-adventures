//! Compiled writer evidence for the natural tuple successor and its targeted final-field fault.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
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

    #[test]
    fn targeted_tuple_slot_one_fault_fails_the_registered_owned_claim() {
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
}
