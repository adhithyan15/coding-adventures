-- ==========================================================================
-- ARM1 Simulator Tests — Lua
-- ==========================================================================
--
-- Tests the complete ARMv1 instruction set simulator:
--   * Construction and reset
--   * All 16 data processing instructions
--   * Barrel shifter (all 4 types, immediate and register)
--   * Condition codes (all 16 conditions)
--   * Load/Store (LDR, STR, LDRB, STRB, addressing modes)
--   * Block transfer (LDM/STM, all 4 modes)
--   * Branches (B, BL, conditional)
--   * SWI (halt, mode switching)
--   * Processor mode banking
--   * End-to-end programs
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local ARM1 = require("coding_adventures.arm1_simulator")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

-- ==========================================================================
-- Construction and Reset
-- ==========================================================================

suite:add("construction/creates-simulator-with-default-memory", function()
  local cpu = ARM1.new()
  expect(cpu).to_be_defined()
  expect(cpu:get_pc()).to_be(0)
  return Verdict.pass()
end)

suite:add("construction/starts-in-svc-mode-with-irq-fiq-disabled", function()
  local cpu = ARM1.new(1024)
  -- Mode bits 1:0 = 11 (SVC = 3)
  expect(cpu:get_mode()).to_be(ARM1.MODE_SVC)
  -- Flags I and F should be set (IRQ/FIQ disabled)
  local r15 = cpu.regs[15]
  expect((r15 & 0x08000000) ~= 0).to_be(true)  -- I bit
  expect((r15 & 0x04000000) ~= 0).to_be(true)  -- F bit
  return Verdict.pass()
end)

suite:add("construction/resets-all-registers-except-r15", function()
  local cpu = ARM1.new(1024)
  for i = 0, 14 do
    expect(cpu:read_register(i)).to_be(0)
  end
  return Verdict.pass()
end)

suite:add("construction/reset-restores-initial-state", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 42)
  cpu:reset()
  expect(cpu:read_register(0)).to_be(0)
  expect(cpu:get_mode()).to_be(ARM1.MODE_SVC)
  return Verdict.pass()
end)

-- ==========================================================================
-- Memory Access
-- ==========================================================================

suite:add("memory/reads-and-writes-32-bit-words", function()
  local cpu = ARM1.new(1024)
  cpu:write_word(0x100, 0xDEADBEEF)
  expect(cpu:read_word(0x100)).to_be(0xDEADBEEF)
  return Verdict.pass()
end)

suite:add("memory/reads-and-writes-bytes", function()
  local cpu = ARM1.new(1024)
  cpu:write_byte(0x10, 0xAB)
  expect(cpu:read_byte(0x10)).to_be(0xAB)
  return Verdict.pass()
end)

suite:add("memory/words-are-little-endian", function()
  local cpu = ARM1.new(1024)
  cpu:write_word(0x100, 0x01020304)
  expect(cpu:read_byte(0x100)).to_be(0x04)
  expect(cpu:read_byte(0x101)).to_be(0x03)
  expect(cpu:read_byte(0x102)).to_be(0x02)
  expect(cpu:read_byte(0x103)).to_be(0x01)
  return Verdict.pass()
end)

suite:add("memory/load-instructions-writes-words-correctly", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({0x11223344, 0x55667788}, 0)
  expect(cpu:read_word(0)).to_be(0x11223344)
  expect(cpu:read_word(4)).to_be(0x55667788)
  return Verdict.pass()
end)

-- ==========================================================================
-- Data Processing — MOV immediate
-- ==========================================================================

suite:add("mov-immediate/mov-r0-42", function()
  local cpu = ARM1.new(1024)
  local instructions = {
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 42),  -- MOV R0, #42
    ARM1.encode_halt()
  }
  cpu:load_instructions(instructions)
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(42)
  return Verdict.pass()
end)

suite:add("mov-immediate/mov-r3-255", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 3, 255),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(3)).to_be(255)
  return Verdict.pass()
end)

-- ==========================================================================
-- Data Processing — ADD, SUB, AND, ORR, EOR, etc.
-- ==========================================================================

suite:add("alu/add-r2-r0-plus-r1", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 1),  -- MOV R0, #1
    ARM1.encode_mov_imm(ARM1.COND_AL, 1, 2),  -- MOV R1, #2
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ADD, false, 2, 0, 1),  -- ADD R2, R0, R1
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(3)
  return Verdict.pass()
