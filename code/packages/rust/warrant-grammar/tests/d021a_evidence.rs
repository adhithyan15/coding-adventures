//! The D021a template is compiled and exercised through natural operation
//! adapters so each fault is shown to change the exported successor.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d021a_subject {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum State {
            Idle,
            Ready { value: i16, spare: u16 },
        }
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Cell {
            pub flag: bool,
            pub first: i16,
            pub last: i16,
        }
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct NumericCell {
            pub value: u8,
            pub marker: bool,
        }
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct EnumCell {
            pub mode: State,
            pub marker: bool,
        }

        pub fn init() -> (bool, usize) {
            (true, 0)
        }
        pub fn init_cell() -> Cell {
            Cell {
                flag: false,
                first: i16::MIN,
                last: 0,
            }
        }
        pub fn variant_step(s: State) -> (bool, State) {
            (
                true,
                match s {
                    State::Idle => State::Ready {
                        value: i16::MIN,
                        spare: 0,
                    },
                    State::Ready { .. } => State::Idle,
                },
            )
        }
        pub fn parse(v: bool) -> (State, bool) {
            (
                if v {
                    State::Idle
                } else {
                    State::Ready {
                        value: i16::MIN,
                        spare: 0,
                    }
                },
                v,
            )
        }
        pub fn binary_step(_a: State, b: State) -> (bool, State) {
            (true, b)
        }
        pub fn cell_step(c: Cell) -> (bool, Cell) {
            (
                true,
                Cell {
                    flag: !c.flag,
                    first: c.first + 1,
                    last: c.last + 1,
                },
            )
        }
        pub fn record_step(c: Cell) -> Cell {
            Cell { flag: false, ..c }
        }
        pub fn numeric_step(_c: NumericCell) -> NumericCell {
            NumericCell {
                value: 0,
                marker: false,
            }
        }
        pub fn enum_step(_c: EnumCell) -> EnumCell {
            EnumCell {
                mode: State::Idle,
                marker: false,
            }
        }
    }

    include!("generated/d021a_evidence.rs");

    #[test]
    fn tuple_successors_and_predecessor_payloads_are_non_inert() {
        let idle = V::Con("State", 0, "Idle", vec![]);
        let args = [idle.clone()];
        let honest = op_variant_step(&[], &args, Fault::None);
        let wrong = op_variant_step(&[], &args, Fault::Tuple1WrongCtor);
        assert_ne!(honest, wrong);
        assert_eq!(
            honest,
            V::Tup(vec![
                V::Bool(true),
                V::Con(
                    "State",
                    1,
                    "Ready",
                    vec![V::Fixed(F::I16, i16::MIN as i128), V::Fixed(F::U16, 0)]
                )
            ])
        );
        assert_eq!(wrong, V::Tup(vec![V::Bool(true), idle.clone()]));
        assert_eq!(
            op_variant_step(&[], &args, Fault::DropStateUpdate),
            V::Tup(vec![V::Bool(true), idle])
        );

        assert!(example_variant_step_successor(Fault::None));
        assert!(!example_variant_step_successor(Fault::DropStateUpdate));
        assert!(example_direct_record_initializer(Fault::None));
        assert!(!example_direct_record_initializer(Fault::RecordChange));
        let (honest_summary, _) = build_suite(Fault::None)
            .run_recorded(
                &coding_adventures_test_bootstrap::run::Options::default(),
                &mut Vec::new(),
            )
            .expect("honest generated suite");
        assert_eq!(honest_summary.failed, 0);
        let (faulted_summary, rows) = build_suite(Fault::DropStateUpdate)
            .run_recorded(
                &coding_adventures_test_bootstrap::run::Options::default(),
                &mut Vec::new(),
            )
            .expect("faulted generated suite");
        assert!(faulted_summary.failed > 0);
        assert!(rows
            .iter()
            .any(|row| row.id == "warrant/d021a/example/variant_step_successor" && !row.passed()));
        let two = [
            V::Con("State", 0, "Idle", vec![]),
            V::Con(
                "State",
                1,
                "Ready",
                vec![V::Fixed(F::I16, 1), V::Fixed(F::U16, 2)],
            ),
        ];
        let expected_peer = op_binary_step(&[], &two, Fault::None);
        let (attacked, peer) = attacking("variant_step", || {
            (
                op_variant_step(&[], &args, Fault::DropStateUpdate),
                op_binary_step(&[], &two, Fault::DropStateUpdate),
            )
        });
        assert_ne!(attacked, op_variant_step(&[], &args, Fault::None));
        assert_eq!(
            peer, expected_peer,
            "a same-fault peer remains honest when another op is selected"
        );

        let first = op_parse(&[], &[V::Bool(true)], Fault::None);
        let changed = op_parse(&[], &[V::Bool(true)], Fault::Tuple0WrongCtor);
        assert_ne!(first, changed);
        assert_eq!(
            changed,
            V::Tup(vec![
                V::Con(
                    "State",
                    1,
                    "Ready",
                    vec![V::Fixed(F::I16, i16::MIN as i128), V::Fixed(F::U16, 0)]
                ),
                V::Bool(true)
            ])
        );
    }

    #[test]
    fn tuple_record_fields_and_initializer_cover_edges() {
        let cell = V::Con(
            "Cell",
            0,
            "Cell",
            vec![
                V::Bool(false),
                V::Fixed(F::I16, i16::MIN as i128),
                V::Fixed(F::I16, 0),
            ],
        );
        let args = [cell.clone()];
        let honest = op_cell_step(&[], &args, Fault::None);
        assert_ne!(honest, op_cell_step(&[], &args, Fault::Tuple1FieldZero));
        assert_ne!(honest, op_cell_step(&[], &args, Fault::Tuple1FieldFlip));
        assert_ne!(honest, op_cell_step(&[], &args, Fault::Tuple1BoolFieldFlip));
        assert_ne!(honest, op_cell_step(&[], &args, Fault::Tuple1FieldFlipLast));
        assert_ne!(honest, op_cell_step(&[], &args, Fault::Tuple1RecordChange));
        assert_eq!(op_record_step(&[], &args, Fault::None), cell_result(false));
        assert_eq!(
            op_record_step(&[], &args, Fault::RecordChange),
            cell_result(true)
        );
        let numeric = V::Con(
            "NumericCell",
            0,
            "NumericCell",
            vec![V::Fixed(F::U8, 0), V::Bool(false)],
        );
        assert_eq!(
            op_numeric_step(&[], &[numeric.clone()], Fault::None),
            numeric
        );
        assert_eq!(
            op_numeric_step(&[], &[numeric], Fault::RecordChange),
            V::Con(
                "NumericCell",
                0,
                "NumericCell",
                vec![V::Fixed(F::U8, 1), V::Bool(false)]
            )
        );
        let enum_cell = V::Con(
            "EnumCell",
            0,
            "EnumCell",
            vec![
                V::Con(
                    "State",
                    1,
                    "Ready",
                    vec![V::Fixed(F::I16, 0), V::Fixed(F::U16, 1)],
                ),
                V::Bool(true),
            ],
        );
        let enum_honest = op_enum_step(&[], &[enum_cell.clone()], Fault::None);
        assert_eq!(
            enum_honest,
            V::Con(
                "EnumCell",
                0,
                "EnumCell",
                vec![V::Con("State", 0, "Idle", vec![]), V::Bool(false)]
            )
        );
        assert_eq!(
            op_enum_step(&[], &[enum_cell], Fault::RecordChange),
            V::Con(
                "EnumCell",
                0,
                "EnumCell",
                vec![
                    V::Con(
                        "State",
                        1,
                        "Ready",
                        vec![V::Fixed(F::I16, i16::MIN as i128), V::Fixed(F::U16, 0)]
                    ),
                    V::Bool(false)
                ]
            )
        );
        let two_args = [
            V::Con("State", 0, "Idle", vec![]),
            V::Con(
                "State",
                1,
                "Ready",
                vec![V::Fixed(F::I16, 1), V::Fixed(F::U16, 2)],
            ),
        ];
        assert_eq!(
            op_binary_step(&[], &two_args, Fault::None),
            V::Tup(vec![V::Bool(true), two_args[1].clone()])
        );
        assert_eq!(
            op_binary_step(&[], &two_args, Fault::DropStateUpdate),
            V::Tup(vec![V::Bool(true), two_args[0].clone()])
        );
        assert_eq!(
            op_init(&[], &[], Fault::None),
            V::Tup(vec![V::Bool(true), V::Int(0)])
        );
    }

    fn cell_result(flag: bool) -> V {
        V::Con(
            "Cell",
            0,
            "Cell",
            vec![
                V::Bool(flag),
                V::Fixed(F::I16, i16::MIN as i128),
                V::Fixed(F::I16, 0),
            ],
        )
    }

    #[test]
    fn d021_attack_rejects_an_existing_operation_without_the_selected_fault() {
        if std::env::var_os("D021A_RUN_MAIN_CHILD").is_some() {
            let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
            std::process::exit(run_main(&src));
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "harness::d021_attack_rejects_an_existing_operation_without_the_selected_fault",
                "--nocapture",
            ])
            .env("D021A_RUN_MAIN_CHILD", "1")
            .env("WARRANT_EVIDENCE_FAULT", "drop-state-update")
            .env("WARRANT_EVIDENCE_ATTACK", "parse")
            .output()
            .expect("spawn isolated generated-harness check");
        assert_eq!(
            output.status.code(),
            Some(2),
            "stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("does not bind fault `drop-state-update`"),
            "stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(check_d021_attack(
            Some("variant_step"),
            Some("drop-state-update"),
            HARNESS_D021_ATTACKS
        )
        .is_ok());
        assert!(check_d021_attack(
            Some("parse"),
            Some("drop-state-update"),
            HARNESS_D021_ATTACKS
        )
        .is_err());
    }
}
