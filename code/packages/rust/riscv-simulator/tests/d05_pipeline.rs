#[path = "support/d05_pipeline_adapter.rs"]
mod adapter;

use adapter::{run_d05_pipeline, run_d05_precise, D05InitialWord, D05PipelineError};
use riscv_simulator::Rv32ISimulator;

const INPUT_JSON: &str = include_str!("../../../../specs/fixtures/go-riscv-d05-v1/input.json");

fn fixture() -> (Vec<u8>, usize, usize, Vec<D05InitialWord>) {
    let value: serde_json::Value = serde_json::from_str(INPUT_JSON).expect("valid fixture JSON");
    assert_eq!(value["schema"], "go-riscv-d05-pipeline-input-v1");
    assert_eq!(value["id"], "dependent-store-load-branch");

    let hex = value["program_bytes_hex"]
        .as_str()
        .expect("program hex string");
    assert_eq!(hex.len() % 2, 0);
    let program = hex
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let byte = std::str::from_utf8(pair).expect("ASCII hex");
            u8::from_str_radix(byte, 16).expect("valid hex byte")
        })
        .collect();
    let ram_bytes = value["ram_bytes"].as_u64().expect("RAM byte count") as usize;
    let max_cycles = value["max_cycles"].as_u64().expect("cycle limit") as usize;
    let words = value["initial_memory_words"]
        .as_array()
        .expect("initial word array")
        .iter()
        .map(|word| D05InitialWord {
            address: word["address"].as_u64().expect("word address") as usize,
            value: word["value"].as_u64().expect("word value") as u32,
        })
        .collect();
    (program, ram_bytes, max_cycles, words)
}

#[test]
fn canonical_program_runs_through_core_and_matches_sequential_rv32i_state() {
    let (program, ram_bytes, max_cycles, initial_words) = fixture();
    let result = run_d05_pipeline(&program, ram_bytes, &initial_words, max_cycles)
        .expect("bounded D05 fixture completes");

    assert_eq!(
        result.retired_pcs,
        [0, 4, 8, 12, 16, 20, 24, 32, 36],
        "WB must retire the target instruction and suppress wrong-path PC 28"
    );
    assert!(!result.retired_pcs.contains(&28));
    assert_eq!(result.total_cycles, result.cycles.len());
    assert!(result.total_cycles <= max_cycles);
    assert_eq!(result.stall_count, 1, "load-use creates one hold");
    assert_eq!(result.flush_count, 1, "taken branch redirects once");
    assert_eq!(
        result
            .cycles
            .iter()
            .filter(|cycle| cycle.snapshot.stalled)
            .count(),
        1
    );
    assert_eq!(
        result
            .cycles
            .iter()
            .filter(|cycle| cycle.snapshot.flushing)
            .count(),
        1
    );

    let store_has_two_distinct_sources = result.cycles.iter().any(|cycle| {
        let store_in_execute = cycle
            .snapshot
            .stages
            .get("EX")
            .is_some_and(|token| token.pc == 12 && token.opcode == "sw");
        store_in_execute
            && cycle.forwarded_operands.iter().any(|forward| {
                forward.operand == cpu_pipeline::OperandSlot::Rs1
                    && forward.source_stage == cpu_pipeline::OperandForwardingStage::Execute
            })
            && cycle.forwarded_operands.iter().any(|forward| {
                forward.operand == cpu_pipeline::OperandSlot::Rs2
                    && forward.source_stage == cpu_pipeline::OperandForwardingStage::Memory
            })
    });
    assert!(
        store_has_two_distinct_sources,
        "SW receives independent EX and MEM values"
    );

    let load_result_reaches_branch = result.cycles.iter().any(|cycle| {
        cycle
            .snapshot
            .stages
            .get("EX")
            .is_some_and(|token| token.pc == 24 && token.opcode == "beq")
            && cycle.forwarded_operands.iter().any(|forward| {
                forward.operand == cpu_pipeline::OperandSlot::Rs1
                    && forward.register == 3
                    && forward.source_stage == cpu_pipeline::OperandForwardingStage::Memory
            })
    });
    assert!(
        load_result_reaches_branch,
        "taken branch consumes the loaded value"
    );
    assert!(result
        .cycles
        .last()
        .and_then(|cycle| cycle.snapshot.stages.get("WB"))
        .is_some_and(|token| token.pc == 36 && token.is_halt));

    let mut reference = Rv32ISimulator::new();
    reference
        .load_checked(&program)
        .expect("valid oracle program");
    for word in &initial_words {
        for (offset, byte) in word.value.to_le_bytes().into_iter().enumerate() {
            reference
                .write_byte((word.address + offset) as u32, byte)
                .expect("initial word fits oracle RAM");
        }
    }
    let expected = reference
        .run_checked(max_cycles)
        .expect("sequential oracle halts within fixture limit");
    assert!(expected.halted);
    assert_eq!(result.registers, expected.final_state.registers);
    assert_eq!(result.memory, expected.final_state.memory[..ram_bytes]);
    assert_eq!(&result.memory[128..132], &[0, 0, 0, 0]);
}