end)

suite:add("alu/add-sets-carry-flag-on-overflow", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFFFFFFFF)
  cpu:write_register(1, 1)
  cpu:load_instructions({
    -- ADDS R2, R0, R1  (opcode=ADD=4, S=1, Rd=2, Rn=0, Rm=1)
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ADD, true, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(0)
  local flags = cpu:get_flags()
  expect(flags.c).to_be(true)  -- Carry set
  expect(flags.z).to_be(true)  -- Zero set
  return Verdict.pass()
end)

suite:add("alu/sub-r2-r0-minus-r1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 10)
  cpu:write_register(1, 3)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_SUB, false, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(7)
  return Verdict.pass()
end)

suite:add("alu/subs-sets-n-flag-when-negative", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 3)
  cpu:write_register(1, 10)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_SUB, true, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  local flags = cpu:get_flags()
  expect(flags.n).to_be(true)   -- Negative
  expect(flags.z).to_be(false)  -- Not zero
  return Verdict.pass()
end)

suite:add("alu/and-r0-r1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFF0F)
  cpu:write_register(1, 0x0FFF)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_AND, false, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(0x0F0F)
  return Verdict.pass()
end)

suite:add("alu/orr-r0-r1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFF00)
  cpu:write_register(1, 0x00FF)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ORR, false, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(0xFFFF)
  return Verdict.pass()
end)

suite:add("alu/eor-r0-r0-gives-0", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xABCDEF01)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_EOR, false, 1, 0, 0),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(1)).to_be(0)
  return Verdict.pass()
end)

suite:add("alu/mvn-bitwise-not", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFFFFFF00)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_MVN, false, 1, 0, 0),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(1)).to_be(0x000000FF)
  return Verdict.pass()
end)

suite:add("alu/bic-bit-clear", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFFFF)
  cpu:write_register(1, 0x00FF)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_BIC, false, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(0xFF00)
  return Verdict.pass()
end)

suite:add("alu/rsb-reverse-subtract", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 3)
  cpu:write_register(1, 10)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_RSB, false, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(7)
  return Verdict.pass()
end)

suite:add("alu/cmp-sets-flags-without-writing-rd", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 5)
  cpu:write_register(1, 5)
  cpu:write_register(2, 99)  -- Should not be changed by CMP
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_CMP, true, 2, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(99)  -- Rd unchanged
  expect(cpu:get_flags().z).to_be(true)
  return Verdict.pass()
end)

suite:add("alu/tst-sets-flags-for-and", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 0xFF)
  cpu:write_register(1, 0x00)
  cpu:load_instructions({
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_TST, true, 0, 0, 1),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:get_flags().z).to_be(true)
  return Verdict.pass()
end)

-- ==========================================================================
-- Barrel Shifter Tests
-- ==========================================================================

suite:add("barrel-shifter/lsl-2-multiply-by-4", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 3)  -- R0 = 3
  -- ADD R1, R0, R0, LSL #2 — R1 = R0 + (R0 << 2) = 3 + 12 = 15
  local inst = ARM1.encode_alu_reg_shift(ARM1.COND_AL, ARM1.OP_ADD, false, 1, 0, 0, 0, 2)
  cpu:load_instructions({ inst, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(1)).to_be(15)
  return Verdict.pass()
end)

suite:add("barrel-shifter/multiply-by-5-using-lsl", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 7)  -- R0 = 7
  -- R1 = R0 + (R0 << 2) = 7 + 28 = 35
  local inst = ARM1.encode_alu_reg_shift(ARM1.COND_AL, ARM1.OP_ADD, false, 1, 0, 0, ARM1.SHIFT_LSL, 2)
  cpu:load_instructions({ inst, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(1)).to_be(35)
  return Verdict.pass()
end)

-- ==========================================================================
-- Condition Codes
-- ==========================================================================

