import { expect, test } from "@coding-adventures/test-bootstrap";
import { BOARD_CONFIGS } from "../src/board.ts";
import { RISCV_PROGRAM_WORDS, RiscVBoardMachine, runRiscVBoard, wordsToBytes } from "../src/riscv-adapter.ts";

test("the bounded RV32I probe has fixed instruction words and little-endian image", () => {
  expect(RISCV_PROGRAM_WORDS).toHaveLength(11);
  const bytes = wordsToBytes(RISCV_PROGRAM_WORDS);
  expect(bytes).toHaveLength(44);
  expect(Array.from(bytes.slice(0, 4))).toEqual([0x83, 0x40, 0, 0]);
});

test("RISC-V adapter honors instruction budgets without inventing completion", () => {
  const run = runRiscVBoard(BOARD_CONFIGS[0]!, 1);
  expect(run.halted).toBe(false);
  expect(run.cycles).toBe(1);
  expect(run.instructions).toEqual(["lbu"]);
  expect(run.consoleBytes).toEqual([]);
});

test("RISC-V adapter rejects invalid instruction budgets", () => {
  for (const budget of [-1, 0.5, Number.MAX_SAFE_INTEGER + 1, Number.NaN]) {
    expect(() => runRiscVBoard(BOARD_CONFIGS[0]!, budget)).toThrow(/nonnegative safe integer/);
    expect(() => new RiscVBoardMachine(BOARD_CONFIGS[0]!).run(budget)).toThrow(/nonnegative safe integer/);
  }
});

for (const board of BOARD_CONFIGS) test(`stateful RV32I stepping continues on board ${board.id}`, () => {
  const whole = runRiscVBoard(board, 16);
  const stepped = new RiscVBoardMachine(board);

  expect(stepped.snapshot().cycles).toBe(0);
  for (let index = 0; index < 16; index++) {
    const current = stepped.step();
    expect(current.cycles).toBe(Math.min(index + 1, whole.cycles));
    expect(current.instructions).toHaveLength(current.cycles);
  }
  expect(stepped.snapshot()).toEqual(whole);

  const splitBudget = new RiscVBoardMachine(board);
  splitBudget.run(3);
  splitBudget.run(13);
  expect(splitBudget.snapshot()).toEqual(whole);
});

test("stateful adapter stops at halt and fresh machines start independently", () => {
  const machine = new RiscVBoardMachine(BOARD_CONFIGS[0]!);
  expect(machine.run(0)).toEqual(machine.snapshot());
  const halted = machine.run(100);
  expect(halted.halted).toBe(true);
  expect(halted.instructions).toHaveLength(halted.cycles);
  expect(halted.budget).toBe(100);

  const afterHalt = machine.step();
  expect(afterHalt.cycles).toBe(halted.cycles);
  expect(afterHalt.pc).toBe(halted.pc);
  expect(afterHalt.instructions).toEqual(halted.instructions);
  expect(afterHalt.consoleBytes).toEqual(halted.consoleBytes);

  const fresh = new RiscVBoardMachine(BOARD_CONFIGS[0]!).snapshot();
  expect(fresh.cycles).toBe(0);
  expect(fresh.halted).toBe(false);
  expect(fresh.consoleBytes).toEqual([]);
});

test("constructor inputs and returned snapshots cannot mutate live board state", () => {
  const config = { ...BOARD_CONFIGS[0]! };
  const words = [...RISCV_PROGRAM_WORDS];
  const machine = new RiscVBoardMachine(config, words);
  config.id = "mutated-input";
  words[0] = 0;

  const first = machine.step();
  expect(first.board.id).toBe(BOARD_CONFIGS[0]!.id);
  expect(first.instructions).toEqual(["lbu"]);
  expect(first.programWords).toEqual(RISCV_PROGRAM_WORDS);
  first.board.id = "mutated-snapshot";
  first.programWords[0] = 0;
  first.programBytes[0] = 0;
  expect(first.registers.R1).toBe(0);
  first.registers.R1 = 0xdeadbeef;
  first.consoleBytes.push(0xff);
  first.deviceEffects.push({ kind: "fake", data: { address: "0" } });

  const afterWrite = machine.run(5);
  expect(afterWrite.consoleBytes).toEqual([79]);
  expect(afterWrite.deviceEffects).toHaveLength(1);
  afterWrite.deviceEffects[0]!.data.address = "mutated-effect";
  afterWrite.consoleBytes[0] = 0;

  const later = machine.snapshot();
  expect(later.board.id).toBe(BOARD_CONFIGS[0]!.id);
  expect(later.programWords).toEqual(RISCV_PROGRAM_WORDS);
  expect(later.programBytes[0]).toBe(0x83);
  expect(later.registers.R1).toBe(BOARD_CONFIGS[0]!.consoleAddress);
  expect(later.consoleBytes).toEqual([79]);
  expect(later.consoleText).toBe("O");
  expect(later.deviceEffects[0]?.data.address).toBe(String(BOARD_CONFIGS[0]!.consoleAddress));
  expect(later.instructions).toHaveLength(6);
});