#[test]
fn adapter_rejects_non_ecall_system_encoding_before_running() {
    for raw in [0x0010_0073u32, 0x3000_1073u32] {
        let err = run_d05_pipeline(&raw.to_le_bytes(), 256, &[], 100)
            .expect_err("unsupported system instruction");
        assert!(matches!(
            err,
            D05PipelineError::UnsupportedInstruction { .. }
        ));
    }
}

#[test]
fn forwarded_and_committed_registers_compare_as_rv32_bit_patterns() {
    use riscv_simulator::encoding::{assemble, encode_addi, encode_beq, encode_ecall};

    let program = assemble(&[
        encode_addi(2, 0, -1),
        encode_addi(1, 0, -1),
        encode_beq(1, 2, 8),
        encode_addi(3, 0, 99),
        encode_addi(4, 1, 1),
        encode_ecall(),
    ]);
    let result = run_d05_pipeline(&program, 256, &[], 100).unwrap();
    assert_eq!(result.retired_pcs, [0, 4, 8, 16, 20]);
    assert_eq!(result.registers[1], u32::MAX);
    assert_eq!(result.registers[2], u32::MAX);
    assert_eq!(result.registers[3], 0, "wrong path did not execute");
    assert_eq!(result.registers[4], 0, "RV32 addition wraps at 32 bits");

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&program).unwrap();
    let expected = oracle.run_checked(100).unwrap();
    assert_eq!(result.registers, expected.final_state.registers);
    assert_eq!(result.memory, expected.final_state.memory[..256]);
}

#[test]
fn invalid_lw_faults_after_valid_sequential_prefix_and_squashes_younger_work() {
    use riscv_simulator::encoding::{assemble, encode_addi, encode_ecall, encode_lw};
    use sim_core::{LoadFaultAccess, LoadFaultCause, LoadFaultOutcome};

    let program = assemble(&[
        encode_addi(1, 0, 42),
        encode_addi(5, 0, 99),
        riscv_simulator::encoding::encode_sw(1, 6, 0),
        encode_lw(3, 2, 0),
        encode_addi(4, 3, 1),
        riscv_simulator::encoding::encode_sw(5, 6, 0),
        encode_ecall(),
    ]);
    let sentinel = 0xdead_beef;
    let result = run_d05_precise(
        &program,
        256,
        &[D05InitialWord {
            address: 128,
            value: sentinel,
        }],
        &[(2, 256), (3, 7), (6, 128)],
        100,
    )
    .expect("invalid load should produce a bounded terminal fault");

    assert_eq!(result.retired_pcs, [0, 4, 8]);
    assert_eq!(result.registers[1], 42);
    assert_eq!(result.registers[3], 7, "faulting destination is unchanged");
    assert_eq!(result.registers[4], 0, "younger consumer was squashed");
    assert_eq!(
        u32::from_le_bytes(result.memory[128..132].try_into().unwrap()),
        42,
        "older store committed and younger store was squashed"
    );
    assert_eq!(
        result.fault,
        Some(LoadFaultOutcome {
            pc: 12,
            raw_instruction: encode_lw(3, 2, 0),
            access: LoadFaultAccess::Load,
            address: 256,
            width: 4,
            cause: LoadFaultCause::OutOfBounds { memory_size: 256 },
        })
    );
    assert_eq!(
        result
            .cycles
            .iter()
            .filter(|cycle| cycle.snapshot.stalled)
            .count(),
        0,
        "fault selection takes priority over dependent-use stall"
    );
    assert!(result.total_cycles <= 100);

    // The invalid load is deliberately omitted from the oracle execution.
    // Compare the complete successful prefix (both ADDIs and the older SW)
    // independently through the sequential simulator. Leave the invalid LW
    // installed in memory but stop before its sequential transition.
    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&program).unwrap();
    oracle.write_register(2, 256).unwrap();
    oracle.write_register(3, 7).unwrap();
    oracle.write_register(6, 128).unwrap();
    oracle.write_byte(128, sentinel as u8).unwrap();
    oracle.write_byte(129, (sentinel >> 8) as u8).unwrap();
    oracle.write_byte(130, (sentinel >> 16) as u8).unwrap();
    oracle.write_byte(131, (sentinel >> 24) as u8).unwrap();
    for _ in 0..3 {
        oracle.step_checked().unwrap();
    }
    let expected = oracle.get_state();
    assert_eq!(expected.pc, 12, "oracle stopped before the faulting LW");
    assert_eq!(result.registers, expected.registers);
    assert_eq!(result.memory, expected.memory[..256]);
}