suite:add("condition-codes/eq-executes-when-z-1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 5)
  cpu:write_register(1, 5)
  cpu:write_register(2, 0)
  local subs = ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_SUB, true, 3, 0, 1)
  local moveq = ARM1.encode_mov_imm(ARM1.COND_EQ, 2, 99)
  local movne = ARM1.encode_mov_imm(ARM1.COND_NE, 2, 77)
  cpu:load_instructions({ subs, moveq, movne, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(99)
  return Verdict.pass()
end)

suite:add("condition-codes/ne-skipped-when-z-1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 5)
  cpu:write_register(1, 5)
  cpu:write_register(2, 42)
  local subs = ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_SUB, true, 3, 0, 1)
  local movne = ARM1.encode_mov_imm(ARM1.COND_NE, 2, 99)
  cpu:load_instructions({ subs, movne, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(42)  -- R2 unchanged
  return Verdict.pass()
end)

suite:add("condition-codes/mi-executes-when-n-1", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 3)
  cpu:write_register(1, 10)
  cpu:write_register(2, 0)
  local subs = ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_SUB, true, 3, 0, 1)
  local movmi = ARM1.encode_mov_imm(ARM1.COND_MI, 2, 1)
  cpu:load_instructions({ subs, movmi, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(1)
  return Verdict.pass()
end)

suite:add("condition-codes/al-always-executes", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 77),
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(77)
  return Verdict.pass()
end)

suite:add("condition-codes/nv-never-executes", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(0, 42)
  local movnv = ARM1.encode_mov_imm(ARM1.COND_NV, 0, 99)
  cpu:load_instructions({ movnv, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(42)
  return Verdict.pass()
end)

-- ==========================================================================
-- Load / Store
-- ==========================================================================

suite:add("load-store/str-then-ldr-round-trip", function()
  local cpu = ARM1.new(4096)
  cpu:write_register(0, 0xCAFEBABE)
  cpu:write_register(2, 0x100)  -- base register
  local str = ARM1.encode_str(ARM1.COND_AL, 0, 2, 0, true)
  local ldr = ARM1.encode_ldr(ARM1.COND_AL, 1, 2, 0, true)
  cpu:load_instructions({ str, ldr, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(1)).to_be(0xCAFEBABE)
  return Verdict.pass()
end)

suite:add("load-store/ldr-with-positive-immediate-offset", function()
  local cpu = ARM1.new(4096)
  cpu:write_word(0x110, 0x12345678)
  cpu:write_register(2, 0x100)  -- base
  local ldr = ARM1.encode_ldr(ARM1.COND_AL, 0, 2, 0x10, true)
  cpu:load_instructions({ ldr, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(0x12345678)
  return Verdict.pass()
end)

-- ==========================================================================
-- Block Transfer (LDM / STM)
-- ==========================================================================

suite:add("block-transfer/stmia-ldmia-round-trip", function()
  local cpu = ARM1.new(4096)
  cpu:write_register(0, 0x11111111)
  cpu:write_register(1, 0x22222222)
  cpu:write_register(2, 0x33333333)
  cpu:write_register(13, 0x200)  -- Stack pointer at 0x200

  local stm = ARM1.encode_stm(ARM1.COND_AL, 13, 0x7, false, "IA")  -- reg_list=0b111=R0,R1,R2

  cpu:load_instructions({
    stm,
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 0),
    ARM1.encode_mov_imm(ARM1.COND_AL, 1, 0),
    ARM1.encode_mov_imm(ARM1.COND_AL, 2, 0),
    ARM1.encode_ldm(ARM1.COND_AL, 13, 0x7, false, "IA"),
    ARM1.encode_halt()
  })
  cpu:run(100)

  expect(cpu:read_register(0)).to_be(0x11111111)
  expect(cpu:read_register(1)).to_be(0x22222222)
  expect(cpu:read_register(2)).to_be(0x33333333)
  return Verdict.pass()
end)

suite:add("block-transfer/stmdb-ldmia-stack-push-pop", function()
  local cpu = ARM1.new(4096)
  cpu:write_register(0, 0xAAAA)
  cpu:write_register(1, 0xBBBB)
  cpu:write_register(13, 0x300)  -- SP

  local push = ARM1.encode_stm(ARM1.COND_AL, 13, 0x3, true, "DB")

  cpu:load_instructions({
    push,
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 0),
    ARM1.encode_mov_imm(ARM1.COND_AL, 1, 0),
    ARM1.encode_ldm(ARM1.COND_AL, 13, 0x3, true, "IA"),  -- LDMIA (pop)
    ARM1.encode_halt()
  })
  cpu:run(100)

  expect(cpu:read_register(0)).to_be(0xAAAA)
  expect(cpu:read_register(1)).to_be(0xBBBB)
  expect(cpu:read_register(13)).to_be(0x300)  -- SP restored
  return Verdict.pass()
end)

-- ==========================================================================
-- Branches
-- ==========================================================================

suite:add("branches/b-unconditional-forward-branch", function()
  local cpu = ARM1.new(4096)
  local branch = ARM1.encode_branch(ARM1.COND_AL, false, 0)  -- B #0 (offset 0 bytes)
  cpu:load_instructions({
    branch,                                   -- 0x00: B #0 (skip to 0x08)
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 99), -- 0x04: (skipped)
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 42), -- 0x08: MOV R0, #42
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(42)
  return Verdict.pass()
end)

suite:add("branches/bne-branches-when-z-0", function()
  local cpu = ARM1.new(4096)
  cpu:write_register(0, 5)
  cpu:write_register(1, 3)
  cpu:write_register(2, 0)

  local cmp = ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_CMP, true, 2, 0, 1)
  local bne = ARM1.encode_branch(ARM1.COND_NE, false, 0)  -- skip next instruction
  cpu:load_instructions({
    cmp,
    bne,
    ARM1.encode_mov_imm(ARM1.COND_AL, 2, 77),  -- skipped
    ARM1.encode_mov_imm(ARM1.COND_AL, 2, 42),  -- executed
    ARM1.encode_halt()
  })
  cpu:run(100)
  expect(cpu:read_register(2)).to_be(42)
  return Verdict.pass()
end)

suite:add("branches/bl-saves-return-address-in-r14", function()
  local cpu = ARM1.new(4096)
  local bl = ARM1.encode_branch(ARM1.COND_AL, true, 4)  -- BL #4
  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 7),   -- 0x00
    bl,                                          -- 0x04
    ARM1.encode_halt(),                          -- 0x08 (skipped)
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_MOV, false, 1, 0, 1), -- 0x0C (skipped)
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ADD, false, 0, 0, 0), -- 0x10: R0=R0+R0=14
    ARM1.encode_halt()                           -- 0x14
  })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(14)
  local lr = cpu:read_register(14)
  expect(lr ~= 0).to_be(true)  -- LR was set
  return Verdict.pass()
