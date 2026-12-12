-- Tests for coding_adventures.clr_simulator
-- ==========================================
--
-- Tests every opcode, edge case, and error condition.
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local clr = require("coding_adventures.clr_simulator")

-- ============================================================================
-- Helpers
-- ============================================================================

--- Assemble and run a program, returning final simulator state and traces.
local function run_program(parts, opts)
    local bytecode = clr.assemble(parts)
    local sim = clr.new()
    sim = clr.load(sim, bytecode, opts)
    local final, traces = clr.run(sim)
    return final, traces
end

local suite = Harness.Suite.new()

-- ============================================================================
-- Module basics
-- ============================================================================

suite:add("module/has-a-version", function()
    expect(clr.VERSION).to_be("0.1.0")
    return Verdict.pass()
end)

suite:add("module/exports-opcode-constants", function()
    expect(clr.NOP).to_be(0x00)
    expect(clr.LDNULL).to_be(0x01)
    expect(clr.RET).to_be(0x2A)
    expect(clr.ADD).to_be(0x58)
    expect(clr.SUB).to_be(0x59)
    expect(clr.MUL).to_be(0x5A)
    expect(clr.DIV).to_be(0x5B)
    expect(clr.PREFIX_FE).to_be(0xFE)
    expect(clr.CEQ_BYTE).to_be(0x01)
    expect(clr.CGT_BYTE).to_be(0x02)
    expect(clr.CLT_BYTE).to_be(0x04)
    return Verdict.pass()
end)

-- ============================================================================
-- new() and load()
-- ============================================================================

suite:add("new-load/new-returns-empty-simulator", function()
    local sim = clr.new()
    expect(#sim.stack).to_be(0)
    expect(sim.pc).to_be(0)
    expect(sim.halted).to_be(false)
    return Verdict.pass()
end)

suite:add("new-load/load-resets-state", function()
    local sim = clr.new()
    local bytecode = {clr.RET}
    sim = clr.load(sim, bytecode)
    expect(sim.pc).to_be(0)
    expect(sim.halted).to_be(false)
    expect(#sim.stack).to_be(0)
    return Verdict.pass()
end)

suite:add("new-load/load-initializes-locals-with-specified-count", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.RET}, {num_locals = 8})
    expect(#sim.locals).to_be(8)
    for i = 1, 8 do
        expect(sim.locals[i]).to_be_nil()
    end
    return Verdict.pass()
end)

suite:add("new-load/load-defaults-to-16-locals", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.RET})
    expect(#sim.locals).to_be(16)
    return Verdict.pass()
end)

-- ============================================================================
-- NOP
-- ============================================================================

