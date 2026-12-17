import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { Core, simpleConfig } from "../../../../../packages/typescript/core/src/index.js";
import { RiscVSimulator } from "../../../../../packages/typescript/riscv-simulator/src/index.js";
import { RiscVCoreAdapter } from "../../../../../packages/typescript/riscv-core-adapter/src/index.js";
import { expectContainsObjects } from "../../../../../packages/typescript/riscv-core-adapter/tests/contains-objects.js";
import { describe, expect, it } from "../../../../../packages/typescript/test-bootstrap/dist/index.js";

interface Input {
  schema: string;
  id: string;
  ram_bytes: number;
  max_cycles: number;
  program_bytes_hex: string;
  initial_memory_words: { address: number; value: number }[];
}

const fixturePath = resolve(import.meta.dirname, "..", "..", "input.json");
const fixtureBytes = readFileSync(fixturePath);
const input = JSON.parse(fixtureBytes.toString("utf8")) as Input;
const inputSha256 = createHash("sha256").update(fixtureBytes).digest("hex");

function fixtureProgram(): Uint8Array {
  return Uint8Array.from(Buffer.from(input.program_bytes_hex, "hex"));
}

describe("external canonical RV32I D05 adapter evidence", () => {
  it("uses the exact input and matches the independent sequential machine", () => {
    expect(inputSha256).toBe("fcf69bf2c614f0119c10c2b5d8a1b742c2bf9c1e7d847650ee6c09e736930744");
    expect(input.id).toBe("dependent-store-load-branch");
    expect(input.schema).toBe("go-riscv-d05-pipeline-input-v1");

    const program = fixtureProgram();
    const sequential = new RiscVSimulator(input.ram_bytes);
    for (const word of input.initial_memory_words) sequential.cpu.memory.writeWord(word.address, word.value);
    sequential.cpu.loadProgram(program);
    const sequentialTrace = sequential.cpu.run(input.max_cycles);

    const config = simpleConfig();
    config.registerFile = { count: 32, width: 32, zeroRegister: true };
    config.memorySize = input.ram_bytes;
    const core = Core.create(config, new RiscVCoreAdapter(program.length, input.ram_bytes));
    core.loadProgram(program, 0);
    for (const word of input.initial_memory_words) core.memoryController().writeWord(word.address, word.value);

    const snapshots = [];
    for (let cycle = 0; cycle < input.max_cycles && !core.isHalted(); cycle++) {
      snapshots.push(core.step());
    }
    expect(core.isHalted()).toBe(true);

    const stagedRetirement = snapshots.flatMap((snapshot) => {
      const token = snapshot.stages.WB;
      return token && !token.isBubble ? [token] : [];
    });
    const sequentialPcs = sequentialTrace.map((trace) => trace.fetch.pc);
    expect(stagedRetirement.map((token) => token.pc)).toEqual(sequentialPcs);
    for (const token of stagedRetirement) {
      expect(token.rawInstruction).toBe(sequentialTrace.find((trace) => trace.fetch.pc === token.pc)?.fetch.rawInstruction);
    }
    for (const snapshot of snapshots) {
      const fetched = snapshot.stages.IF;
      if (fetched && fetched.pc < program.length) {
        expect(fetched.rawInstruction).toBe(core.memoryController().readWord(fetched.pc));
      }
    }

    const adapterRegisters = Array.from({ length: 32 }, (_, i) => core.readRegister(i) >>> 0);
    const sequentialRegisters = Array.from({ length: 32 }, (_, i) => sequential.cpu.registers.read(i) >>> 0);
    expect(adapterRegisters).toEqual(sequentialRegisters);
    expect(adapterRegisters[0]).toBe(0);
    expect(adapterRegisters[5]).toBe(0);
    expect(core.memoryController().readWord(128) >>> 0).toBe(sequential.cpu.memory.readWord(128) >>> 0);
    expect(core.memoryController().readWord(128)).toBe(0);

    expect(snapshots.some((snapshot) => snapshot.stalled)).toBe(true);
    expect(snapshots.some((snapshot) => snapshot.flushing)).toBe(true);
    expect(snapshots.some((snapshot) => snapshot.stalled && snapshot.stages.ID?.pc === 24)).toBe(true);
    expect(stagedRetirement.some((token) => token.pc === 28)).toBe(false);
    const store = snapshots.map((snapshot) => snapshot.stages.EX).find((token) => token?.pc === 12);
    expectContainsObjects(store?.forwardedOperands, [
      { operand: "rs1", register: 2, sourceStage: "EX" },
      { operand: "rs2", register: 1, sourceStage: "MEM" },
    ]);
    const loadConsumer = snapshots.map((snapshot) => snapshot.stages.EX).find((token) => token?.pc === 24);
    expectContainsObjects(loadConsumer?.forwardedOperands, [
      { operand: "rs1", register: 3, sourceStage: "MEM" },
    ]);
    expect(core.stats().instructionsCompleted).toBe(sequentialTrace.length);
    expect(core.stats().stallCount).toBeGreaterThan(0);
    expect(core.stats().flushCount).toBeGreaterThan(0);
    expect(core.stats().forwardCount).toBeGreaterThan(0);
    expect({
      cycles: core.stats().totalCycles,
      stalls: core.stats().stallCount,
      flushes: core.stats().flushCount,
      forwards: core.stats().forwardCount,
    }).toEqual({ cycles: 16, stalls: 1, flushes: 1, forwards: 2 });
    expect(stagedRetirement.map((token) => [token.pc, token.stageEntered.WB])).toEqual([
      [0, 5], [4, 6], [8, 7], [12, 8], [16, 9], [20, 10], [24, 12], [32, 15], [36, 16],
    ]);
  });
});