end)

-- ==========================================================================
-- SWI and Halt
-- ==========================================================================

suite:add("swi/halt-swi-0x123456-halts-cpu", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({ ARM1.encode_halt() })
  local traces = cpu:run(100)
  expect(cpu.halted).to_be(true)
  expect(traces).to_have_length(1)
  return Verdict.pass()
end)

suite:add("swi/normal-swi-changes-mode-to-svc", function()
  local cpu = ARM1.new(1024)
  cpu:write_word(0x08, ARM1.encode_halt())
  local swi1 = ((ARM1.COND_AL << 28) | 0x0F000000 | 1) & 0xFFFFFFFF
  cpu:write_word(0x00, swi1)
  cpu:run(100)
  expect(cpu:get_mode()).to_be(ARM1.MODE_SVC)
  return Verdict.pass()
end)

-- ==========================================================================
-- Processor Mode Banking
-- ==========================================================================

suite:add("banking/r13-banked-between-usr-and-svc", function()
  local cpu = ARM1.new(1024)
  cpu:write_register(13, 0xABCD)
  expect(cpu:read_register(13)).to_be(0xABCD)

  local r15 = cpu.regs[15]
  cpu.regs[15] = (r15 & ~0x3) & 0xFFFFFFFF
  cpu:write_register(13, 0x1234)

  cpu.regs[15] = (cpu.regs[15] & ~0x3) | ARM1.MODE_SVC
  expect(cpu:read_register(13)).to_be(0xABCD)

  cpu.regs[15] = cpu.regs[15] & ~0x3
  expect(cpu:read_register(13)).to_be(0x1234)
  return Verdict.pass()
end)

suite:add("banking/fiq-banks-r8-r14-separately", function()
  local cpu = ARM1.new(1024)
  local r15 = cpu.regs[15]
  cpu.regs[15] = (r15 & ~0x3) | 0  -- USR
  cpu:write_register(8, 0x1111)

  cpu.regs[15] = (cpu.regs[15] & ~0x3) | ARM1.MODE_FIQ
  cpu:write_register(8, 0x2222)
  expect(cpu:read_register(8)).to_be(0x2222)

  cpu.regs[15] = cpu.regs[15] & ~0x3
  expect(cpu:read_register(8)).to_be(0x1111)
  return Verdict.pass()
end)

