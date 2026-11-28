/** A deliberately small bridge from real RV32I execution into generic Core. */

import type { ISADecoder } from "@coding-adventures/core";
import type { PipelineToken } from "@coding-adventures/cpu-pipeline";
import type { RegisterFile as CoreRegisterFile } from "@coding-adventures/core";
import { Memory, RegisterFile } from "@coding-adventures/cpu-simulator";
import { CSRFile, RiscVDecoder, RiscVExecutor } from "@coding-adventures/riscv-simulator";

const IMPLEMENTED = new Set(["addi", "sw", "lw", "beq", "ecall"]);

/**
 * Adapts only addi/sw/lw/beq/ecall for the authenticated D05 teaching input.
 * Program bytes are supplied when constructing this decoder so zero-filled
 * memory after the text image is treated as inert fetch padding, while an
 * unsupported word inside the image is rejected.
 */
export class RiscVCoreAdapter implements ISADecoder {
  readonly forwardingMode = "operand-indexed-v1" as const;
  private readonly decoder = new RiscVDecoder();
  private readonly executor = new RiscVExecutor();
  private readonly scratchMemory: Memory;
  private readonly textEnd: number;

  constructor(programByteLength: number, memorySize: number) {
    if (!Number.isSafeInteger(programByteLength) || programByteLength < 0 || programByteLength % 4 !== 0) {
      throw new RangeError("programByteLength must be a non-negative multiple of four");
    }
    if (!Number.isSafeInteger(memorySize) || memorySize < 1 || programByteLength > memorySize) {
      throw new RangeError("memorySize must contain the complete program");
    }
    this.textEnd = programByteLength;
    this.scratchMemory = new Memory(memorySize);
    this.executor.csr = new CSRFile();
  }

  instructionSize(): number { return 4; }

  decode(rawInstruction: number, token: PipelineToken): PipelineToken {
    if (token.pc >= this.textEnd && rawInstruction === 0) {
      token.opcode = "PAD";
      token.rd = token.rs1 = token.rs2 = -1;
      return token;
    }
    const decoded = this.decoder.decode(rawInstruction, token.pc);
    if (decoded.mnemonic === "ecall" && (rawInstruction >>> 0) !== 0x00000073) {
      throw new Error(`unsupported SYSTEM encoding 0x${(rawInstruction >>> 0).toString(16)} at PC ${token.pc}`);
    }
    if (!IMPLEMENTED.has(decoded.mnemonic)) {
      throw new Error(`unsupported RV32I instruction ${decoded.mnemonic} at PC ${token.pc}`);
    }
    const f = decoded.fields;
    token.opcode = decoded.mnemonic;
    token.rd = f.rd ?? -1;
    token.rs1 = ["addi", "sw", "lw", "beq"].includes(decoded.mnemonic) ? (f.rs1 ?? -1) : -1;
    token.rs2 = ["sw", "beq"].includes(decoded.mnemonic) ? (f.rs2 ?? -1) : -1;
    token.immediate = f.imm ?? 0;
    token.regWrite = decoded.mnemonic === "addi" || decoded.mnemonic === "lw";
    token.memRead = decoded.mnemonic === "lw";
    token.memWrite = decoded.mnemonic === "sw";
    token.isBranch = decoded.mnemonic === "beq";
    return token;
  }

  execute(token: PipelineToken, coreRegisters: CoreRegisterFile): PipelineToken {
    if (token.opcode === "PAD") return token;
    const decoded = this.decoder.decode(token.rawInstruction, token.pc);
    const scratchRegisters = new RegisterFile(32, 32);
    for (let i = 0; i < 32; i++) scratchRegisters.write(i, coreRegisters.read(i));
    for (const bypass of token.forwardedOperands ?? []) {
      scratchRegisters.write(bypass.register, bypass.value);
    }

    if (token.opcode === "lw") {
      token.aluResult = (scratchRegisters.read(token.rs1) + token.immediate) >>> 0;
      return token;
    }

    const result = this.executor.execute(decoded, scratchRegisters, this.scratchMemory, token.pc);
    if (token.opcode === "addi") {
      token.writeData = result.registersChanged[`x${token.rd}`] ?? 0;
      token.aluResult = token.writeData;
    } else if (token.opcode === "sw") {
      token.aluResult = (scratchRegisters.read(token.rs1) + token.immediate) >>> 0;
      token.writeData = scratchRegisters.read(token.rs2);
      for (const address of Object.keys(result.memoryChanged).map(Number)) {
        if (address < token.aluResult || address >= token.aluResult + 4) {
          throw new Error(`RV32I executor returned an unexpected store byte at ${address}`);
        }
      }
    } else if (token.opcode === "beq") {
      token.branchTarget = result.nextPc >>> 0;
      token.branchTaken = token.branchTarget !== ((token.pc + 4) >>> 0);
      token.aluResult = token.branchTarget;
    } else if (token.opcode === "ecall") {
      token.isHalt = result.halted;
      if (!result.halted) throw new Error("bounded adapter expects zero-vector ECALL termination");
    }
    return token;
  }
}
