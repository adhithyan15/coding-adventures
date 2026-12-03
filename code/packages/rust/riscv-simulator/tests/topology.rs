use cpu_pipeline::{PipelineConfig, PipelineStage, StageCategory};
use riscv_simulator::{decode, Rv32ISimulator};
use sim_core::{simple_config, Core, ISADecoder, RegisterFile, RegisterFileConfig};

const INPUT_JSON: &str = include_str!("../../../../specs/fixtures/rv32i-topology-v1/input.json");
const CANONICAL_PROGRAM_HEX: &str = "930070001301b0007300000013000000130000001300000013000000";

#[test]
fn canonical_topology_fixture_runs_through_native_core_and_sequential_oracle() {
    let input: serde_json::Value = serde_json::from_str(INPUT_JSON).expect("fixture JSON");
    assert_eq!(input["schema"], "rv32i-pipeline-topology-input-v1");
    assert_eq!(input["id"], "register-only-four-vs-classic-five");
    assert_eq!(input["program_bytes_hex"], CANONICAL_PROGRAM_HEX);
    assert_eq!(input["entry_pc"], 0);
    assert_eq!(input["register_count"], 32);
    assert_eq!(input["ram_bytes"], 64);
    assert_eq!(input["initial_ram_fill"], 0);
    assert_eq!(input["max_cycles"], 16);
    assert!(!input["core_configuration"]["hazard_detection"]
        .as_bool()
        .expect("fixture hazard configuration"));
    assert_eq!(input["expected_data_memory_requests"], 0);
    assert_eq!(input["expected_halt_pc"], 8);
    assert_eq!(input["expected_retired_pcs"], serde_json::json!([0, 4, 8]));
    assert_eq!(input["expected_registers"][0], 0);
    assert_eq!(input["expected_registers"][1], 7);
    assert_eq!(input["expected_registers"][2], 11);
    assert_eq!(input["expected_registers"].as_array().unwrap().len(), 32);

    let program = decode_hex(CANONICAL_PROGRAM_HEX);
    let expected_memory = decode_hex(
        input["expected_memory_bytes_hex"]
            .as_str()
            .expect("expected memory image hex"),
    );
    assert_eq!(expected_memory.len(), 64);
    assert_eq!(&expected_memory[..program.len()], program.as_slice());

    let topologies = input["topologies"].as_array().expect("topologies");
    assert_eq!(topologies.len(), 2);
    let canonical_topologies = [
        (
            "register-only-four-stage",
            &["IF", "ID", "EX", "WB"][..],
            [4, 5, 6],
            6,
        ),
        (
            "classic-five-stage",
            &["IF", "ID", "EX", "MEM", "WB"][..],
            [5, 6, 7],
            7,
        ),
    ];

    let mut sequential = Rv32ISimulator::new();
    sequential
        .load_checked(&program)
        .expect("install sequential program");
    let oracle = sequential
        .run_checked(16)
        .expect("sequential execution halts within fixture budget");
    assert!(oracle.halted);
    assert_eq!(oracle.steps, 3);
    assert_eq!(oracle.final_state.registers[0..3], [0, 7, 11]);
    assert_eq!(&oracle.final_state.memory[..64], expected_memory.as_slice());

    for (topology, (expected_id, expected_names, expected_cycles, expected_total)) in
        topologies.iter().zip(canonical_topologies)
    {
        assert_eq!(topology["id"], expected_id);
        assert_eq!(topology["execution_width"], 1);
        assert_eq!(
            topology["expected_retirement_cycles"],
            serde_json::json!(expected_cycles)
        );
        assert_eq!(topology["expected_total_cycles"], expected_total);
        assert_eq!(topology["expected_stall_cycles"], 0);
        assert_eq!(topology["expected_flush_cycles"], 0);

        let fixture_stages = topology["stages"].as_array().expect("stage definitions");
        assert_eq!(fixture_stages.len(), expected_names.len());
        let stages = fixture_stages
            .iter()
            .zip(expected_names)
            .map(|(stage, expected_name)| {
                let name = stage["name"].as_str().expect("stage name");
                assert_eq!(name, *expected_name);
                let category = match stage["category"].as_str().expect("stage category") {
                    "fetch" => StageCategory::Fetch,
                    "decode" => StageCategory::Decode,
                    "execute" => StageCategory::Execute,
                    "memory" => StageCategory::Memory,
                    "writeback" => StageCategory::Writeback,
                    other => panic!("unsupported stage category {other}"),
                };
                PipelineStage {
                    name: name.to_string(),
                    description: String::new(),
                    category,
                }
            })
            .collect();

        let mut config = simple_config();
        config.memory_size = 64;
        // This register-only guest has no source/destination dependency; the
        // generic hazard unit is not under test in this topology comparison.
        config.hazard_detection = input["core_configuration"]["hazard_detection"]
            .as_bool()
            .expect("fixture hazard configuration");
        config.register_file = Some(RegisterFileConfig {
            count: 32,
            width: 32,
            zero_register: true,
        });
        config.pipeline = PipelineConfig {
            stages,
            execution_width: 1,
        };
        let mut core =
            Core::new(config, Box::new(TopologyDecoder)).expect("construct configured Rust Core");
        core.load_program(&program, 0);

        let mut retired_pcs = Vec::new();
        let mut retirement_cycles = Vec::new();
        let mut data_memory_operations = 0;
        for _ in 0..16 {
            let snapshot = core.step();
            for token in snapshot.stages.values() {
                if !token.is_bubble && (token.mem_read || token.mem_write) {
                    data_memory_operations += 1;
                }
            }
            if let Some(wb) = snapshot.stages.get("WB") {
                if !wb.is_bubble {
                    retired_pcs.push(wb.pc);
                    retirement_cycles.push(snapshot.cycle);
                }
            }
            if core.is_halted() {
                break;
            }
        }

        assert!(core.is_halted(), "{expected_id} must halt within 16 cycles");
        assert_eq!(retired_pcs, [0, 4, 8]);
        assert_eq!(
            retired_pcs.last().copied(),
            Some(input["expected_halt_pc"].as_i64().unwrap())
        );
        assert_eq!(retirement_cycles, expected_cycles);
        assert_eq!(core.cycle(), expected_total);
        assert_eq!(data_memory_operations, 0);

        let stats = core.stats();
        assert_eq!(stats.instructions_completed, 3);
        assert_eq!(stats.stall_count, 0);
        assert_eq!(stats.flush_count, 0);
        let l1d = stats
            .cache_stats
            .get("L1D")
            .expect("configured L1D statistics");
        assert_eq!(l1d.reads, 0);
        assert_eq!(l1d.writes, 0);

        let registers: Vec<u32> = (0..32)
            .map(|index| core.read_register(index as i64) as u32)
            .collect();
        let fixture_registers: Vec<u32> = input["expected_registers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(registers, fixture_registers);
        assert_eq!(registers, oracle.final_state.registers);

        let memory = core
            .read_memory_bytes(0, 64)
            .expect("read complete Core RAM image");
        assert_eq!(memory, expected_memory);
        assert_eq!(memory, oracle.final_state.memory[..64]);
    }
}

fn decode_hex(hex: &str) -> Vec<u8> {
    assert!(hex.len().is_multiple_of(2));
    hex.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII hex"), 16)
                .expect("valid hex byte")
        })
        .collect()
}

