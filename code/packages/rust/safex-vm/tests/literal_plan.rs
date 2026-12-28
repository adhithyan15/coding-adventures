//! A planner proposes metadata, not execution authority. All fakes are owned.
use safex_vm::{
    CheckedPattern, DefaultPlanBuilder, Extent, Ir, Limits, PlanBuilder, PlanFacts, PlanLimits,
    PlanProposal, PlanRefusal, PlanStorage, PlanningFailure, VecPlanStorage,
};
use std::cell::Cell;

fn compile(text: &str, extent: Extent, captured: bool) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = if text.is_empty() {
        let child = ir.literal("a");
        ir.repeat(child, 0, Some(0))
    } else {
        ir.literal(text)
    };
    let root = if captured {
        ir.capture("value", root)
    } else {
        root
    };
    CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).unwrap()
}

struct Builder {
    calls: Cell<usize>,
    fault: u8,
}
impl PlanBuilder for Builder {
    fn propose(&self, facts: PlanFacts) -> Option<PlanProposal> {
        self.calls.set(self.calls.get() + 1);
        let mut proposal = PlanProposal::from(facts);
        match self.fault {
            1 => return None,
            2 => proposal.isa_version += 1,
            3 => proposal.instruction_count += 1,
            4 => proposal.literal_bytes += 1,
            _ => {}
        }
        Some(proposal)
    }
}

#[derive(Default)]
struct Storage {
    calls: usize,
    fault: u8,
}
impl PlanStorage for Storage {
    fn allocate(&mut self, bytes: usize) -> Result<Vec<u8>, PlanRefusal> {
        self.calls += 1;
        match self.fault {
            1 => Err(PlanRefusal),
            2 => Ok(vec![0]),
            3 => Ok(Vec::new()),
            4 => Ok(Vec::with_capacity(bytes + 1)),
            _ => VecPlanStorage.allocate(bytes),
        }
    }
}

#[test]
fn equivalent_lowered_forms_get_identical_target_independent_plans() {
    let mut pattern = compile("ab", Extent::WholeText, false);
    let expected = pattern.find_with_usage("ab");
    let selected = pattern.execution_info();
    assert!(pattern.bulk_plan_info().is_none());
    let info = pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
    assert_eq!(info.isa_version(), 1);
    assert_eq!(info.instruction_count(), 5);
    assert_eq!(info.literal_bytes(), 2);
    assert!(info.retained_literal_bytes() >= 2);
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let b = ir.literal("b");
    let root = ir.seq(&[a, b]);
    let mut other =
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
    assert_eq!(
        other.prepare_bulk_plan(PlanLimits::default()).unwrap(),
        info
    );
    assert_eq!(pattern.bulk_plan_info(), Some(info));
    assert_eq!(pattern.execution_info(), selected);
    assert_eq!(pattern.find_with_usage("ab"), expected);
    assert_eq!(
        pattern
            .set_execution_mode(safex_vm::ExecutionMode::BulkRequired)
            .unwrap_err()
            .code(),
        "SFX-EXEC-001"
    );
}

