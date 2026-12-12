#[path = "support/d05_pipeline_adapter.rs"]
mod adapter;

use adapter::{
    run_d05_pipeline, run_d05_precise, run_d05_precise_memory_with_latency, D05InitialWord,
    D05PipelineError,
};
use riscv_simulator::Rv32ISimulator;
use sim_core::{PreciseMemoryAccess, PreciseMemoryFaultCause};

const INPUT_JSON: &str = include_str!("../../../../specs/fixtures/go-riscv-d05-v1/input.json");
const DMEM_INPUT_JSON: &str =
    include_str!("../../../../specs/fixtures/go-riscv-dmem-ready-v1/input.json");
const DMEM_ORACLE_JSON: &str =
    include_str!("../../../../specs/fixtures/go-riscv-dmem-ready-v1/expected_oracle.json");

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
fn canonical_dmem_fixture_matches_independent_architecture_and_request_oracle() {
    let input: serde_json::Value = serde_json::from_str(DMEM_INPUT_JSON).unwrap();
    let oracle: serde_json::Value = serde_json::from_str(DMEM_ORACLE_JSON).unwrap();
    assert_eq!(input["schema"], "go-riscv-dmem-ready-input-v1");
    assert_eq!(oracle["schema"], "go-riscv-dmem-ready-oracle-v1");
    assert_eq!(input["cases"].as_array().unwrap().len(), 3);

    for (case, expected) in input["cases"]
        .as_array()
        .unwrap()
        .iter()
        .zip(oracle["cases"].as_array().expect("canonical oracle cases"))
    {
        let hex = case["program_bytes_hex"].as_str().unwrap();
        let (byte_pairs, hex_remainder) = hex.as_bytes().as_chunks::<2>();
        assert!(
            hex_remainder.is_empty(),
            "{}: odd-length program hex",
            case["id"]
        );
        let program: Vec<u8> = byte_pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let words: Vec<_> = case["initial_memory_words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| D05InitialWord {
                address: word["address"].as_u64().unwrap() as usize,
                value: word["value"].as_u64().unwrap() as u32,
            })
            .collect();
        let latency = case["latency_cycles"].as_u64().unwrap();
        let ram_bytes = case["ram_bytes"].as_u64().unwrap() as usize;
        let max_cycles = case["max_cycles"].as_u64().unwrap() as usize;
        let result = run_d05_precise_memory_with_latency(
            &program,
            ram_bytes,
            &words,
            &[],
            max_cycles,
            latency,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", case["id"]));

        let expected_pcs: Vec<u32> = expected["retired_pcs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pc| pc.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(result.retired_pcs, expected_pcs, "{}", case["id"]);
        let expected_registers: Vec<u32> = expected["registers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(
            result.registers.as_slice(),
            expected_registers,
            "{}",
            case["id"]
        );
        let expected_ram: Vec<u32> = expected["ram_words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_u64().unwrap() as u32)
            .collect();
        let (actual_ram_words, ram_remainder) = result.memory.as_chunks::<4>();
        assert!(
            ram_remainder.is_empty(),
            "{}: RAM size is not word-aligned",
            case["id"]
        );
        let actual_ram: Vec<u32> = actual_ram_words
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        assert_eq!(actual_ram, expected_ram, "{}", case["id"]);
        let mut sequential = Rv32ISimulator::new();
        sequential.load_checked(&program).expect("valid D05 bytes");
        for word in &words {
            for (offset, byte) in word.value.to_le_bytes().into_iter().enumerate() {
                sequential
                    .write_byte((word.address + offset) as u32, byte)
                    .expect("fixture RAM seed is in range");
            }
        }
        if expected["selected_fault"].is_null() {
            assert!(sequential.run_checked(max_cycles).unwrap().halted);
        } else {
            let fault_pc = expected["selected_fault"]["pc"].as_u64().unwrap() as u32;
            let mut reached_fault = false;
            for _ in 0..max_cycles {
                if sequential.get_state().pc == fault_pc {
                    reached_fault = true;
                    break;
                }
                sequential.step_checked().unwrap();
            }
            assert!(reached_fault, "sequential oracle reaches the invalid LW");
        }
        let sequential_state = sequential.get_state();
        assert_eq!(
            result.registers, sequential_state.registers,
            "{}",
            case["id"]
        );
        assert_eq!(
            result.memory,
            sequential_state.memory[..ram_bytes],
            "{}",
            case["id"]
        );
        assert_eq!(
            result.dmem_wait_cycles,
            expected["stats"]["dmem_wait_cycles"]
        );
        assert_eq!(
            result.total_cycles,
            expected["stats"]["cycles"].as_u64().unwrap() as usize
        );

        let expected_requests = expected["request_events"].as_array().unwrap();
        assert_eq!(result.dmem_request_events.len(), expected_requests.len());
        for (event, expected_event) in result.dmem_request_events.iter().zip(expected_requests) {
            assert_eq!(event.pc, expected_event["pc"].as_u64().unwrap() as u32);
            assert_eq!(
                event.access,
                match expected_event["access"].as_str().unwrap() {
                    "load" => PreciseMemoryAccess::Load,
                    "store" => PreciseMemoryAccess::Store,
                    other => panic!("unknown fixture access {other}"),
                }
            );
            assert_eq!(
                event.address,
                expected_event["address"].as_u64().unwrap() as u32
            );
            assert_eq!(
                event.issue_cycle,
                expected_event["issue_cycle"].as_i64().unwrap()
            );
            let waits: Vec<i64> = expected_event["wait_cycles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|cycle| cycle.as_i64().unwrap())
                .collect();
            assert_eq!(event.wait_cycles, waits, "{}", case["id"]);
            assert_eq!(
                event.ready_cycle,
                expected_event["ready_cycle"].as_i64().unwrap()
            );
            assert_eq!(
                event.completed,
                expected_event["completed"].as_bool().unwrap()
            );
            assert_eq!(event.latency, latency);
            assert_ne!(event.identity.fetch_cycle, 0);
            for wait_cycle in &event.wait_cycles {
                let wait = result
                    .cycles
                    .iter()
                    .find(|cycle| cycle.snapshot.cycle == *wait_cycle)
                    .expect("each recorded wait has one Core snapshot");
                assert!(wait.snapshot.stalled, "wait cycle holds the pipeline");
                assert!(
                    wait.snapshot.stages["WB"].is_bubble,
                    "wait cycles do not retire a younger or repeated token"
                );
            }
        }

        for pair in result
            .dmem_request_events
            .iter()
            .filter(|event| !event.wait_cycles.is_empty())
        {
            for window in pair.wait_cycles.windows(2) {
                let previous = result
                    .cycles
                    .iter()
                    .find(|cycle| cycle.snapshot.cycle == window[0])
                    .unwrap();
                let current = result
                    .cycles
                    .iter()
                    .find(|cycle| cycle.snapshot.cycle == window[1])
                    .unwrap();
                for stage in ["IF", "ID", "EX", "MEM"] {
                    assert_eq!(
                        previous.snapshot.stages[stage].pc, current.snapshot.stages[stage].pc,
                        "{stage} remains held through consecutive D-MEM waits"
                    );
                    assert_eq!(
                        previous.snapshot.stages[stage].raw_instruction,
                        current.snapshot.stages[stage].raw_instruction,
                        "{stage} token is not reissued during a wait"
                    );
                }
            }
        }

        let expected_receipts = expected["store_receipts"].as_array().unwrap();
        assert_eq!(result.store_receipts.len(), expected_receipts.len());
        for (receipt, expected_receipt) in result.store_receipts.iter().zip(expected_receipts) {
            assert_eq!(receipt.pc, expected_receipt["pc"].as_u64().unwrap() as u32);
            assert_eq!(
                receipt.address,
                expected_receipt["address"].as_u64().unwrap() as u32
            );
            assert_eq!(
                receipt.value,
                expected_receipt["value"].as_u64().unwrap() as u32
            );
            assert_eq!(
                receipt.commit_cycle,
                expected_receipt["commit_cycle"].as_i64().unwrap()
            );
        }

        if expected["selected_fault"].is_null() {
            assert_eq!(result.fault, None, "{}", case["id"]);
        } else {
            let selected = &expected["selected_fault"];
            assert_eq!(
                result.fault.as_ref().unwrap().pc,
                selected["pc"].as_u64().unwrap() as u32
            );
            assert_eq!(
                result.fault.as_ref().unwrap().address,
                selected["address"].as_u64().unwrap() as u32
            );
            assert_eq!(
                result.fault.as_ref().unwrap().cause,
                PreciseMemoryFaultCause::OutOfBounds { memory_size: 256 }
            );
            assert_eq!(
                result.total_cycles,
                expected["terminal_cycle"].as_u64().unwrap() as usize,
                "fault selection must wait for the older D-MEM request"
            );
        }
    }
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

#[test]
fn precise_store_forwards_to_adjacent_load_then_commits_once_at_wb() {
    use adapter::run_d05_precise_memory;
    use riscv_simulator::encoding::{assemble, encode_ecall, encode_lw, encode_sw};

    let program = assemble(&[encode_sw(1, 10, 0), encode_lw(2, 10, 0), encode_ecall()]);
    let result = run_d05_precise_memory(
        &program,
        256,
        &[D05InitialWord {
            address: 128,
            value: 7,
        }],
        &[(1, 55), (10, 128)],
        100,
    )
    .unwrap();

    assert_eq!(result.fault, None);
    assert_eq!(result.retired_pcs, [0, 4, 8]);
    assert_eq!(result.registers[2], 55);
    assert_eq!(
        u32::from_le_bytes(result.memory[128..132].try_into().unwrap()),
        55
    );
    assert_eq!(result.store_receipts.len(), 1);
    assert_eq!(result.l1d_write_observations, 1);
    let receipt = &result.store_receipts[0];
    assert_eq!(receipt.pc, 0);
    assert_eq!(receipt.raw_instruction, encode_sw(1, 10, 0));
    assert_eq!(receipt.address, 128);
    assert_eq!(receipt.value, 55);
    assert_eq!(receipt.fetch_cycle, 1);
    assert_eq!(result.total_cycles, result.cycles.len());
    let commit_cycle = result
        .cycles
        .iter()
        .find(|cycle| cycle.snapshot.cycle == receipt.commit_cycle)
        .unwrap();
    assert_eq!(commit_cycle.snapshot.stages["WB"].pc, 0);
    assert_eq!(commit_cycle.snapshot.stages["MEM"].pc, 4);
    assert_eq!(commit_cycle.snapshot.stages["MEM"].mem_data as u32, 55);

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&program).unwrap();
    oracle.write_register(1, 55).unwrap();
    oracle.write_register(10, 128).unwrap();
    oracle.write_byte(128, 7).unwrap();
    oracle.run_checked(10).unwrap();
    let expected = oracle.get_state();
    assert_eq!(result.registers, expected.registers);
    assert_eq!(result.memory, expected.memory[..256]);
}

#[test]
fn precise_store_faults_are_atomic_and_wrong_path_stores_are_discarded() {
    use adapter::run_d05_precise_memory;
    use riscv_simulator::encoding::{assemble, encode_addi, encode_beq, encode_ecall, encode_sw};
    use sim_core::{PreciseMemoryAccess, PreciseMemoryFaultCause};

    let store = encode_sw(1, 10, 0);
    let program = assemble(&[store, encode_ecall()]);
    for (address, cause) in [
        (254, PreciseMemoryFaultCause::Misaligned),
        (
            256,
            PreciseMemoryFaultCause::OutOfBounds { memory_size: 256 },
        ),
    ] {
        let result = run_d05_precise_memory(
            &program,
            256,
            &[D05InitialWord {
                address: 128,
                value: 0xdead_beef,
            }],
            &[(1, 55), (10, address)],
            100,
        )
        .unwrap();
        assert!(result.retired_pcs.is_empty());
        assert!(result.store_receipts.is_empty());
        assert_eq!(result.l1d_write_observations, 0);
        assert_eq!(
            u32::from_le_bytes(result.memory[128..132].try_into().unwrap()),
            0xdead_beef
        );
        assert_eq!(
            result.fault,
            Some(sim_core::PreciseMemoryFaultOutcome {
                pc: 0,
                raw_instruction: store,
                access: PreciseMemoryAccess::Store,
                address,
                width: 4,
                cause,
            })
        );
    }

    let wrong_path = assemble(&[
        encode_beq(0, 0, 12),
        store,
        encode_addi(4, 0, 99),
        encode_addi(5, 0, 7),
        encode_ecall(),
    ]);
    let result = run_d05_precise_memory(&wrong_path, 256, &[], &[(1, 55), (10, 256)], 100).unwrap();
    assert_eq!(result.fault, None);
    assert!(result.store_receipts.is_empty());
    assert_eq!(result.l1d_write_observations, 0);
    assert_eq!(result.retired_pcs, [0, 12, 16]);
    assert_eq!(result.registers[4], 0);
    assert_eq!(result.registers[5], 7);

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&wrong_path).unwrap();
    oracle.write_register(1, 55).unwrap();
    oracle.write_register(10, 256).unwrap();
    let expected = oracle.run_checked(10).unwrap().final_state;
    assert_eq!(result.registers, expected.registers);
    assert_eq!(result.memory, expected.memory[..256]);

    let valid_wrong_path = run_d05_precise_memory(
        &wrong_path,
        256,
        &[D05InitialWord {
            address: 128,
            value: 0xdead_beef,
        }],
        &[(1, 55), (10, 128)],
        100,
    )
    .unwrap();
    assert!(valid_wrong_path.fault.is_none());
    assert!(valid_wrong_path.store_receipts.is_empty());
    assert_eq!(valid_wrong_path.l1d_write_observations, 0);
    assert_eq!(
        u32::from_le_bytes(valid_wrong_path.memory[128..132].try_into().unwrap()),
        0xdead_beef
    );
    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&wrong_path).unwrap();
    oracle.write_register(1, 55).unwrap();
    oracle.write_register(10, 128).unwrap();
    oracle.write_byte(128, 0xef).unwrap();
    oracle.write_byte(129, 0xbe).unwrap();
    oracle.write_byte(130, 0xad).unwrap();
    oracle.write_byte(131, 0xde).unwrap();
    let expected = oracle.run_checked(10).unwrap().final_state;
    assert_eq!(valid_wrong_path.registers, expected.registers);
    assert_eq!(valid_wrong_path.memory, expected.memory[..256]);

    let halt_before_invalid_store = assemble(&[encode_ecall(), store, encode_ecall()]);
    let halted = run_d05_precise_memory(
        &halt_before_invalid_store,
        256,
        &[D05InitialWord {
            address: 128,
            value: 0xdead_beef,
        }],
        &[(1, 55), (10, 256)],
        100,
    )
    .unwrap();
    assert!(
        halted.fault.is_none(),
        "older ECALL wins over younger store fault"
    );
    assert_eq!(halted.retired_pcs, [0]);
    assert!(halted.store_receipts.is_empty());
    assert_eq!(
        u32::from_le_bytes(halted.memory[128..132].try_into().unwrap()),
        0xdead_beef
    );
}

#[test]
fn precise_store_receipts_preserve_older_commit_before_load_fault() {
    use adapter::run_d05_precise_memory;
    use riscv_simulator::encoding::{assemble, encode_addi, encode_ecall, encode_lw, encode_sw};
    use sim_core::{PreciseMemoryAccess, PreciseMemoryFaultCause};

    let store = encode_sw(1, 6, 0);
    let load = encode_lw(3, 2, 0);
    let younger_store = encode_sw(1, 6, 4);
    let program = assemble(&[
        encode_addi(1, 0, 42),
        store,
        load,
        younger_store,
        encode_ecall(),
    ]);
    let result = run_d05_precise_memory(
        &program,
        256,
        &[D05InitialWord {
            address: 132,
            value: 0xdead_beef,
        }],
        &[(2, 256), (3, 7), (6, 128)],
        100,
    )
    .unwrap();

    assert_eq!(result.retired_pcs, [0, 4]);
    assert_eq!(
        result.fault.as_ref().unwrap().access,
        PreciseMemoryAccess::Load
    );
    assert_eq!(
        result.fault.as_ref().unwrap().cause,
        PreciseMemoryFaultCause::OutOfBounds { memory_size: 256 }
    );
    assert_eq!(result.store_receipts.len(), 1);
    assert_eq!(result.l1d_write_observations, 1);
    assert_eq!(result.store_receipts[0].pc, 4);
    assert_eq!(result.store_receipts[0].address, 128);
    assert_eq!(result.store_receipts[0].value, 42);
    assert_eq!(
        u32::from_le_bytes(result.memory[128..132].try_into().unwrap()),
        42
    );
    assert_eq!(
        u32::from_le_bytes(result.memory[132..136].try_into().unwrap()),
        0xdead_beef
    );
    assert_eq!(result.registers[3], 7);

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&program).unwrap();
    oracle.write_register(1, 42).unwrap();
    oracle.write_register(2, 256).unwrap();
    oracle.write_register(3, 7).unwrap();
    oracle.write_register(6, 128).unwrap();
    oracle.write_byte(132, 0xef).unwrap();
    oracle.write_byte(133, 0xbe).unwrap();
    oracle.write_byte(134, 0xad).unwrap();
    oracle.write_byte(135, 0xde).unwrap();
    oracle.step_checked().unwrap();
    oracle.step_checked().unwrap();
    let expected = oracle.get_state();
    assert_eq!(result.registers, expected.registers);
    assert_eq!(result.memory, expected.memory[..256]);
}