#[test]
fn precise_lw_accepts_final_word_and_rv32_wrapped_address_zero() {
    use adapter::run_d05_precise;
    use riscv_simulator::encoding::{assemble, encode_addi, encode_ecall, encode_lw};

    let final_word_program =
        assemble(&[encode_addi(2, 0, 252), encode_lw(3, 2, 0), encode_ecall()]);
    let final_word = 0x7654_3210;
    let final_word_result = run_d05_precise(
        &final_word_program,
        256,
        &[D05InitialWord {
            address: 252,
            value: final_word,
        }],
        &[],
        100,
    )
    .unwrap();
    assert_eq!(final_word_result.fault, None);
    assert_eq!(final_word_result.registers[3], final_word);

    let wrapped_program = assemble(&[
        encode_addi(2, 0, -1),
        encode_lw(3, 2, 1), // 0xffff_ffff + 1 wraps to byte address 0.
        encode_ecall(),
    ]);
    let wrapped_result = run_d05_precise(&wrapped_program, 256, &[], &[], 100).unwrap();
    assert_eq!(wrapped_result.fault, None);
    assert_eq!(
        wrapped_result.registers[3],
        u32::from_le_bytes(wrapped_program[0..4].try_into().unwrap())
    );
}

#[test]
fn precise_lw_reports_unaligned_and_taken_branch_discards_wrong_path_fault() {
    use riscv_simulator::encoding::{assemble, encode_addi, encode_beq, encode_ecall, encode_lw};
    use sim_core::LoadFaultCause;

    let unaligned = assemble(&[encode_lw(3, 2, 0), encode_ecall()]);
    let unaligned_result = run_d05_precise(&unaligned, 256, &[], &[(2, 254)], 100).unwrap();
    assert_eq!(
        unaligned_result.fault.unwrap().cause,
        LoadFaultCause::Misaligned
    );

    let branch_program = assemble(&[
        encode_beq(0, 0, 12),
        encode_lw(3, 2, 0),
        encode_addi(4, 0, 99),
        encode_addi(5, 0, 7),
        encode_ecall(),
    ]);
    let branch_result = run_d05_precise(&branch_program, 256, &[], &[(2, 256)], 100).unwrap();
    assert_eq!(branch_result.fault, None);
    assert_eq!(branch_result.retired_pcs, [0, 12, 16]);
    assert_eq!(branch_result.registers[3], 0);
    assert_eq!(branch_result.registers[4], 0);
    assert_eq!(branch_result.registers[5], 7);

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&branch_program).unwrap();
    oracle.write_register(2, 256).unwrap();
    let expected = oracle.run_checked(10).unwrap();
    assert!(expected.halted);
    assert_eq!(expected.final_state.registers, branch_result.registers);
    assert_eq!(expected.final_state.memory[..256], branch_result.memory);
}

#[test]
fn precise_older_ecall_wins_over_younger_pending_lw_fault() {
    use riscv_simulator::encoding::{assemble, encode_ecall, encode_lw};

    let program = assemble(&[encode_ecall(), encode_lw(3, 2, 0), encode_ecall()]);
    let result = run_d05_precise(&program, 256, &[], &[(2, 256)], 100).unwrap();
    assert_eq!(result.fault, None);
    assert_eq!(result.retired_pcs, [0]);
    assert_eq!(result.registers[3], 0);
}