suite:add("nop/does-nothing", function()
    local bytecode = {clr.NOP, clr.RET}
    local sim = clr.new()
    sim = clr.load(sim, bytecode)
    local trace
    sim, trace = clr.step(sim)
    expect(trace.opcode).to_be("nop")
    expect(sim.pc).to_be(1)
    expect(#sim.stack).to_be(0)
    return Verdict.pass()
end)

-- ============================================================================
-- LDNULL
-- ============================================================================

suite:add("ldnull/pushes-nil", function()
    local bytecode = {clr.LDNULL, clr.RET}
    local sim = clr.new()
    sim = clr.load(sim, bytecode)
    local trace
    sim, trace = clr.step(sim)
    expect(trace.opcode).to_be("ldnull")
    expect(#sim.stack).to_be(1)
    expect(sim.stack[1]).to_be_nil()
    return Verdict.pass()
end)

-- ============================================================================
-- ldc.i4 variants
-- ============================================================================

for n = 0, 8 do
    suite:add(string.format("ldc-i4-short/ldc.i4.%d-pushes-%d", n, n), function()
        local bytecode = {clr.LDC_I4_0 + n, clr.RET}
        local sim = clr.new()
        sim = clr.load(sim, bytecode)
        sim, _ = clr.step(sim)
        expect(sim.stack[1]).to_be(n)
        return Verdict.pass()
    end)
end

suite:add("ldc-i4-s/pushes-positive-value", function()
    local sim, _ = run_program({ {clr.LDC_I4_S, 42}, {clr.RET} })
    expect(sim.stack[1]).to_be(42)
    return Verdict.pass()
end)

suite:add("ldc-i4-s/pushes-negative-value", function()
    local sim, _ = run_program({ {clr.LDC_I4_S, 246}, {clr.RET} })
    expect(sim.stack[1]).to_be(-10)
    return Verdict.pass()
end)

suite:add("ldc-i4-s/handles-minus-1", function()
    local sim, _ = run_program({ {clr.LDC_I4_S, 255}, {clr.RET} })
    expect(sim.stack[1]).to_be(-1)
    return Verdict.pass()
end)

suite:add("ldc-i4-32/pushes-large-positive-value", function()
    local bytes = clr.encode_ldc_i4(100000)
    bytes[#bytes + 1] = clr.RET
    local sim, _ = run_program({ bytes })
    expect(sim.stack[1]).to_be(100000)
    return Verdict.pass()
end)

suite:add("ldc-i4-32/pushes-large-negative-value", function()
    local bytes = clr.encode_ldc_i4(-100000)
    bytes[#bytes + 1] = clr.RET
    local sim, _ = run_program({ bytes })
    expect(sim.stack[1]).to_be(-100000)
    return Verdict.pass()
end)

-- ============================================================================
-- encode_ldc_i4
-- ============================================================================

suite:add("encode-ldc-i4/0-to-single-byte", function()
    local bytes = clr.encode_ldc_i4(0)
    expect(#bytes).to_be(1)
    expect(bytes[1]).to_be(clr.LDC_I4_0)
    return Verdict.pass()
end)

suite:add("encode-ldc-i4/8-to-single-byte", function()
    local bytes = clr.encode_ldc_i4(8)
    expect(#bytes).to_be(1)
    expect(bytes[1]).to_be(clr.LDC_I4_8)
    return Verdict.pass()
end)

suite:add("encode-ldc-i4/9-to-2-bytes", function()
    local bytes = clr.encode_ldc_i4(9)
    expect(#bytes).to_be(2)
    expect(bytes[1]).to_be(clr.LDC_I4_S)
    return Verdict.pass()
end)

suite:add("encode-ldc-i4/minus-1-to-2-bytes", function()
    local bytes = clr.encode_ldc_i4(-1)
    expect(#bytes).to_be(2)
    expect(bytes[1]).to_be(clr.LDC_I4_S)
    return Verdict.pass()
end)

suite:add("encode-ldc-i4/large-to-5-bytes", function()
    local bytes = clr.encode_ldc_i4(50000)
    expect(#bytes).to_be(5)
    expect(bytes[1]).to_be(clr.LDC_I4)
    return Verdict.pass()
end)

-- ============================================================================
-- stloc / ldloc
-- ============================================================================

for slot = 0, 3 do
    suite:add(string.format("stloc-ldloc-short/slot-%d-roundtrip", slot), function()
        local code = clr.assemble({
            clr.encode_ldc_i4(10 + slot),
            { clr.STLOC_0 + slot },
            { clr.LDLOC_0 + slot },
            { clr.RET },
        })
        local sim = clr.new()
        sim = clr.load(sim, code)
        local final, _ = clr.run(sim)
        expect(final.stack[1]).to_be(10 + slot)
        expect(final.locals[slot + 1]).to_be(10 + slot)
        return Verdict.pass()
    end)
end

suite:add("stloc-ldloc-s/store-and-load-slot-5", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(99),
        { clr.STLOC_S, 5 },
        { clr.LDLOC_S, 5 },
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code, {num_locals = 16})
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(99)
    expect(final.locals[6]).to_be(99)
    return Verdict.pass()
end)

-- ============================================================================
-- Arithmetic
-- ============================================================================

suite:add("add/1-plus-2-equals-3", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(1),
        clr.encode_ldc_i4(2),
        { clr.ADD },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(3)
    return Verdict.pass()
end)

suite:add("add/handles-negative-operands", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(-5),
        clr.encode_ldc_i4(3),
        { clr.ADD },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(-2)
    return Verdict.pass()
end)

suite:add("sub/10-minus-3-equals-7", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(10),
        clr.encode_ldc_i4(3),
        { clr.SUB },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(7)
    return Verdict.pass()
end)

suite:add("mul/4-times-5-equals-20", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(4),
        clr.encode_ldc_i4(5),
        { clr.MUL },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(20)
    return Verdict.pass()
end)

suite:add("div/10-div-2-equals-5", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(10),
        clr.encode_ldc_i4(2),
        { clr.DIV },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(5)
    return Verdict.pass()
end)

suite:add("div/truncates-toward-zero", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(7),
        clr.encode_ldc_i4(2),
        { clr.DIV },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(3)
    return Verdict.pass()
end)

suite:add("div/raises-on-division-by-zero", function()
    local bytecode = clr.assemble({
        clr.encode_ldc_i4(5),
        clr.encode_ldc_i4(0),
        { clr.DIV },
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, bytecode)
    sim, _ = clr.step(sim)
    sim, _ = clr.step(sim)
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- Compare instructions (two-byte opcodes)
-- ============================================================================

suite:add("ceq/equal-values-push-1", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(5),
        clr.encode_ldc_i4(5),
        { clr.PREFIX_FE, clr.CEQ_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(1)
    return Verdict.pass()
end)

suite:add("ceq/unequal-values-push-0", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(3),
        clr.encode_ldc_i4(5),
        { clr.PREFIX_FE, clr.CEQ_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(0)
    return Verdict.pass()
end)

suite:add("cgt/a-gt-b-push-1", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(10),
        clr.encode_ldc_i4(3),
        { clr.PREFIX_FE, clr.CGT_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(1)
    return Verdict.pass()
end)

suite:add("cgt/a-le-b-push-0", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(3),
        clr.encode_ldc_i4(10),
        { clr.PREFIX_FE, clr.CGT_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(0)
    return Verdict.pass()
end)

suite:add("clt/a-lt-b-push-1", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(2),
        clr.encode_ldc_i4(8),
        { clr.PREFIX_FE, clr.CLT_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(1)
    return Verdict.pass()
end)

suite:add("clt/a-ge-b-push-0", function()
    local sim, _ = run_program({
        clr.encode_ldc_i4(8),
        clr.encode_ldc_i4(2),
        { clr.PREFIX_FE, clr.CLT_BYTE },
        { clr.RET },
    })
    expect(sim.stack[1]).to_be(0)
    return Verdict.pass()
end)

-- ============================================================================
-- Branch instructions
-- ============================================================================

suite:add("br-s/skips-over-instructions", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(1),
        { clr.BR_S, 1 },
        clr.encode_ldc_i4(2),
        clr.encode_ldc_i4(3),
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(1)
    expect(final.stack[2]).to_be(3)
    return Verdict.pass()
end)

suite:add("br-s/negative-offset-creates-backward-jump", function()
    local code = {
        0x16,        -- ldc.i4.0
        0x0A,        -- stloc.0
        0x06,        -- ldloc.0  (loop start at pc=2)
        0x17,        -- ldc.i4.1
        0x58,        -- add
        0x0A,        -- stloc.0
        0x06,        -- ldloc.0
        0x19,        -- ldc.i4.3
        0xFE, 0x04,  -- clt
        0x2D, 246,   -- brtrue.s -10
        0x06,        -- ldloc.0
        0x2A,        -- ret
    }
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(3)
    return Verdict.pass()
end)

suite:add("brfalse-s/branches-when-value-is-0", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(0),
        { clr.BRFALSE_S, 2 },
        clr.encode_ldc_i4(42),
        clr.encode_ldc_i4(99),
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(99)
    expect(final.stack[2]).to_be_nil()
    return Verdict.pass()
end)

suite:add("brfalse-s/does-not-branch-when-non-zero", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(1),
        { clr.BRFALSE_S, 2 },
        clr.encode_ldc_i4(42),
        clr.encode_ldc_i4(99),
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(42)
    expect(final.stack[2]).to_be(99)
    return Verdict.pass()
end)

suite:add("brfalse-s/treats-null-as-false", function()
    local code = {
        clr.LDNULL,
        clr.BRFALSE_S, 1,
        clr.LDC_I4_1,
        clr.LDC_I4_2,
        clr.RET,
    }
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(2)
    return Verdict.pass()
end)

suite:add("brtrue-s/branches-when-value-is-non-zero", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(1),
        { clr.BRTRUE_S, 2 },
        clr.encode_ldc_i4(42),
        clr.encode_ldc_i4(99),
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(99)
    return Verdict.pass()
end)

suite:add("brtrue-s/does-not-branch-when-value-is-0", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(0),
        { clr.BRTRUE_S, 2 },
        clr.encode_ldc_i4(42),
        clr.encode_ldc_i4(99),
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(42)
    expect(final.stack[2]).to_be(99)
    return Verdict.pass()
end)

-- ============================================================================
-- ret
-- ============================================================================

suite:add("ret/halts-the-simulator", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.RET})
    sim, _ = clr.step(sim)
    expect(sim.halted).to_be(true)
    return Verdict.pass()
end)

suite:add("ret/step-after-halt-raises-error", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.RET})
    sim, _ = clr.step(sim)
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- run()
-- ============================================================================

suite:add("run/returns-all-traces", function()
    local code = clr.assemble({
        clr.encode_ldc_i4(5),
        clr.encode_ldc_i4(3),
        { clr.ADD },
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, traces = clr.run(sim)
    expect(#traces).to_be(4)
    expect(final.stack[1]).to_be(8)
    return Verdict.pass()
end)

suite:add("run/stops-at-max-steps", function()
    local code = { clr.BR_S, 254 }
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, traces = clr.run(sim, {max_steps = 5})
    expect(#traces).to_be(5)
    expect(final.halted).to_be(false)
    return Verdict.pass()
end)

-- ============================================================================
-- Trace contents
-- ============================================================================

suite:add("trace/captures-pc-opcode-stacks-and-description", function()
    local code = {clr.LDC_I4_3, clr.RET}
    local sim = clr.new()
    sim = clr.load(sim, code)
    local trace
    sim, trace = clr.step(sim)
    expect(trace.pc).to_be(0)
    expect(trace.opcode).to_be("ldc.i4.3")
    expect(#trace.stack_before).to_be(0)
    expect(#trace.stack_after).to_be(1)
    expect(trace.stack_after[1]).to_be(3)
    expect(trace.description).to_be_defined()
    return Verdict.pass()
end)

-- ============================================================================
-- Error conditions
-- ============================================================================

suite:add("errors/raises-on-stack-underflow", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.ADD, clr.RET})
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-pc-past-end-of-bytecode", function()
    local sim = clr.new()
    sim = clr.load(sim, {})
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-unknown-opcode", function()
    local sim = clr.new()
    sim = clr.load(sim, {0xFF})
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-incomplete-two-byte-opcode", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.LDC_I4_1, clr.LDC_I4_1, clr.PREFIX_FE})
    sim, _ = clr.step(sim)
    sim, _ = clr.step(sim)
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-unknown-0xfe-subopcode", function()
    local sim = clr.new()
    sim = clr.load(sim, {
        clr.LDC_I4_1,
        clr.LDC_I4_1,
        clr.PREFIX_FE, 0xFF
    })
    sim, _ = clr.step(sim)
    sim, _ = clr.step(sim)
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-uninitialized-local-ldloc-0", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.LDLOC_0, clr.RET})
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

suite:add("errors/raises-on-uninitialized-local-ldloc-s", function()
    local sim = clr.new()
    sim = clr.load(sim, {clr.LDLOC_S, 5, clr.RET})
    expect(function() clr.step(sim) end).to_throw()
    return Verdict.pass()
end)

-- ============================================================================
-- Integration tests
-- ============================================================================

suite:add("integration/x-equals-1-plus-2", function()
    local code = clr.assemble({
        { clr.LDC_I4_1 },
        { clr.LDC_I4_2 },
        { clr.ADD },
        { clr.STLOC_0 },
        { clr.RET },
    })
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, traces = clr.run(sim)
    expect(final.halted).to_be(true)
    expect(final.locals[1]).to_be(3)
    expect(#traces).to_be(5)
    return Verdict.pass()
end)

suite:add("integration/max-5-8-equals-8", function()
    local code = {
        0x1B,           -- ldc.i4.5
        0x0A,           -- stloc.0
        0x1E,           -- ldc.i4.8
        0x0B,           -- stloc.1
        0x06,           -- ldloc.0 (a)
        0x07,           -- ldloc.1 (b)
        0xFE, 0x02,     -- cgt
        0x2C, 3,        -- brfalse.s +3
        0x06,           -- ldloc.0 (return a)
        0x2B, 1,        -- br.s +1
        0x07,           -- ldloc.1 (return b)
        0x2A,           -- ret
    }
    local sim = clr.new()
    sim = clr.load(sim, code)
    local final, _ = clr.run(sim)
    expect(final.stack[1]).to_be(8)
    return Verdict.pass()
end)

-- ============================================================================
-- assemble helper
-- ============================================================================

suite:add("assemble/flattens-nested-byte-arrays", function()
    local result = clr.assemble({
        {0x10, 0x20},
        {0x30},
        {0x40, 0x50},
    })
    expect(result).to_equal({0x10, 0x20, 0x30, 0x40, 0x50})
    return Verdict.pass()
end)

os.exit(Harness.run_main(suite), true)