#[test]
fn unused_scan_header_state_is_not_an_effect_free_literal_plan() {
    use safex_vm::{InspectionLimits, InspectionRefusal, InstructionVisitor, VmInstruction};
    #[derive(Default)]
    struct Opcodes(Vec<&'static str>);
    impl InstructionVisitor for Opcodes {
        fn visit(&mut self, inst: VmInstruction) -> Result<(), InspectionRefusal> {
            self.0.push(inst.opcode());
            Ok(())
        }
    }
    let mut ir = Ir::new();
    let scan = ir.scan_up_to(&["!"], true);
    let unused = ir.repeat(scan, 0, Some(0));
    let literal = ir.literal("ab");
    let root = ir.seq(&[unused, literal]);
    let mut pattern =
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
    let simple = compile("ab", Extent::WholeText, false);
    let mut actual = Opcodes::default();
    let mut plain = Opcodes::default();
    pattern
        .inspect_instructions(InspectionLimits::default(), &mut actual)
        .unwrap();
    simple
        .inspect_instructions(InspectionLimits::default(), &mut plain)
        .unwrap();
    assert_eq!(actual.0, plain.0);
    let reference = pattern.find_with_usage("ab").unwrap();
    let ordinary = simple.find_with_usage("ab").unwrap();
    assert_eq!(reference.0, ordinary.0);
    assert!(reference.1.workspace_bytes > ordinary.1.workspace_bytes);
    let selected = pattern.execution_info();
    let builder = Builder {
        calls: Cell::new(0),
        fault: 0,
    };
    let mut storage = Storage::default();
    let error = pattern
        .prepare_bulk_plan_with(PlanLimits::default(), &builder, &mut storage)
        .unwrap_err();
    assert_eq!(error.failure(), PlanningFailure::Unsupported);
    assert_eq!((builder.calls.get(), storage.calls), (0, 0));
    assert!(pattern.bulk_plan_info().is_none());
    assert_eq!(pattern.execution_info(), selected);
    assert_eq!(pattern.find_with_usage("ab").unwrap(), reference);
}

#[test]
fn unsupported_and_over_limit_programs_never_call_providers() {
    for (text, extent, captured) in [
        ("", Extent::WholeText, false),
        ("é", Extent::WholeText, false),
        ("ab", Extent::AtStart, false),
        ("ab", Extent::WholeText, true),
    ] {
        let mut pattern = compile(text, extent, captured);
        let builder = Builder {
            calls: Cell::new(0),
            fault: 0,
        };
        let mut storage = Storage::default();
        assert_eq!(
            pattern
                .prepare_bulk_plan_with(PlanLimits::default(), &builder, &mut storage)
                .unwrap_err()
                .failure(),
            PlanningFailure::Unsupported
        );
        assert_eq!((builder.calls.get(), storage.calls), (0, 0));
    }
    let mut pattern = compile("ab", Extent::WholeText, false);
    let old = pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
    for cap in 0..=5 {
        let builder = Builder {
            calls: Cell::new(0),
            fault: 0,
        };
        let mut storage = Storage::default();
        let result = pattern.prepare_bulk_plan_with(
            PlanLimits {
                max_instructions: cap,
                ..PlanLimits::default()
            },
            &builder,
            &mut storage,
        );
        if cap < 5 {
            assert_eq!(
                result.unwrap_err().failure(),
                PlanningFailure::InstructionLimit
            );
            assert_eq!((builder.calls.get(), storage.calls), (0, 0));
        } else {
            assert_eq!(result.unwrap(), old);
        }
        assert_eq!(pattern.bulk_plan_info(), Some(old));
    }
    for cap in 0..=2 {
        let builder = Builder {
            calls: Cell::new(0),
            fault: 0,
        };
        let mut storage = Storage::default();
        let result = pattern.prepare_bulk_plan_with(
            PlanLimits {
                max_literal_bytes: cap,
                ..PlanLimits::default()
            },
            &builder,
            &mut storage,
        );
        if cap < 2 {
            assert_eq!(result.unwrap_err().failure(), PlanningFailure::LiteralLimit);
            assert_eq!((builder.calls.get(), storage.calls), (0, 0));
        } else {
            assert_eq!(result.unwrap(), old);
            assert_eq!((builder.calls.get(), storage.calls), (1, 1));
        }
        assert_eq!(pattern.bulk_plan_info(), Some(old));
    }
}

#[test]
fn malformed_proposals_and_storage_preserve_plan_selection_and_matching() {
    let mut pattern = compile("ab", Extent::WholeText, false);
    let old = pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
    let expected = pattern.find_with_usage("aé");
    let selected = pattern.execution_info();
    for fault in 1..=4 {
        let builder = Builder {
            calls: Cell::new(0),
            fault,
        };
        let mut storage = Storage::default();
        let error = pattern
            .prepare_bulk_plan_with(PlanLimits::default(), &builder, &mut storage)
            .unwrap_err();
        assert_eq!(
            error.failure(),
            if fault == 1 {
                PlanningFailure::PlannerDeclined
            } else {
                PlanningFailure::ProposalMismatch
            }
        );
        assert_eq!((builder.calls.get(), storage.calls), (1, 0));
        assert_eq!(pattern.bulk_plan_info(), Some(old));
        assert_eq!(pattern.execution_info(), selected);
        assert_eq!(pattern.find_with_usage("aé"), expected);
    }
    for fault in 1..=4 {
        let mut storage = Storage {
            fault,
            ..Storage::default()
        };
        let error = pattern
            .prepare_bulk_plan_with(
                PlanLimits {
                    max_literal_bytes: 2,
                    ..PlanLimits::default()
                },
                &DefaultPlanBuilder,
                &mut storage,
            )
            .unwrap_err();
        assert_eq!(
            error.failure(),
            if fault == 1 {
                PlanningFailure::StorageRefused
            } else {
                PlanningFailure::InvalidStorage
            }
        );
        assert_eq!(storage.calls, 1);
        assert!(error.to_string().starts_with(error.code()));
        assert_eq!(pattern.bulk_plan_info(), Some(old));
        assert_eq!(pattern.execution_info(), selected);
        assert_eq!(pattern.find_with_usage("aé"), expected);
    }
}