#[test]
fn precise_store_receipts_are_ordered_and_addresses_wrap_before_bounds_checks() {
    use adapter::run_d05_precise_memory;
    use riscv_simulator::encoding::{assemble, encode_ecall, encode_lw, encode_sw};

    let repeated_store = assemble(&[
        encode_sw(1, 10, 0),
        encode_sw(2, 10, 0),
        encode_lw(3, 10, 0),
        encode_ecall(),
    ]);
    let repeated = run_d05_precise_memory(
        &repeated_store,
        256,
        &[D05InitialWord {
            address: 128,
            value: 7,
        }],
        &[(1, 41), (2, 55), (10, 128)],
        100,
    )
    .unwrap();
    assert_eq!(repeated.registers[3], 55);
    assert_eq!(repeated.store_receipts.len(), 2);
    assert_eq!(repeated.l1d_write_observations, 2);
    assert_eq!(
        repeated
            .store_receipts
            .iter()
            .map(|receipt| receipt.value)
            .collect::<Vec<_>>(),
        [41, 55]
    );
    assert!(repeated.store_receipts[0].commit_cycle < repeated.store_receipts[1].commit_cycle);
    assert_eq!(
        u32::from_le_bytes(repeated.memory[128..132].try_into().unwrap()),
        55
    );

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&repeated_store).unwrap();
    oracle.write_register(1, 41).unwrap();
    oracle.write_register(2, 55).unwrap();
    oracle.write_register(10, 128).unwrap();
    oracle.write_byte(128, 7).unwrap();
    let expected = oracle.run_checked(10).unwrap().final_state;
    assert_eq!(repeated.registers, expected.registers);
    assert_eq!(repeated.memory, expected.memory[..256]);

    let final_word_program = assemble(&[encode_sw(1, 10, 0), encode_ecall()]);
    let final_word = run_d05_precise_memory(
        &final_word_program,
        256,
        &[],
        &[(1, 0x1234_5678), (10, 252)],
        100,
    )
    .unwrap();
    assert_eq!(final_word.store_receipts[0].address, 252);
    assert_eq!(final_word.l1d_write_observations, 1);
    assert_eq!(
        u32::from_le_bytes(final_word.memory[252..256].try_into().unwrap()),
        0x1234_5678
    );

    let wrapped_program = assemble(&[
        encode_sw(1, 10, 129), // 0xffff_ffff + 129 wraps to byte 128.
        encode_lw(2, 11, 0),
        encode_ecall(),
    ]);
    let wrapped = run_d05_precise_memory(
        &wrapped_program,
        256,
        &[],
        &[(1, 0xa1b2_c3d4), (10, u32::MAX), (11, 128)],
        100,
    )
    .unwrap();
    assert_eq!(wrapped.fault, None);
    assert_eq!(wrapped.store_receipts[0].address, 128);
    assert_eq!(wrapped.l1d_write_observations, 1);
    assert_eq!(wrapped.registers[2], 0xa1b2_c3d4);

    let mut oracle = Rv32ISimulator::new();
    oracle.load_checked(&wrapped_program).unwrap();
    oracle.write_register(1, 0xa1b2_c3d4).unwrap();
    oracle.write_register(10, u32::MAX).unwrap();
    oracle.write_register(11, 128).unwrap();
    let expected = oracle.run_checked(10).unwrap().final_state;
    assert_eq!(wrapped.registers, expected.registers);
    assert_eq!(wrapped.memory, expected.memory[..256]);
}
