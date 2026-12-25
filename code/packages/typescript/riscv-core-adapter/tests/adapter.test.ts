import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { Core, simpleConfig } from "@coding-adventures/core";
import { newToken } from "@coding-adventures/cpu-pipeline";
import { RiscVCoreAdapter } from "../src/index.js";
import { expectContainsObjects } from "./contains-objects.js";

const programHex = "13003006930000001301000823201100930110008321010063841100930230061382110073000000";
const program = Uint8Array.from(
  Array.from({ length: programHex.length / 2 }, (_, i) => Number.parseInt(programHex.slice(i * 2, i * 2 + 2), 16)),
);

function runCore() {
  const config = simpleConfig();
  config.registerFile = { count: 32, width: 32, zeroRegister: true };
  config.memorySize = 256;
  const core = Core.create(config, new RiscVCoreAdapter(program.length, 256));
  core.loadProgram(program, 0);
  core.memoryController().writeWord(128, 42);
  const snapshots = [];
  for (let i = 0; i < 100 && !core.isHalted(); i++) snapshots.push(core.step());
  return { core, snapshots };
}

describe("RISC-V Core adapter", () => {
  it("rejects invalid adapter bounds and unsupported in-image instructions", () => {
    expect(() => new RiscVCoreAdapter(5, 256)).toThrow(/multiple of four/);
    expect(() => new RiscVCoreAdapter(8, 4)).toThrow(/contain the complete program/);

    const adapter = new RiscVCoreAdapter(4, 256);
    const token = newToken();
    expect(() => adapter.decode(0xffffffff, token)).toThrow(/unsupported RV32I instruction/);
    for (const systemWord of [0x00100073, 0x300110f3]) {
      const systemToken = newToken();
      expect(() => adapter.decode(systemWord, systemToken)).toThrow(/unsupported/);
    }
    expect(adapter.decode(0x00000073, newToken()).opcode).toBe("ecall");
    const padding = newToken();
    padding.pc = 4;
    expect(adapter.decode(0, padding).opcode).toBe("PAD");
  });

  it("executes actual instructions through IF/ID/EX/MEM/WB and commits only architectural effects", () => {
    const { core, snapshots } = runCore();
    expect(core.isHalted()).toBe(true);
    expect(core.readRegister(0)).toBe(0);
    expect(core.readRegister(1)).toBe(0);
    expect(core.readRegister(2)).toBe(128);
    expect(core.readRegister(3)).toBe(0);
    expect(core.readRegister(4)).toBe(1);
    expect(core.readRegister(5)).toBe(0);
    expect(core.memoryController().readWord(128)).toBe(0);

    expect(snapshots.some((s) => s.stalled)).toBe(true);
    expect(snapshots.some((s) => s.flushing)).toBe(true);
    const retired = snapshots.flatMap((s) => s.stages.WB ? [s.stages.WB] : []);
    expect(retired.filter((t) => !t.isBubble).map((t) => t.pc)).toEqual([0, 4, 8, 12, 16, 20, 24, 32, 36]);
    expect(retired.some((t) => t.pc === 28)).toBe(false);
    expectContainsObjects(retired.find((t) => t.pc === 12)?.forwardedOperands, [
      { operand: "rs1", register: 2, sourceStage: "EX" },
      { operand: "rs2", register: 1, sourceStage: "MEM" },
    ]);
    expect(core.stats().instructionsCompleted).toBe(9);
  });
});
