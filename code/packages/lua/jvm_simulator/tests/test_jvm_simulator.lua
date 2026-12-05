-- Tests for coding_adventures.jvm_simulator
-- ==========================================
-- Comprehensive test_bootstrap tests targeting 95%+ coverage.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local jvm = require("coding_adventures.jvm_simulator")
local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, Expect = tb.Harness, tb.Verdict, tb.Expect
local expect = Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
    suite:add(id, function(ctx)
        fn(ctx)
        return Verdict.pass()
    end)
end

-- ============================================================================
-- Helpers
-- ============================================================================

local function run_program(parts, opts)
    local bytecode = jvm.assemble(parts)
    local sim = jvm.new()
    sim = jvm.load(sim, bytecode, opts)
    return jvm.run(sim)
end

-- ============================================================================
-- Module basics
-- ============================================================================

test("module/has-version", function()
    expect(jvm.VERSION).to_be("0.1.0")
end)

test("module/exports-opcode-constants", function()
    expect(jvm.ICONST_0).to_be(0x03)
    expect(jvm.ICONST_5).to_be(0x08)
    expect(jvm.BIPUSH).to_be(0x10)
    expect(jvm.SIPUSH).to_be(0x11)
    expect(jvm.LDC).to_be(0x12)
    expect(jvm.IADD).to_be(0x60)
    expect(jvm.ISUB).to_be(0x64)
    expect(jvm.IMUL).to_be(0x68)
    expect(jvm.IDIV).to_be(0x6C)
    expect(jvm.IRETURN).to_be(0xAC)
    expect(jvm.RETURN).to_be(0xB1)
end)

-- ============================================================================
-- new() and load()
-- ============================================================================

test("new-and-load/new-returns-empty-simulator", function()
    local sim = jvm.new()
    expect(#sim.stack).to_be(0)
    expect(sim.pc).to_be(0)
    expect(sim.halted).to_be(false)
    expect(sim.return_value).to_be_nil()
end)

test("new-and-load/load-resets-to-clean-state", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.RETURN})
    expect(sim.pc).to_be(0)
    expect(sim.halted).to_be(false)
    expect(sim.return_value).to_be_nil()
end)

test("new-and-load/load-initializes-locals-count", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.RETURN}, {num_locals = 6})
    expect(#sim.locals).to_be(6)
end)

test("new-and-load/load-accepts-constants-array", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.RETURN}, {constants = {42, 99}})
    expect(sim.constants[1]).to_be(42)
    expect(sim.constants[2]).to_be(99)
end)

-- ============================================================================
-- iconst_0 through iconst_5
-- ============================================================================

for n = 0, 5 do
    test(string.format("iconst/iconst-%d-pushes-%d", n, n), function()
        local sim, _ = run_program({ {jvm.ICONST_0 + n, jvm.RETURN} })
        expect(sim.stack[1]).to_be(n)
    end)
end

-- ============================================================================
-- bipush
-- ============================================================================

test("bipush/pushes-positive-42", function()
    local sim, _ = run_program({ {jvm.BIPUSH, 42, jvm.RETURN} })
    expect(sim.stack[1]).to_be(42)
end)

test("bipush/pushes-negative-10-from-unsigned-246", function()
    local sim, _ = run_program({ {jvm.BIPUSH, 246, jvm.RETURN} })
    expect(sim.stack[1]).to_be(-10)
end)

test("bipush/pushes-negative-1-from-255", function()
    local sim, _ = run_program({ {jvm.BIPUSH, 255, jvm.RETURN} })
    expect(sim.stack[1]).to_be(-1)
end)

-- ============================================================================
-- sipush
-- ============================================================================

test("sipush/pushes-2-byte-1000", function()
    local sim, _ = run_program({ {jvm.SIPUSH, 0x03, 0xE8, jvm.RETURN} })
    expect(sim.stack[1]).to_be(1000)
end)

test("sipush/pushes-negative-2-byte-minus-1", function()
    local sim, _ = run_program({ {jvm.SIPUSH, 0xFF, 0xFF, jvm.RETURN} })
    expect(sim.stack[1]).to_be(-1)
end)

-- ============================================================================
-- ldc (constant pool)
-- ============================================================================

test("ldc/loads-constant-at-index-0", function()
    local sim, _ = run_program(
        { {jvm.LDC, 0, jvm.RETURN} },
        {constants = {77}}
    )
    expect(sim.stack[1]).to_be(77)
end)

test("ldc/loads-constant-at-index-1", function()
    local sim, _ = run_program(
        { {jvm.LDC, 1, jvm.RETURN} },
        {constants = {10, 20, 30}}
    )
    expect(sim.stack[1]).to_be(20)
end)

test("ldc/raises-on-out-of-range-index", function()
    local bytecode = {jvm.LDC, 5, jvm.RETURN}
    local sim = jvm.new()
    sim = jvm.load(sim, bytecode, {constants = {1, 2, 3}})
    expect(function() jvm.step(sim) end).to_throw()
end)

