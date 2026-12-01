import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  GE225Simulator,
  assembleFixed,
  assembleShift,
  decodeInstruction,
  encodeInstruction,
  packWords,
  unpackWords,
} from "../src/index.js";

function ins(opcode: number, address = 0, modifier = 0): number {
  return encodeInstruction(opcode, modifier, address);
}

describe("GE225Simulator", () => {
  it("encodes, decodes, packs, unpacks, and disassembles instructions", () => {
    const word = encodeInstruction(0o01, 0o2, 0x1234 & 0x1fff);
    expect(decodeInstruction(word)).toEqual([0o01, 0o2, 0x1234 & 0x1fff]);
    expect(unpackWords(packWords([word, assembleFixed("NOP")]))).toEqual([word, assembleFixed("NOP")]);

    const sim = new GE225Simulator(64);
    expect(sim.disassembleWord(word)).toBe("ADD 0x1234,X2");
    expect(sim.disassembleWord(assembleFixed("NOP"))).toBe("NOP");
    expect(sim.disassembleWord(assembleShift("SLA", 5))).toBe("SLA 5");

    expect(() => encodeInstruction(-1, 0, 0)).toThrow(/opcode/);
    expect(() => encodeInstruction(0, 4, 0)).toThrow(/modifier/);
    expect(() => encodeInstruction(0, 0, 0x2000)).toThrow(/address/);
    expect(() => assembleFixed("UNKNOWN")).toThrow(/unknown fixed/);
    expect(() => assembleShift("SLA", 32)).toThrow(/shift count/);
    expect(() => assembleShift("UNKNOWN", 1)).toThrow(/unknown GE-225 shift/);
    expect(() => unpackWords(new Uint8Array([1, 2]))).toThrow(/multiple of 3/);
    expect(() => new GE225Simulator(0)).toThrow(/positive/);
    expect(() => sim.readWord(-1)).toThrow(/address out of range/);
    expect(() => sim.writeWord(64, 1)).toThrow(/address out of range/);
  });

  it("runs LDA/ADD/SUB/STA and tracks overflow and reset", () => {
    const sim = new GE225Simulator(64);
    sim.loadWords([
      ins(0o00, 10), // LDA 10 (1)
      ins(0o01, 11), // ADD 11 (2) -> 3
      ins(0o03, 12), // STA 12
      ins(0o02, 11), // SUB 11 (2) -> 1
      ins(0o03, 13), // STA 13
      assembleFixed("NOP"),
    ]);
    sim.writeWord(10, 1);
    sim.writeWord(11, 2);
    const traces = sim.run(6);
    expect(traces).toHaveLength(6);
    const state = sim.getState();
    expect(state.a).toBe(1);
    expect(state.memory[12]).toBe(3);
    expect(state.memory[13]).toBe(1);
    expect(state.overflow).toBe(false);

    // Overflow on signed 20-bit addition
    sim.reset();
    expect(sim.getState().a).toBe(0);
    expect(sim.getTypewriterOutput()).toBe("");
    sim.writeWord(10, (1 << 19) - 1);
    sim.writeWord(11, 1);
    sim.loadWords([ins(0o00, 10), ins(0o01, 11), assembleFixed("NOP")]);
    sim.run(3);
    expect(sim.getState().overflow).toBe(true);
  });

  it("stores P on SPB and loads through target with effective addressing", () => {
    const sim = new GE225Simulator();
    sim.loadWords([ins(0o07, 4, 2), assembleFixed("NOP"), assembleFixed("NOP"), assembleFixed("NOP"), ins(0o00, 10), assembleFixed("NOP"), 0, 0, 0, 0, 0x12345]);
    sim.run(3);
    const state = sim.getState();
    expect(state.xWords[2]).toBe(0);
    expect(state.a).toBe(0x12345);

    // LDX, INX, STX, BXL, BXH, BRU, SXG
    sim.reset();
    sim.writeWord(20, 5);
    sim.writeWord(21, 99);
    sim.loadWords([
      ins(0o06, 20, 1), // LDX 20, X1 (=5)
      ins(0o14, 3, 1),  // INX 3, X1 (=8)
      ins(0o17, 22, 1), // STX 22, X1
      ins(0o04, 8, 1),  // BXL 8, X1 (8 >= 8 -> skip next)
      ins(0o00, 21),    // skipped
      ins(0o05, 9, 1),  // BXH 9, X1 (8 < 9 -> skip next)
      ins(0o00, 21),    // skipped
      ins(0o00, 20, 1), // LDA 20+8=28 (0)
      ins(0o26, 10),    // BRU 10
      assembleFixed("NOP"),
      assembleFixed("LDO"),
      assembleFixed("SXG"), // select X group 1
      assembleFixed("NOP"),
    ]);
    sim.run(10);
    expect(sim.readWord(22)).toBe(8);
    expect(sim.getState().selectedXGroup).toBe(1);
    expect(sim.getState().a).toBe(1);
  });

  it("honors even/odd-address double load/store, DAD, DSU, MPY, and DVD", () => {
    const sim = new GE225Simulator();
    sim.writeWord(11, 0x13579);
    sim.loadWords([ins(0o10, 11), ins(0o13, 13), assembleFixed("NOP")]);
    sim.run(3);
    const state = sim.getState();
    expect(state.a).toBe(0x13579);
    expect(state.q).toBe(0x13579);
    expect(state.memory[13]).toBe(0x13579);

    // Even-address DLD, DAD, DSU, DST
    sim.reset();
    sim.writeWord(20, 0);
    sim.writeWord(21, 10);
    sim.writeWord(22, 0);
    sim.writeWord(23, 3);
    sim.loadWords([
      ins(0o10, 20), // DLD 20 -> A=0, Q=10
      ins(0o11, 22), // DAD 22 -> A=0, Q=13
      ins(0o12, 22), // DSU 22 -> A=0, Q=10
      ins(0o13, 24), // DST 24 -> mem[24]=0, mem[25]=10
      assembleFixed("NOP"),
    ]);
    sim.run(5);
    expect(sim.readWord(24)).toBe(0);
    expect(sim.readWord(25)).toBe(10);

    // MPY and DVD
    sim.reset();
    sim.writeWord(20, 6);
    sim.writeWord(21, 7);
    sim.writeWord(22, 5);
    sim.writeWord(23, 0);
    sim.loadWords([
      ins(0o00, 20),        // LDA 20 (6)
      assembleFixed("MAQ"), // Q=6, A=0
      ins(0o15, 21),        // MPY 21 (6*7+0 = 42)
      ins(0o16, 22),        // DVD 22 (42/5 -> A=8, Q=2)
      assembleFixed("NOP"),
    ]);
    sim.run(5);
    expect(sim.getState().a).toBe(8);
    expect(sim.getState().q).toBe(2);

    // DVD overflow when |A| >= |divisor|, and divide by zero
    sim.reset();
    sim.writeWord(20, 5);
    sim.writeWord(21, 0);
    sim.loadWords([ins(0o00, 20), ins(0o16, 20), ins(0o16, 21)]);
    sim.step();
    sim.step();
    expect(sim.getState().overflow).toBe(true);
    expect(() => sim.step()).toThrow(/divide by zero/);
  });

  it("executes EXT, CAB, DCB, ORY, and STO memory-reference instructions", () => {
    const sim = new GE225Simulator();
    sim.writeWord(20, 0b1111);
    sim.writeWord(21, 0b0101);
    sim.writeWord(22, 0o100000);
    sim.writeWord(24, 0);
    sim.writeWord(25, 5);
    sim.loadWords([
      ins(0o00, 20), // LDA 20 (0b1111)
      ins(0o20, 21), // EXT 21 -> A = 0b1111 & ~0b0101 = 0b1010
      ins(0o23, 21), // ORY 21 -> mem[21] |= 0b1010 -> 0b1111
      ins(0o27, 22), // STO 22 -> replace address bits of mem[22] with A&0x1fff
      ins(0o21, 20), // CAB 20 (mem[20]=15 > A=10 -> no skip)
      ins(0o22, 24), // DCB 24 (5 vs (A<<20)|Q > -> skip if <=)
      assembleFixed("NOP"),
    ]);
    sim.run(7);
    expect(sim.readWord(21)).toBe(0b1111);
    expect(sim.readWord(22)).toBe(0o100000 | 0b1010);

    // CAB equal (+1 skip) and less (+2 skip)
    sim.reset();
    sim.writeWord(20, 5);
    sim.writeWord(21, 3);
    sim.loadWords([
      ins(0o00, 20),        // 0: LDA 20 (A=5)
      ins(0o21, 20),        // 1: CAB 20 (5 == 5 -> pc += 1 -> skips 2)
      assembleFixed("LDZ"), // 2: skipped
      ins(0o21, 21),        // 3: CAB 21 (3 < 5 -> pc += 2 -> skips 4,5)
      assembleFixed("LDZ"), // 4: skipped
      assembleFixed("LDZ"), // 5: skipped
      assembleFixed("NOP"), // 6
    ]);
    sim.run(4);
    expect(sim.getState().a).toBe(5);
  });

  it("moves blocks with MOY", () => {
    const sim = new GE225Simulator();
    sim.writeWord(20, 0x11111);
    sim.writeWord(21, 0x22222);
    sim.writeWord(30, 40);
    sim.writeWord(31, ((1 << 20) - 2));
    sim.loadWords([ins(0o00, 30), assembleFixed("LQA"), ins(0o00, 31), assembleFixed("XAQ"), ins(0o24, 20), assembleFixed("NOP")]);
    sim.run(6);
    const state = sim.getState();
    expect(state.a).toBe(0);
    expect(state.memory[40]).toBe(0x11111);
    expect(state.memory[41]).toBe(0x22222);
  });

  it("supports console typewriter path and RCD error", () => {
    const sim = new GE225Simulator();
    sim.setControlSwitches(0o1633);
    sim.loadWords([
      assembleFixed("TYP"), // power off -> nReady false
      assembleFixed("RCS"),
      assembleFixed("TON"),
      assembleShift("SAN", 6),
      assembleFixed("TYP"),
      assembleFixed("OFF"),
      assembleFixed("HPT"),
      assembleFixed("NOP"),
    ]);
    sim.run(8);
    expect(sim.getTypewriterOutput()).toBe("-");
    expect(sim.getState().typewriterPower).toBe(false);
    expect(sim.getState().nReady).toBe(false);

    sim.reset();
    sim.loadWords([ins(0o25, 10)]);
    expect(() => sim.step()).toThrow(/no queued card-reader/);
  });

  it("loads queued records with RCD", () => {
    const sim = new GE225Simulator();
    sim.queueCardReaderRecord([0x11111, 0x22222]);
    sim.loadWords([ins(0o25, 10), assembleFixed("NOP")]);
    sim.run(2);
    expect(sim.getState().memory[10]).toBe(0x11111);
    expect(sim.getState().memory[11]).toBe(0x22222);
  });

  it("executes fixed arithmetic, register, mode, and branch-test instructions", () => {
    const sim = new GE225Simulator();
    sim.loadWords([
      assembleFixed("LDO"),         // A = 1
      assembleFixed("ADO"),         // A = 2
      assembleFixed("SBO"),         // A = 1
      assembleFixed("NEG"),         // A = -1 (0xFFFFF)
      assembleFixed("CHS"),         // flip sign -> 0x7FFFF
      assembleFixed("CPL"),         // bitwise not
      assembleFixed("LMO"),         // A = MASK_20
      assembleFixed("LDZ"),         // A = 0
      assembleFixed("LQA"),         // Q = 0
      assembleFixed("LAQ"),         // A = 0
      assembleFixed("SET_DECMODE"),
      assembleFixed("SET_PST"),
      assembleFixed("SET_BINMODE"),
      assembleFixed("SET_PBK"),
      assembleFixed("NOP"),
    ]);
    sim.run(15);
    const st = sim.getState();
    expect(st.a).toBe(0);
    expect(st.decimalMode).toBe(false);
    expect(st.automaticInterruptMode).toBe(false);

    // Branch tests
    sim.reset();
    sim.loadWords([
      assembleFixed("LDO"), // A = 1 (odd, positive, non-zero)
      assembleFixed("BOD"), // odd -> do not skip
      assembleFixed("BEV"), // not even -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("BPL"), // positive -> do not skip
      assembleFixed("BMI"), // not negative -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("BNZ"), // non-zero -> do not skip
      assembleFixed("BZE"), // not zero -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("BNO"), // no overflow -> do not skip
      assembleFixed("BOV"), // no overflow -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("BPC"), // no parity error -> do not skip
      assembleFixed("BPE"), // no parity error -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("BNR"), // nReady true -> do not skip
      assembleFixed("BNN"), // nReady true -> skip next
      assembleFixed("LDZ"), // skipped
      assembleFixed("NOP"),
    ]);
    sim.run(14);
    expect(sim.getState().a).toBe(1);
  });

  it("executes all shift instructions and rejects unimplemented opcodes", () => {
    const sim = new GE225Simulator();
    sim.loadWords([
      assembleFixed("LDO"),
      assembleShift("SLA", 3),  // A = 8
      assembleShift("SRA", 1),  // A = 4
      assembleShift("SCA", 2),  // A = 1
      assembleShift("SNA", 1),  // shift N into A
      assembleShift("SLD", 2),  // double shift left
      assembleShift("SRD", 1),  // double shift right
      assembleShift("SCD", 1),  // double rotate
      assembleShift("NAQ", 1),  // N-A-Q shift
      assembleShift("ANQ", 1),  // A-N-Q shift
      assembleShift("NOR", 4),  // normalize A
      assembleShift("DNO", 4),  // normalize A-Q
      assembleShift("SRD", 0),  // count=0 sign copy
      assembleShift("SLD", 0),  // count=0 sign copy
      assembleFixed("NOP"),
    ]);
    sim.run(15);
    expect(sim.getState().halted).toBe(false);

    // Unknown opcode throws
    sim.reset();
    sim.loadWords([encodeInstruction(0o37, 0, 0)]);
    expect(() => sim.step()).toThrow(/unknown GE-225 opcode/);
  });
});
