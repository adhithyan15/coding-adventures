-- Tests for intel4004_simulator — comprehensive coverage of the Intel 4004 ISA
--
-- We test every instruction category plus end-to-end programs from the spec.
-- Target: 95%+ coverage.

package.path = table.concat({
    "../src/?.lua",
    "../src/?/init.lua",
    "../../test_bootstrap/src/?.lua",
    "../../test_bootstrap/src/?/init.lua",
    package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local Intel4004 = require("coding_adventures.intel4004_simulator")

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        local ok, err = pcall(fn, ctx)
        if not ok then
            if getmetatable(err) == tb.Expect.AssertionError then
                return Verdict.fail("not-deep-equal", err.message)
            end
            error(err, 0)
        end
        return Verdict.pass()
    end)
end

-- =========================================================================
-- Helper: create a fresh CPU and run a byte-string program
-- =========================================================================
local function run(bytes_table, max_steps)
    local cpu = Intel4004.new()
    local traces = cpu:run(bytes_table, max_steps)
    return cpu, traces
end

-- =========================================================================
-- Basic state initialization
-- =========================================================================

test("initialization/zeroed_state", function()
    local cpu = Intel4004.new()
    expect(cpu.accumulator).to_be(0)
    expect(cpu.carry).to_be(false)
    expect(cpu.pc).to_be(0)
    expect(cpu.halted).to_be(false)
    for i = 1, 16 do
        expect(cpu.registers[i]).to_be(0)
    end
end)

-- =========================================================================
-- NOP and HLT
-- =========================================================================

test("NOP_HLT/nop_advances_pc", function()
    local cpu, traces = run({0x00, 0x01}, 10)
    expect(#traces).to_be(2)
    expect(traces[1].mnemonic).to_be("NOP")
    expect(cpu.halted).to_be(true)
end)

test("NOP_HLT/hlt_stops_execution", function()
    local cpu = Intel4004.new()
    cpu:run({0x01}, 100)
    expect(cpu.halted).to_be(true)
end)

test("NOP_HLT/step_after_halt_errors", function()
    local cpu = Intel4004.new()
    cpu:run({0x01}, 10)
    expect(function() cpu:step() end).to_throw()
end)

-- =========================================================================
-- LDM: Load immediate into accumulator
-- =========================================================================

test("LDM/loads_nibbles_0_to_15", function()
    for n = 0, 15 do
        local cpu = Intel4004.new()
        cpu:run({0xD0 | n, 0x01}, 10)
        expect(cpu.accumulator).to_be(n)
    end
end)

test("LDM/trace_mnemonic", function()
    local _, traces = run({0xD5, 0x01}, 10)
    expect(traces[1].mnemonic).to_be("LDM 5")
    expect(traces[1].accumulator_before).to_be(0)
    expect(traces[1].accumulator_after).to_be(5)
end)

-- =========================================================================
-- LD: Load register into accumulator
-- =========================================================================

test("LD/loads_each_register", function()
    for reg = 0, 15 do
        local cpu = Intel4004.new()
        cpu.registers[reg + 1] = 7
        cpu:run({0xA0 | reg, 0x01}, 10)
        expect(cpu.accumulator).to_be(7)
    end
end)

-- =========================================================================
-- XCH: Exchange accumulator and register
-- =========================================================================

test("XCH/swaps_accumulator_and_register", function()
    local cpu = Intel4004.new()
    cpu:run({0xD5, 0xB0, 0x01}, 10)  -- LDM 5, XCH R0, HLT
    expect(cpu.accumulator).to_be(0)   -- A had 5, swapped with R0=0
    expect(cpu.registers[1]).to_be(5)  -- R0 now has 5
end)

test("XCH/trace_before_after", function()
    local _, traces = run({0xD5, 0xB0, 0x01}, 10)
    expect(traces[2].mnemonic).to_be("XCH R0")
    expect(traces[2].accumulator_before).to_be(5)
    expect(traces[2].accumulator_after).to_be(0)
end)

-- =========================================================================
-- INC: Increment register
-- =========================================================================

test("INC/increments_register", function()
    local cpu = Intel4004.new()
    cpu.registers[3] = 5    -- R2 = 5
    cpu:run({0x62, 0x01}, 10)   -- INC R2
    expect(cpu.registers[3]).to_be(6)
end)

test("INC/wraps_15_to_0", function()
    local cpu = Intel4004.new()
    cpu.registers[1] = 15
    cpu:run({0x60, 0x01}, 10)
    expect(cpu.registers[1]).to_be(0)
end)

test("INC/does_not_affect_carry", function()
    local cpu = Intel4004.new()
    cpu.carry = false
    cpu.registers[1] = 15
    cpu:run({0x60, 0x01}, 10)
    expect(cpu.carry).to_be(false)
end)

-- =========================================================================
-- ADD: Add register to accumulator with carry
-- =========================================================================

test("ADD/adds_without_carry", function()
    -- 1 + 2 = 3
    local cpu, _ = run({0xD1, 0xB0, 0xD2, 0x80, 0x01}, 10)
    -- LDM 1, XCH R0, LDM 2, ADD R0, HLT
    expect(cpu.accumulator).to_be(3)
end)

test("ADD/sets_carry_on_overflow", function()
    -- A=10, R0=8: 10+8=18 > 15, carry set
    local cpu = Intel4004.new()
    cpu.accumulator    = 10
    cpu.registers[1]   = 8
    cpu:run({0x80, 0x01}, 10)
    expect(cpu.accumulator).to_be(2)  -- 18 & 0xF = 2
    expect(cpu.carry).to_be(true)
end)

test("ADD/includes_carry_in", function()
    -- A=5, R0=5, carry=true: 5+5+1=11
    local cpu = Intel4004.new()
    cpu.accumulator  = 5
    cpu.registers[1] = 5
    cpu.carry        = true
    cpu:run({0x80, 0x01}, 10)
    expect(cpu.accumulator).to_be(11)
    expect(cpu.carry).to_be(false)
end)

-- =========================================================================
-- SUB: Subtract register from accumulator
-- =========================================================================

test("SUB/subtracts_no_borrow", function()
    -- A=7, R0=3, carry=true (no borrow): 7 + ~3 + 0 = 7 + 12 = 19 → 3, carry=1
    local cpu = Intel4004.new()
    cpu.accumulator  = 7
    cpu.registers[1] = 3
    cpu.carry        = true   -- no borrow
    cpu:run({0x90, 0x01}, 10)
    expect(cpu.accumulator).to_be(4)
    expect(cpu.carry).to_be(true)
end)

test("SUB/borrows_when_a_lt_rn", function()
    -- A=3, R0=7, carry=true: 3 + ~7 + 0 = 3 + 8 = 11 → carry=0 (borrow occurred)
    local cpu = Intel4004.new()
    cpu.accumulator  = 3
    cpu.registers[1] = 7
    cpu.carry        = true
    cpu:run({0x90, 0x01}, 10)
    expect(cpu.carry).to_be(false)
end)

-- =========================================================================
-- CLB, CLC, STC, CMC
-- =========================================================================

test("CLB_CLC_STC_CMC/clb", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0xF
    cpu.carry = true
    cpu:run({0xF0, 0x01}, 10)
    expect(cpu.accumulator).to_be(0)
    expect(cpu.carry).to_be(false)
end)

test("CLB_CLC_STC_CMC/clc", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 7
    cpu.carry = true
    cpu:run({0xF1, 0x01}, 10)
    expect(cpu.accumulator).to_be(7)
    expect(cpu.carry).to_be(false)
end)

test("CLB_CLC_STC_CMC/stc", function()
    local cpu = Intel4004.new()
    cpu.carry = false
    cpu:run({0xFA, 0x01}, 10)
    expect(cpu.carry).to_be(true)
end)

test("CLB_CLC_STC_CMC/cmc_false_to_true", function()
    local cpu = Intel4004.new()
    cpu.carry = false
    cpu:run({0xF3, 0x01}, 10)
    expect(cpu.carry).to_be(true)
end)

test("CLB_CLC_STC_CMC/cmc_true_to_false", function()
    local cpu = Intel4004.new()
    cpu.carry = true
    cpu:run({0xF3, 0x01}, 10)
    expect(cpu.carry).to_be(false)
end)

-- =========================================================================
-- IAC, DAC
-- =========================================================================

test("IAC_DAC/iac_increments", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 5
    cpu:run({0xF2, 0x01}, 10)
    expect(cpu.accumulator).to_be(6)
    expect(cpu.carry).to_be(false)
end)

test("IAC_DAC/iac_wraps_sets_carry", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 15
    cpu:run({0xF2, 0x01}, 10)
    expect(cpu.accumulator).to_be(0)
    expect(cpu.carry).to_be(true)
end)

test("IAC_DAC/dac_decrements", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 5
    cpu:run({0xF8, 0x01}, 10)
    expect(cpu.accumulator).to_be(4)
    expect(cpu.carry).to_be(true)  -- no borrow
end)

test("IAC_DAC/dac_wraps_clears_carry", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0
    cpu:run({0xF8, 0x01}, 10)
    expect(cpu.accumulator).to_be(15)
    expect(cpu.carry).to_be(false)  -- borrow occurred
end)

-- =========================================================================
-- CMA: Complement accumulator
-- =========================================================================

test("CMA/inverts_4_bits", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 5   -- 0101 → ~0101 = 1010 = 10
    cpu:run({0xF4, 0x01}, 10)
    expect(cpu.accumulator).to_be(10)
end)

test("CMA/complement_of_0_is_15", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0
    cpu:run({0xF4, 0x01}, 10)
    expect(cpu.accumulator).to_be(15)
end)

-- =========================================================================
-- RAL, RAR: Rotate through carry
-- =========================================================================

test("RAL_RAR/ral", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0xA  -- 1010
    cpu.carry       = false
    cpu:run({0xF5, 0x01}, 10)
    -- Shift left: 1010 << 1 = 0100 with A3=1 going to carry, old_carry=0 to A0
    -- Result: 0100 | 0 = 0100 = 4, carry = 1
    expect(cpu.accumulator).to_be(4)
    expect(cpu.carry).to_be(true)
end)

test("RAL_RAR/rar", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0xA  -- 1010
    cpu.carry       = false
    cpu:run({0xF6, 0x01}, 10)
    -- Shift right: 1010 >> 1 = 0101 with A0=0 going to carry, old_carry=0 to A3
    -- Result: 0101 | (0 << 3) = 0101 = 5, carry = 0
    expect(cpu.accumulator).to_be(5)
    expect(cpu.carry).to_be(false)
end)

-- =========================================================================
-- TCC, TCS
-- =========================================================================

test("TCC_TCS/tcc_true", function()
    local cpu = Intel4004.new()
    cpu.carry = true
    cpu:run({0xF7, 0x01}, 10)
    expect(cpu.accumulator).to_be(1)
    expect(cpu.carry).to_be(false)
end)

test("TCC_TCS/tcc_false", function()
    local cpu = Intel4004.new()
    cpu.carry = false
    cpu:run({0xF7, 0x01}, 10)
    expect(cpu.accumulator).to_be(0)
end)

test("TCC_TCS/tcs_true", function()
    local cpu = Intel4004.new()
    cpu.carry = true
    cpu:run({0xF9, 0x01}, 10)
    expect(cpu.accumulator).to_be(10)
    expect(cpu.carry).to_be(false)
end)

test("TCC_TCS/tcs_false", function()
    local cpu = Intel4004.new()
    cpu.carry = false
    cpu:run({0xF9, 0x01}, 10)
    expect(cpu.accumulator).to_be(9)
end)

-- =========================================================================
-- DAA: Decimal adjust accumulator (BCD correction)
-- =========================================================================

test("DAA/no_adjustment", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 7
    cpu.carry = false
    cpu:run({0xFB, 0x01}, 10)
    expect(cpu.accumulator).to_be(7)
end)

test("DAA/adds_6_when_gt_9", function()
    -- A = 12 (BCD overflow): 12 + 6 = 18, A=2, carry remains (was false)
    local cpu = Intel4004.new()
    cpu.accumulator = 12
    cpu.carry = false
    cpu:run({0xFB, 0x01}, 10)
    expect(cpu.accumulator).to_be(2)
end)

test("DAA/bcd_7_plus_8", function()
    -- From spec: LDM 7, XCH R0, LDM 8, ADD R0, DAA, XCH R0, HLT
    local cpu, _ = run({0xD7, 0xB0, 0xD8, 0x80, 0xFB, 0xB0, 0x01}, 10)
    expect(cpu.registers[1]).to_be(5)  -- R0 = 5 (low BCD digit)
    expect(cpu.carry).to_be(true)
end)

-- =========================================================================
-- KBP: Keyboard process (1-hot to binary)
-- =========================================================================

local kbp_cases = {
    {0, 0}, {1, 1}, {2, 2}, {4, 3}, {8, 4},
    {3, 15}, {5, 15}, {6, 15}, {7, 15},   -- invalid inputs → 15
}
for _, c in ipairs(kbp_cases) do
    local input, expected = c[1], c[2]
    test(string.format("KBP/kbp_%d", input), function()
        local cpu = Intel4004.new()
        cpu.accumulator = input
        cpu:run({0xFC, 0x01}, 10)
        expect(cpu.accumulator).to_be(expected)
    end)
end

-- =========================================================================
-- JUN: Unconditional jump
-- =========================================================================

test("JUN/jumps_to_12bit_address", function()
    -- JUN to address 0x006, NOP, NOP, NOP, NOP, NOP, LDM 7, HLT
    local prog = {
        0x40, 0x06,  -- JUN 0x006
        0x00,        -- NOP (skipped)
        0x00, 0x00, 0x00,
        0xD7,        -- LDM 7  (at 0x006)
        0x01,        -- HLT
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(7)
end)

-- =========================================================================
-- JCN: Conditional jump
-- =========================================================================

test("JCN/jumps_when_zero", function()
    -- JCN 4, target  (test_zero=true)
    -- Target is page-relative: addr_after_jcn & 0xF00 | raw2
    -- Instruction at 0x000, 2 bytes, raw2 = 0x05 → jump to 0x005
    local prog = {
        0x14, 0x05,  -- JCN 4, 0x05 (jump if A==0)
        0xD9,        -- LDM 9  (skipped if A==0)
        0x00, 0x00,
        0xD7,        -- LDM 7  (at 0x005)
        0x01,        -- HLT
    }
    local cpu = Intel4004.new()
    cpu.accumulator = 0    -- A=0 → condition met
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(7)
end)

test("JCN/no_jump_when_false", function()
    local prog = {
        0x14, 0x05,  -- JCN 4, 0x05 (jump if A==0)
        0xD9,        -- LDM 9  (executed when A!=0)
        0x01,        -- HLT
        0x00, 0x00,
        0xD7,        -- LDM 7  (not reached)
        0x01,
    }
    local cpu = Intel4004.new()
    cpu.accumulator = 5    -- A=5 → condition NOT met
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(9)
end)

test("JCN/inversion_bit", function()
    -- JCN 0xC = 0x8 | 0x4: invert(test_zero)  → jump if A != 0
    local prog = {
        0x1C, 0x05,  -- JCN 12, 0x05 (jump if A != 0)
        0xD3,        -- LDM 3 (skipped)
        0x01, 0x00,
        0xD7,        -- LDM 7 (at 0x005)
        0x01,
    }
    local cpu = Intel4004.new()
    cpu.accumulator = 5   -- A != 0 → inverted test = jump
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(7)
end)

-- =========================================================================
-- JMS and BBL: Subroutine call/return
-- =========================================================================

test("JMS_BBL/subroutine_return", function()
    -- From spec: LDM 5, JMS ADD_THREE, XCH R0, HLT, (padding), ADD_THREE: IAC, IAC, IAC, BBL 0
    local prog = {
        0xD5,        -- 0x000: LDM 5
        0x50, 0x08,  -- 0x001: JMS 0x008 (ADD_THREE)
        0xB0,        -- 0x003: XCH R0
        0x01,        -- 0x004: HLT
        0x00, 0x00, 0x00, -- 0x005-0x007: padding
        0xF2,        -- 0x008: IAC
        0xF2,        -- 0x009: IAC
        0xF2,        -- 0x00A: IAC
        0xC0,        -- 0x00B: BBL 0
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.registers[1]).to_be(8)
end)

test("JMS_BBL/bbl_immediate", function()
    -- JMS sub, HLT ... sub: BBL 7
    local prog = {
        0x50, 0x04,  -- 0x000: JMS 0x004
        0x01,        -- 0x002: HLT
        0x00,        -- padding
        0xC7,        -- 0x004: BBL 7
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(7)
end)

test("JMS_BBL/nested_2_levels", function()
    local prog = {
        0x50, 0x06,  -- 0x000: JMS 0x006
        0x01,        -- 0x002: HLT
        0x00, 0x00, 0x00,
        0x50, 0x0A,  -- 0x006: JMS 0x00A
        0xC5,        -- 0x008: BBL 5
        0x00,
        0xC3,        -- 0x00A: BBL 3
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(5)
end)

-- =========================================================================
-- ISZ: Increment and skip if zero
-- =========================================================================

test("ISZ/jumps_when_nonzero", function()
    -- ISZ R0, 0x06 (page-relative)
    -- R0 starts at 0, increments to 1 → jump (non-zero)
    local prog = {
        0x70, 0x06,  -- 0x000: ISZ R0, 0x006
        0xD3,        -- 0x002: LDM 3 (skipped)
        0x01, 0x00, 0x00,
        0xD7,        -- 0x006: LDM 7
        0x01,        -- 0x007: HLT
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(7)
end)

test("ISZ/no_jump_when_zero", function()
    -- R0=15 → ISZ R0 → R0=0 → no jump → execute next instruction
    local prog = {
        0x70, 0x06,  -- 0x000: ISZ R0, 0x006
        0xD3,        -- 0x002: LDM 3 (executed because no jump)
        0x01,        -- 0x003: HLT
        0x00, 0x00,
        0xD7,        -- 0x006: LDM 7 (not reached)
        0x01,
    }
    local cpu = Intel4004.new()
    cpu.registers[1] = 15  -- R0 = 15
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(3)
end)

-- =========================================================================
-- FIM and SRC + RAM operations
-- =========================================================================

test("FIM_SRC_WRM_RDM/fim_loads_pair", function()
    -- FIM P0, 0x37 → R0=3, R1=7
    local cpu, _ = run({0x20, 0x37, 0x01}, 10)
    expect(cpu.registers[1]).to_be(3)  -- R0
    expect(cpu.registers[2]).to_be(7)  -- R1
end)

test("FIM_SRC_WRM_RDM/wrm_rdm_round_trip", function()
    -- FIM P0, 0x00 (R0=0, R1=0 → address register 0, char 0)
    -- SRC P0 (set RAM address)
    -- LDM 9, WRM (write 9 to RAM[0][0])
    -- LDM 0, RDM (clear A, then read back)
    local prog = {
        0x20, 0x00,  -- FIM P0, 0x00
        0x21,        -- SRC P0
        0xD9,        -- LDM 9
        0xE0,        -- WRM (write A=9 to RAM main char)
        0xD0,        -- LDM 0 (clear A)
        0xE9,        -- RDM (read RAM main char into A)
        0x01,        -- HLT
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.accumulator).to_be(9)
end)

-- =========================================================================
-- DCL: RAM bank selection
-- =========================================================================

test("DCL/bank_1", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 0
    cpu:run({0xFD, 0x01}, 10)
    expect(cpu.ram_bank).to_be(1)
end)

test("DCL/bank_2", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 1
    cpu:run({0xFD, 0x01}, 10)
    expect(cpu.ram_bank).to_be(2)
end)

test("DCL/bank_4", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 3
    cpu:run({0xFD, 0x01}, 10)
    expect(cpu.ram_bank).to_be(4)
end)

-- =========================================================================
-- WRR and RDR: ROM I/O port
-- =========================================================================

test("WRR_RDR/round_trip", function()
    local cpu = Intel4004.new()
    cpu.accumulator = 11
    cpu:run({0xE2, 0xD0, 0xEA, 0x01}, 10)
    -- WRR: port = 11; LDM 0: A=0; RDR: A = port = 11
    expect(cpu.accumulator).to_be(11)
end)

-- =========================================================================
-- Status characters: WR0-WR3, RD0-RD3
-- =========================================================================

test("WR_RD_status/all_4_status_chars", function()
    -- FIM P0, 0x00, SRC P0, LDM N, WRN, LDM 0, RDN, HLT
    for idx = 0, 3 do
        local cpu = Intel4004.new()
        cpu:run({
            0x20, 0x00,            -- FIM P0, 0x00
            0x21,                  -- SRC P0
            0xD0 | (idx + 5),      -- LDM (idx+5)
            0xE4 + idx,            -- WRn
            0xD0,                  -- LDM 0
            0xEC + idx,            -- RDn
            0x01,                  -- HLT
        }, 20)
        expect(cpu.accumulator).to_be(idx + 5)
    end
end)

-- =========================================================================
-- End-to-end: x = 1 + 2
-- =========================================================================

test("E2E/add_1_plus_2", function()
    -- LDM 1, XCH R0, LDM 2, ADD R0, XCH R1, HLT
    local prog = {0xD1, 0xB0, 0xD2, 0x80, 0xB1, 0x01}
    local cpu = Intel4004.new()
    cpu:run(prog, 20)
    expect(cpu.registers[2]).to_be(3)
end)

-- =========================================================================
-- End-to-end: 3 × 4 using ISZ loop
-- =========================================================================

test("E2E/multiply_3_times_4", function()
    -- Multiply 3 × 4 using repeated addition:
    -- FIM P0, 0x30 (R0=3, R1=0)
    -- FIM P1, 0x0C (R2=0, R3=12 which is -4 mod 16)
    -- LOOP: LD R0, ADD R2, XCH R2, ISZ R3, LOOP
    -- HLT
    local prog = {
        0x20, 0x30,  -- 0x000: FIM P0, 0x30 (R0=3, R1=0)
        0x22, 0x0C,  -- 0x002: FIM P1, 0x0C (R2=0, R3=12)
        0xA0,        -- 0x004: LD R0  (LOOP)
        0x82,        -- 0x005: ADD R2
        0xB2,        -- 0x006: XCH R2
        0x73, 0x04,  -- 0x007: ISZ R3, 0x004 (same page: 0x004)
        0x01,        -- 0x009: HLT
    }
    local cpu = Intel4004.new()
    cpu:run(prog, 100)
    expect(cpu.registers[3]).to_be(12)
end)

-- =========================================================================
-- Reset
-- =========================================================================

test("reset/clears_all_state", function()
    local cpu = Intel4004.new()
    cpu:run({0xD9, 0x01}, 10)
    cpu:reset()
    expect(cpu.accumulator).to_be(0)
    expect(cpu.pc).to_be(0)
    expect(cpu.carry).to_be(false)
    expect(cpu.halted).to_be(false)
end)

os.exit(Harness.run_main(suite), true)