test("ldc/raises-on-non-numeric-constant", function()
    local bytecode = {jvm.LDC, 0, jvm.RETURN}
    local sim = jvm.new()
    sim = jvm.load(sim, bytecode, {constants = {"not a number"}})
    expect(function() jvm.step(sim) end).to_throw()
end)

-- ============================================================================
-- iload / istore
-- ============================================================================

for slot = 0, 3 do
    test(string.format("locals/istore-%d-iload-%d-roundtrip", slot, slot), function()
        local code = jvm.assemble({
            jvm.encode_iconst(slot + 7),
            jvm.encode_istore(slot),
            jvm.encode_iload(slot),
            { jvm.RETURN },
        })
        local sim = jvm.new()
        sim = jvm.load(sim, code)
        local final, _ = jvm.run(sim)
        expect(final.stack[1]).to_be(slot + 7)
        expect(final.locals[slot + 1]).to_be(slot + 7)
    end)
end

test("locals/istore-and-iload-slot-5", function()
    local code = jvm.assemble({
        jvm.encode_iconst(55),
        { jvm.ISTORE, 5 },
        { jvm.ILOAD, 5 },
        { jvm.RETURN },
    })
    local sim = jvm.new()
    sim = jvm.load(sim, code, {num_locals = 16})
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(55)
    expect(final.locals[6]).to_be(55)
end)

-- ============================================================================
-- Arithmetic
-- ============================================================================

