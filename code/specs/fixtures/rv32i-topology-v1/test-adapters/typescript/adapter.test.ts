import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { Core, defaultCoreConfig } from "../../../../../packages/typescript/core/src/index.js";
import { StageCategory, type PipelineConfig } from "../../../../../packages/typescript/cpu-pipeline/src/index.js";
import { RiscVSimulator } from "../../../../../packages/typescript/riscv-simulator/src/index.js";
import { RiscVCoreAdapter } from "../../../../../packages/typescript/riscv-core-adapter/src/index.js";
import { describe, expect, it } from "../../../../../packages/typescript/test-bootstrap/dist/index.js";

interface TopologyStage {
  name: string;
  category: "fetch" | "decode" | "execute" | "memory" | "writeback";
}

interface TopologyCase {
  id: string;
  execution_width: number;
  stages: TopologyStage[];
  expected_retirement_cycles: number[];
  expected_total_cycles: number;
  expected_stall_cycles: number;
  expected_flush_cycles: number;
}

interface Input {
  schema: string;
  id: string;
  entry_pc: number;
  program_bytes_hex: string;
  register_count: number;
  initial_registers: number[];
  ram_bytes: number;
  initial_ram_fill: number;
  max_cycles: number;
  core_configuration: { hazard_detection: boolean };
  topologies: TopologyCase[];
  expected_retired_pcs: number[];
  expected_halt_pc: number;
  expected_registers: number[];
  expected_data_memory_requests: number;
  expected_memory_bytes_hex: string;
}

const fixturePath = resolve(import.meta.dirname, "..", "..", "input.json");
const fixtureBytes = readFileSync(fixturePath);
const fixtureSha256 = createHash("sha256").update(fixtureBytes).digest("hex");
const input = JSON.parse(fixtureBytes.toString("utf8")) as Input;

function bytesFromHex(hex: string): Uint8Array {
  return Uint8Array.from(Buffer.from(hex, "hex"));
}

function pipelineConfig(topology: TopologyCase): PipelineConfig {
  const categories: Record<TopologyStage["category"], StageCategory> = {
    fetch: StageCategory.Fetch,
    decode: StageCategory.Decode,
    execute: StageCategory.Execute,
    memory: StageCategory.Memory,
    writeback: StageCategory.Writeback,
  };
  return {
    executionWidth: topology.execution_width,
    stages: topology.stages.map(stage => ({
      name: stage.name,
      description: stage.name,
      category: categories[stage.category],
    })),
  };
}

function coreMemoryImage(core: Core): number[] {
  const words = Array.from(
    { length: input.ram_bytes / 4 },
    (_, index) => core.memoryController().readWord(index * 4) >>> 0,
  );
  return words.flatMap(word => [word & 0xff, (word >>> 8) & 0xff, (word >>> 16) & 0xff, (word >>> 24) & 0xff]);
}

describe("external canonical RV32I topology evidence", () => {
  it("executes the exact input through four-stage and classic five-stage Cores", () => {
    expect(fixtureSha256).toBe("b7505044a95610ebbd0f07482b9e4bb267f0c14f0bcf65a840963102cb3e6b22");
    expect(input.schema).toBe("rv32i-pipeline-topology-input-v1");
    expect(input.id).toBe("register-only-four-vs-classic-five");
    expect(input.core_configuration.hazard_detection).toBe(false);
    expect(input.initial_registers).toEqual(Array.from({ length: input.register_count }, () => 0));
    expect(input.initial_ram_fill).toBe(0);

    const program = bytesFromHex(input.program_bytes_hex);
    const expectedMemory = bytesFromHex(input.expected_memory_bytes_hex);
    const sequential = new RiscVSimulator(input.ram_bytes);
    sequential.cpu.loadProgram(program, input.entry_pc);
    const sequentialTrace = sequential.cpu.run(input.max_cycles);
    const sequentialRegisters = Array.from({ length: input.register_count }, (_, index) => sequential.cpu.registers.read(index) >>> 0);

    expect(sequential.cpu.halted).toBe(true);
    expect(sequentialTrace.map(trace => trace.fetch.pc)).toEqual(input.expected_retired_pcs);
    expect(sequentialRegisters).toEqual(input.expected_registers);
    expect(sequential.cpu.memory.dump(0, input.ram_bytes)).toEqual(Array.from(expectedMemory));

    for (const topology of input.topologies) {
      const config = defaultCoreConfig();
      config.name = topology.id;
      config.pipeline = pipelineConfig(topology);
      config.hazardDetection = input.core_configuration.hazard_detection;
      config.registerFile = { count: input.register_count, width: 32, zeroRegister: true };
      config.memorySize = input.ram_bytes;

      const core = Core.create(config, new RiscVCoreAdapter(program.length, input.ram_bytes));
      core.loadProgram(program, input.entry_pc);
      const snapshots = [];
      for (let cycle = 0; cycle < input.max_cycles && !core.isHalted(); cycle++) snapshots.push(core.step());

      const retired = snapshots.flatMap(snapshot => {
        const token = snapshot.stages.WB;
        return token && !token.isBubble ? [token] : [];
      });
      const halt = retired.find(token => token.isHalt);
      const stats = core.stats();
      const l1d = stats.cacheStats["L1D"];

      expect(core.isHalted()).toBe(true);
      expect(retired.map(token => token.pc)).toEqual(input.expected_retired_pcs);
      expect(retired.map(token => token.rawInstruction)).toEqual(sequentialTrace.map(trace => trace.fetch.rawInstruction));
      expect(retired.map(token => token.stageEntered["WB"])).toEqual(topology.expected_retirement_cycles);
      expect(halt?.pc).toBe(input.expected_halt_pc);
      expect(retired.some(token => token.pc > input.expected_halt_pc)).toBe(false);
      expect(Array.from({ length: input.register_count }, (_, index) => core.readRegister(index) >>> 0)).toEqual(sequentialRegisters);
      expect(coreMemoryImage(core)).toEqual(Array.from(expectedMemory));
      expect(stats.totalCycles).toBe(topology.expected_total_cycles);
      expect(stats.instructionsCompleted).toBe(input.expected_retired_pcs.length);
      expect(stats.stallCount).toBe(topology.expected_stall_cycles);
      expect(stats.flushCount).toBe(topology.expected_flush_cycles);
      expect(snapshots.every(snapshot => !snapshot.stalled && !snapshot.flushing)).toBe(true);
      expect(l1d?.totalAccesses).toBe(input.expected_data_memory_requests);
      expect(l1d?.reads).toBe(0);
      expect(l1d?.writes).toBe(0);
    }
  });
});
