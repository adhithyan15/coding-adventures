//! Inspect the real VM program through an owned visitor, including faults.
//!
//! This is VM metadata, not native disassembly or an execution trace. No test
//! replaces a global service or asks an observer to certify its own output.

use safex_vm::{
    CheckedPattern, ExecutionMode, Extent, InspectionFailure, InspectionLimits, InspectionRefusal,
    InstructionVisitor, Ir, Limits, VmInstruction,
};

#[derive(Default)]
struct Collector {
    records: Vec<VmInstruction>,
    refuse_at: Option<usize>,
}

impl InstructionVisitor for Collector {
    fn visit(&mut self, instruction: VmInstruction) -> Result<(), InspectionRefusal> {
        self.records.push(instruction);
        if self.refuse_at == Some(instruction.pc()) {
            Err(InspectionRefusal)
        } else {
            Ok(())
        }
    }
}

fn literal() -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal("hi");
    CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap()
}

#[test]
fn actual_vm_metadata_is_ordered_and_repeatable_across_modes() {
    let mut pattern = literal();
    let expected = pattern.find_with_usage("hi");
    let mut first = Collector::default();
    let summary = pattern
        .inspect_instructions(InspectionLimits::default(), &mut first)
        .unwrap();
    assert_eq!(summary.isa_version(), 1);
    assert_eq!(summary.instruction_count(), first.records.len());
    assert_eq!(summary.delivered(), first.records.len());
    assert_eq!(first.records.last().unwrap().opcode(), "Match");
    assert_eq!(
        first
            .records
            .iter()
            .filter(|r| r.opcode() == "Char")
            .count(),
        2
    );
    for (pc, record) in first.records.iter().enumerate() {
        assert_eq!(record.pc(), pc);
        assert_eq!(record.program_weight(), 1);
        assert_eq!(record.thread_charge(), 1);
        assert_ne!(
            record.opcode(),
            "hi",
            "records must not expose literal payloads"
        );
    }
    pattern
        .set_execution_mode(ExecutionMode::Reference)
        .unwrap();
    let mut second = Collector::default();
    assert_eq!(
        pattern
            .inspect_instructions(InspectionLimits::default(), &mut second)
            .unwrap(),
        summary
    );
    assert_eq!(first.records, second.records);
    assert_eq!(pattern.find_with_usage("hi"), expected);
}

#[test]
fn every_small_limit_is_checked_before_delivering_the_next_record() {
    let pattern = literal();
    let selected = pattern.execution_info();
    let expected = pattern.find_with_usage("hi");
    let mut full = Collector::default();
    let count = pattern
        .inspect_instructions(InspectionLimits::default(), &mut full)
        .unwrap()
        .instruction_count();
    for cap in 0..=count {
        let mut visitor = Collector::default();
        let result = pattern.inspect_instructions(
            InspectionLimits {
                max_instructions: cap,
            },
            &mut visitor,
        );
        if cap == count {
            assert_eq!(result.unwrap().delivered(), count);
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.failure(), InspectionFailure::InstructionLimit);
            assert_eq!(error.code(), "SFX-INSPECT-001");
            assert_eq!(error.at(), cap);
            assert_eq!(error.delivered(), cap);
            assert_eq!(error.instruction_count(), count);
            assert_eq!(error.limit(), cap);
            assert_eq!(visitor.records.len(), cap);
            assert!(error.to_string().starts_with("SFX-INSPECT-001:"));
        }
        assert_eq!(visitor.records, full.records[..cap]);
        assert_eq!(pattern.execution_info(), selected);
        assert_eq!(pattern.find_with_usage("hi"), expected);
    }
}

#[test]
fn visitor_faults_stop_delivery_at_each_exact_position() {
    let pattern = literal();
    let expected = pattern.find_with_usage("ho");
    let mut full = Collector::default();
    let count = pattern
        .inspect_instructions(InspectionLimits::default(), &mut full)
        .unwrap()
        .instruction_count();
    for at in 0..count {
        let mut visitor = Collector {
            refuse_at: Some(at),
            ..Collector::default()
        };
        let error = pattern
            .inspect_instructions(InspectionLimits::default(), &mut visitor)
            .unwrap_err();
        assert_eq!(error.failure(), InspectionFailure::VisitorRefused);
        assert_eq!(error.code(), "SFX-INSPECT-002");
        assert_eq!(error.at(), at);
        assert_eq!(error.delivered(), at + 1);
        assert_eq!(error.instruction_count(), count);
        assert_eq!(visitor.records, full.records[..=at]);
        assert!(error.to_string().starts_with("SFX-INSPECT-002:"));
        assert_eq!(pattern.find_with_usage("ho"), expected);
    }
}

#[test]
fn exhausted_limit_precedes_a_fault_on_the_undelivered_record() {
    let pattern = literal();
    for at in 0..2 {
        let mut visitor = Collector {
            refuse_at: Some(at),
            ..Collector::default()
        };
        let error = pattern
            .inspect_instructions(
                InspectionLimits {
                    max_instructions: at,
                },
                &mut visitor,
            )
            .unwrap_err();
        assert_eq!(error.failure(), InspectionFailure::InstructionLimit);
        assert_eq!(error.at(), at);
        assert_eq!(visitor.records.len(), at);
    }
}

#[test]
fn weights_describe_the_vm_model_instead_of_machine_instruction_counts() {
    let mut ir = Ir::new();
    let class = ir.set(&[('a', 'b'), ('é', 'é')]);
    let captured = ir.capture("letter", class);
    let pattern =
        CheckedPattern::compile(&ir.finish(captured, Extent::WholeText), Limits::default())
            .unwrap();
    let mut visitor = Collector::default();
    pattern
        .inspect_instructions(InspectionLimits::default(), &mut visitor)
        .unwrap();
    let class = visitor
        .records
        .iter()
        .find(|r| r.opcode() == "Class")
        .unwrap();
    assert_eq!(class.program_weight(), 3);
    assert_eq!(class.thread_charge(), 3);
    let saves: Vec<_> = visitor
        .records
        .iter()
        .filter(|r| r.opcode() == "Save")
        .collect();
    assert_eq!(saves.len(), 2);
    assert!(saves
        .iter()
        .all(|r| r.program_weight() == 3 && r.thread_charge() == 3));
}
