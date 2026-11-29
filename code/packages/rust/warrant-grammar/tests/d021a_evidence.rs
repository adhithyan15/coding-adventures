//! The D021a template is compiled and exercised through natural operation
//! adapters so each fault is shown to change the exported successor.

#[allow(dead_code, unused_variables, unused_parens, unused_mut, clippy::all)]
mod harness {
    pub mod d021a_subject {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum State {
            Idle,
            Ready { value: i16, count: u16 },
        }
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct Cell {
            pub flag: bool,
            pub first: i16,
            pub last: i16,
        }

        pub fn init() -> (bool, usize) {
            (true, 0)
        }
        pub fn variant_step(s: State) -> (bool, State) {
            (
                true,
                match s {
                    State::Idle => State::Ready {
                        value: i16::MIN,
                        count: 0,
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
                        count: 0,
                    }
                },
                v,
            )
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
            Cell { flag: !c.flag, ..c }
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

        let first = op_parse(&[], &[V::Bool(false)], Fault::None);
        let changed = op_parse(&[], &[V::Bool(false)], Fault::Tuple0WrongCtor);
        assert_ne!(first, changed);
        assert_eq!(
            changed,
            V::Tup(vec![V::Con("State", 0, "Idle", vec![]), V::Bool(false)])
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
        assert_ne!(
            op_record_step(&[], &args, Fault::None),
            op_record_step(&[], &args, Fault::RecordChange)
        );
        assert_eq!(
            op_init(&[], &[], Fault::None),
            V::Tup(vec![V::Bool(true), V::Int(0)])
        );
    }
}