test("iadd/1-plus-2-equals-3", function()
    local sim, _ = run_program({
        jvm.encode_iconst(1),
        jvm.encode_iconst(2),
        { jvm.IADD },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(3)
end)

test("iadd/wraps-at-int32-boundary", function()
    local sim, _ = run_program({
        { jvm.BIPUSH, 100 },
        { jvm.BIPUSH, 100 },
        { jvm.IADD },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(200)
end)

test("isub/10-minus-3-equals-7", function()
    local sim, _ = run_program({
        jvm.encode_iconst(10),
        jvm.encode_iconst(3),
        { jvm.ISUB },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(7)
end)

test("imul/4-times-5-equals-20", function()
    local sim, _ = run_program({
        jvm.encode_iconst(4),
        jvm.encode_iconst(5),
        { jvm.IMUL },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(20)
end)

test("idiv/10-div-2-equals-5", function()
    local sim, _ = run_program({
        { jvm.BIPUSH, 10 },
        jvm.encode_iconst(2),
        { jvm.IDIV },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(5)
end)

test("idiv/7-div-2-truncates-toward-zero", function()
    local sim, _ = run_program({
        { jvm.BIPUSH, 7 },
        jvm.encode_iconst(2),
        { jvm.IDIV },
        { jvm.RETURN },
    })
    expect(sim.stack[1]).to_be(3)
end)

test("idiv/raises-on-division-by-zero", function()
    local bytecode = jvm.assemble({
        jvm.encode_iconst(5),
        jvm.encode_iconst(0),
        { jvm.IDIV },
        { jvm.RETURN },
    })
    local sim = jvm.new()
    sim = jvm.load(sim, bytecode)
    sim, _ = jvm.step(sim)
    sim, _ = jvm.step(sim)
    expect(function() jvm.step(sim) end).to_throw()
end)

-- ============================================================================
-- goto
-- ============================================================================

test("goto/jumps-over-instructions", function()
    local full_code = {
        jvm.ICONST_1,
        jvm.GOTO, 0x00, 0x04,
        jvm.ICONST_2,
        jvm.ICONST_3,
        jvm.RETURN,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, full_code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(1)
    expect(final.stack[2]).to_be(3)
end)

-- ============================================================================
-- if_icmpeq
-- ============================================================================

test("if-icmpeq/branches-when-equal", function()
    local code = {
        jvm.ICONST_5,
        jvm.ICONST_5,
        jvm.IF_ICMPEQ, 0x00, 0x04,
        jvm.ICONST_1,
        jvm.ICONST_2,
        jvm.RETURN,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(2)
    expect(final.stack[2]).to_be_nil()
end)

test("if-icmpeq/falls-through-when-not-equal", function()
    local code = {
        jvm.ICONST_3,
        jvm.ICONST_5,
        jvm.IF_ICMPEQ, 0x00, 0x04,
        jvm.ICONST_1,
        jvm.ICONST_2,
        jvm.RETURN,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(1)
    expect(final.stack[2]).to_be(2)
end)

-- ============================================================================
-- if_icmpgt
-- ============================================================================

test("if-icmpgt/branches-when-greater", function()
    local code = {
        jvm.ICONST_5,
        jvm.ICONST_3,
        jvm.IF_ICMPGT, 0x00, 0x04,
        jvm.ICONST_1,
        jvm.ICONST_2,
        jvm.RETURN,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(2)
    expect(final.stack[2]).to_be_nil()
end)

test("if-icmpgt/falls-through-when-less-or-equal", function()
    local code = {
        jvm.ICONST_2,
        jvm.ICONST_5,
        jvm.IF_ICMPGT, 0x00, 0x04,
        jvm.ICONST_1,
        jvm.ICONST_2,
        jvm.RETURN,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(1)
    expect(final.stack[2]).to_be(2)
end)

-- ============================================================================
-- ireturn
-- ============================================================================

test("ireturn/halts-and-stores-return-value", function()
    local sim, _ = run_program({
        jvm.encode_iconst(42),
        { jvm.IRETURN },
    })
    expect(sim.halted).to_be(true)
    expect(sim.return_value).to_be(42)
end)

-- ============================================================================
-- return (void)
-- ============================================================================

test("return/halts-without-return-value", function()
    local sim, _ = run_program({ {jvm.RETURN} })
    expect(sim.halted).to_be(true)
    expect(sim.return_value).to_be_nil()
end)

-- ============================================================================
-- Error conditions
-- ============================================================================

test("errors/step-after-halt", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.RETURN})
    sim, _ = jvm.step(sim)
    expect(function() jvm.step(sim) end).to_throw()
end)

test("errors/pc-past-end-of-bytecode", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {})
    expect(function() jvm.step(sim) end).to_throw()
end)

test("errors/unknown-opcode", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {0xFF})
    expect(function() jvm.step(sim) end).to_throw()
end)

test("errors/stack-underflow-iadd", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.IADD, jvm.RETURN})
    expect(function() jvm.step(sim) end).to_throw()
end)

test("errors/uninitialized-local-iload-0", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.ILOAD_0, jvm.RETURN})
    expect(function() jvm.step(sim) end).to_throw()
end)

test("errors/uninitialized-local-iload-operand", function()
    local sim = jvm.new()
    sim = jvm.load(sim, {jvm.ILOAD, 4, jvm.RETURN})
    expect(function() jvm.step(sim) end).to_throw()
end)

-- ============================================================================
-- encode_iconst
-- ============================================================================

test("encode-iconst/0-to-5-one-byte", function()
    for n = 0, 5 do
        local bytes = jvm.encode_iconst(n)
        expect(#bytes).to_be(1)
        expect(bytes[1]).to_be(jvm.ICONST_0 + n)
    end
end)

test("encode-iconst/6-uses-bipush", function()
    local bytes = jvm.encode_iconst(6)
    expect(#bytes).to_be(2)
    expect(bytes[1]).to_be(jvm.BIPUSH)
    expect(bytes[2]).to_be(6)
end)

test("encode-iconst/minus-1-uses-bipush", function()
    local bytes = jvm.encode_iconst(-1)
    expect(#bytes).to_be(2)
    expect(bytes[1]).to_be(jvm.BIPUSH)
    expect(bytes[2]).to_be(255)
end)

test("encode-iconst/values-above-127-throw", function()
    expect(function() jvm.encode_iconst(200) end).to_throw()
end)

-- ============================================================================
-- Integration: x = 1 + 2 (canonical JVM example)
-- ============================================================================

test("integration/x-equals-1-plus-2", function()
    local code = jvm.assemble({
        jvm.encode_iconst(1),
        jvm.encode_iconst(2),
        { jvm.IADD },
        jvm.encode_istore(0),
        { jvm.RETURN },
    })
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, traces = jvm.run(sim)
    expect(final.halted).to_be(true)
    expect(final.locals[1]).to_be(3)
    expect(#traces).to_be(5)
end)

-- ============================================================================
-- Integration: counter loop (x = 0; while x < 3: x++)
-- ============================================================================

test("integration/count-to-3", function()
    local code = {
        0x03,
        0x3B,
        0x1A,
        0x10, 3,
        0x9F, 0x00, 10,
        0x1A,
        0x04,
        0x60,
        0x3B,
        0xA7, 0xFF, 246,
        0x1A,
        0xB1,
    }
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, _ = jvm.run(sim)
    expect(final.stack[1]).to_be(3)
end)

-- ============================================================================
-- run() options
-- ============================================================================

test("run/stops-at-max-steps", function()
    local code = {jvm.GOTO, 0x00, 0x00}
    local sim = jvm.new()
    sim = jvm.load(sim, code)
    local final, traces = jvm.run(sim, {max_steps = 5})
    expect(#traces).to_be(5)
    expect(final.halted).to_be(false)
end)

test("run/returns-traces-for-every-step", function()
    local _, traces = run_program({
        jvm.encode_iconst(3),
        jvm.encode_iconst(4),
        { jvm.IADD },
        { jvm.IRETURN },
    })
    expect(#traces).to_be(4)
end)

-- ============================================================================
-- assemble helper
-- ============================================================================

test("assemble/flattens-nested-arrays", function()
    local result = jvm.assemble({
        {0x03, 0x04},
        {0x60},
        {0xB1},
    })
    expect(result).to_equal({0x03, 0x04, 0x60, 0xB1})
end)

os.exit(Harness.run_main(suite), true)