/// Fixture-only bridge from the repository RV32I decoder to generic Core.
/// The canonical program uses ADDI and exact ECALL only; execution remains in
/// the real Core while this adapter supplies those ISA callbacks.
struct TopologyDecoder;

impl ISADecoder for TopologyDecoder {
    fn decode(
        &self,
        raw_instruction: i64,
        mut token: cpu_pipeline::PipelineToken,
    ) -> cpu_pipeline::PipelineToken {
        let raw = raw_instruction as u32;
        let decoded = decode::decode(raw, token.pc as i32);
        token.raw_instruction = raw_instruction;
        token.opcode = decoded.mnemonic.clone();
        token.rd = field(&decoded.fields, "rd", -1) as i64;
        token.rs1 = field(&decoded.fields, "rs1", -1) as i64;
        token.rs2 = field(&decoded.fields, "rs2", -1) as i64;
        token.immediate = field(&decoded.fields, "imm", 0) as i64;
        match decoded.mnemonic.as_str() {
            "addi" => token.reg_write = true,
            "ecall" => token.is_halt = raw == 0x0000_0073,
            other => panic!("fixture contains unsupported instruction {other} ({raw:#010x})"),
        }
        token
    }

    fn execute(
        &self,
        mut token: cpu_pipeline::PipelineToken,
        reg_file: &RegisterFile,
    ) -> cpu_pipeline::PipelineToken {
        if token.opcode == "addi" {
            let source = reg_file.read(token.rs1) as u32;
            let result = source.wrapping_add(token.immediate as u32);
            token.alu_result = result as i64;
            token.write_data = result as i64;
        }
        token
    }

    fn instruction_size(&self) -> i64 {
        4
    }
}

fn field(fields: &std::collections::HashMap<String, i32>, name: &str, default: i32) -> i32 {
    fields.get(name).copied().unwrap_or(default)
}