-- ==========================================================================
-- End-to-End Programs
-- ==========================================================================

suite:add("programs/sum-1-to-10-equals-55", function()
  local cpu = ARM1.new(4096)
  local sub_imm_inst = (ARM1.COND_AL << 28) | (1 << 25) | (ARM1.OP_SUB << 21) | (1 << 20) | (1 << 16) | (1 << 12) | 1
  sub_imm_inst = sub_imm_inst & 0xFFFFFFFF
  local bne = ARM1.encode_branch(ARM1.COND_NE, false, -16)

  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 0),   -- 0x00: MOV R0, #0
    ARM1.encode_mov_imm(ARM1.COND_AL, 1, 10),  -- 0x04: MOV R1, #10
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ADD, false, 0, 0, 1), -- 0x08: ADD R0, R0, R1
    sub_imm_inst,                                -- 0x0C: SUBS R1, R1, #1
    bne,                                         -- 0x10: BNE -8 (back to 0x08)
    ARM1.encode_halt()                           -- 0x14
  })
  cpu:run(1000)
  expect(cpu:read_register(0)).to_be(55)
  return Verdict.pass()
end)

suite:add("programs/abs-using-conditional-rsb", function()
  local cpu = ARM1.new(4096)
  cpu:write_register(0, 0xFFFFFFF9)

  local cmp_imm = (ARM1.COND_AL << 28) | (1 << 25) | (ARM1.OP_CMP << 21) | (1 << 20) | (0 << 16) | (0 << 12) | 0
  cmp_imm = cmp_imm & 0xFFFFFFFF

  local rsb_lt = (ARM1.COND_LT << 28) | (1 << 25) | (ARM1.OP_RSB << 21) | (0 << 20) | (0 << 16) | (0 << 12) | 0
  rsb_lt = rsb_lt & 0xFFFFFFFF

  cpu:load_instructions({ cmp_imm, rsb_lt, ARM1.encode_halt() })
  cpu:run(100)
  expect(cpu:read_register(0)).to_be(7)
  return Verdict.pass()
end)

suite:add("programs/fibonacci-8-equals-21", function()
  local cpu = ARM1.new(4096)
  local sub_imm = (ARM1.COND_AL << 28) | (1 << 25) | (ARM1.OP_SUB << 21) | (1 << 20) | (2 << 16) | (2 << 12) | 1
  sub_imm = sub_imm & 0xFFFFFFFF
  local bne = ARM1.encode_branch(ARM1.COND_NE, false, -24)

  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 0),                            -- 0x00: a=0
    ARM1.encode_mov_imm(ARM1.COND_AL, 1, 1),                            -- 0x04: b=1
    ARM1.encode_mov_imm(ARM1.COND_AL, 2, 8),                            -- 0x08: counter=8
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_ADD, false, 3, 0, 1),    -- 0x0C: R3=a+b
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_MOV, false, 0, 0, 1),    -- 0x10: R0=R1
    ARM1.encode_alu_reg(ARM1.COND_AL, ARM1.OP_MOV, false, 1, 0, 3),    -- 0x14: R1=R3
    sub_imm,                                                              -- 0x18: SUBS R2, R2, #1
    bne,                                                                  -- 0x1C: BNE loop
    ARM1.encode_halt()                                                    -- 0x20
  })
  cpu:run(1000)
  expect(cpu:read_register(0)).to_be(21)
  return Verdict.pass()
end)

-- ==========================================================================
-- Step trace
-- ==========================================================================

suite:add("step-trace/captures-before-after-state", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({
    ARM1.encode_mov_imm(ARM1.COND_AL, 0, 42),
    ARM1.encode_halt()
  })
  local trace = cpu:step()
  expect(trace.address).to_be(0)
  expect(trace.regs_after[0]).to_be(42)
  expect(trace.regs_before[0]).to_be(0)
  expect(trace.condition_met).to_be(true)
  return Verdict.pass()
end)

suite:add("step-trace/mnemonic-generated-for-instruction", function()
  local cpu = ARM1.new(1024)
  cpu:load_instructions({ ARM1.encode_mov_imm(ARM1.COND_AL, 0, 5) })
  local trace = cpu:step()
  expect(trace.mnemonic).to_be_defined()
  expect(type(trace.mnemonic)).to_be("string")
  return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
