-- Tests for gpu_core
-- ===================
--
-- Comprehensive test suite for the GPU core package using
-- coding_adventures.test_bootstrap.
--
-- Test coverage:
--   - Module loads and exposes the public API
--   - FPRegisterFile: read, write, reset, bounds checking
--   - LocalMemory: load, store, reset, bounds checking
--   - GenericISA: all opcodes (FADD/FSUB/FMUL/FFMA/FNEG/FABS/LOAD/STORE/MOV/LIMM)
--   - GenericISA: control flow (BEQ/BLT/BNE/JMP/NOP/HALT)
--   - GPUCore: load_program, step, run, reset
--   - Complete programs: SAXPY, dot product, loop

package.path = (
    "../src/?.lua;" ..
    "../src/?/init.lua;" ..
    "../../test_bootstrap/src/?.lua;" ..
    "../../test_bootstrap/src/?/init.lua;" ..
    package.path
)

local gpu_core = require("coding_adventures.gpu_core")
local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function()
    fn()
    return Verdict.pass()
  end)
end

local function expect_near(expected, actual, tol)
  expect(type(actual) == "number" and math.abs(actual - expected) <= tol).to_be(true)
end

local function fresh_isa()
  return gpu_core.GenericISA.new(), gpu_core.FPRegisterFile.new(8), gpu_core.LocalMemory.new(64)
end

-- ============================================================================
-- Module API
-- ============================================================================

test("module/loads-successfully", function()
  expect(gpu_core).is_not.to_be_nil()
end)

test("module/exposes-GPUCore", function()
  expect(gpu_core.GPUCore).is_not.to_be_nil()
end)

test("module/exposes-GenericISA", function()
  expect(gpu_core.GenericISA).is_not.to_be_nil()
end)

test("module/exposes-FPRegisterFile", function()
  expect(gpu_core.FPRegisterFile).is_not.to_be_nil()
end)

test("module/exposes-LocalMemory", function()
  expect(gpu_core.LocalMemory).is_not.to_be_nil()
end)

test("module/exposes-instruction-constructors", function()
  expect(type(gpu_core.fadd)).to_be("function")
  expect(type(gpu_core.fsub)).to_be("function")
  expect(type(gpu_core.fmul)).to_be("function")
  expect(type(gpu_core.ffma)).to_be("function")
  expect(type(gpu_core.fneg)).to_be("function")
  expect(type(gpu_core.fabs)).to_be("function")
  expect(type(gpu_core.load)).to_be("function")
  expect(type(gpu_core.store)).to_be("function")
  expect(type(gpu_core.mov)).to_be("function")
  expect(type(gpu_core.limm)).to_be("function")
  expect(type(gpu_core.beq)).to_be("function")
  expect(type(gpu_core.blt)).to_be("function")
  expect(type(gpu_core.bne)).to_be("function")
  expect(type(gpu_core.jmp)).to_be("function")
  expect(type(gpu_core.nop)).to_be("function")
  expect(type(gpu_core.halt)).to_be("function")
end)

-- ============================================================================
-- Instruction constructors
-- ============================================================================

test("instructions/fadd-sets-opcode-and-registers", function()
  local i = gpu_core.fadd(1, 2, 3)
  expect(i.opcode).to_be("FADD")
  expect(i.rd).to_be(1)
  expect(i.rs1).to_be(2)
  expect(i.rs2).to_be(3)
end)

test("instructions/ffma-sets-rs3", function()
  local i = gpu_core.ffma(0, 1, 2, 3)
  expect(i.opcode).to_be("FFMA")
  expect(i.rd).to_be(0)
  expect(i.rs1).to_be(1)
  expect(i.rs2).to_be(2)
  expect(i.rs3).to_be(3)
end)

test("instructions/limm-stores-immediate", function()
  local i = gpu_core.limm(5, 3.14)
  expect(i.opcode).to_be("LIMM")
  expect(i.rd).to_be(5)
  expect_near(3.14, i.immediate, 1e-6)
end)

test("instructions/halt-opcode", function()
  local i = gpu_core.halt()
  expect(i.opcode).to_be("HALT")
end)

test("instructions/beq-stores-offset", function()
  local i = gpu_core.beq(0, 1, -3)
  expect(i.opcode).to_be("BEQ")
  expect(i.immediate).to_be(-3)
end)

test("instructions/jmp-stores-target", function()
  local i = gpu_core.jmp(7)
  expect(i.opcode).to_be("JMP")
  expect(i.immediate).to_be(7)
end)

-- ============================================================================
-- FPRegisterFile
-- ============================================================================

test("rf/initializes-with-zeros", function()
  local rf = gpu_core.FPRegisterFile.new(8)
  for i = 0, 7 do
    expect(rf:read(i)).to_be(0.0)
  end
end)

test("rf/reads-and-writes", function()
  local rf = gpu_core.FPRegisterFile.new(4)
  rf:write(2, 3.14)
  expect_near(3.14, rf:read(2), 1e-6)
end)

test("rf/write-isolation", function()
  local rf = gpu_core.FPRegisterFile.new(4)
  rf:write(1, 99.0)
  expect(rf:read(0)).to_be(0.0)
  expect(rf:read(2)).to_be(0.0)
  expect(rf:read(3)).to_be(0.0)
end)

test("rf/reset-clears-all", function()
  local rf = gpu_core.FPRegisterFile.new(4)
  rf:write(0, 1.0)
  rf:write(3, -5.0)
  rf:reset()
  for i = 0, 3 do
    expect(rf:read(i)).to_be(0.0)
  end
end)

test("rf/reports-size", function()
  local rf = gpu_core.FPRegisterFile.new(16)
  expect(rf:size()).to_be(16)
end)

test("rf/raises-on-oob-read", function()
  local rf = gpu_core.FPRegisterFile.new(4)
  expect(function() rf:read(4) end).to_throw()
  expect(function() rf:read(-1) end).to_throw()
end)

test("rf/raises-on-oob-write", function()
  local rf = gpu_core.FPRegisterFile.new(4)
  expect(function() rf:write(4, 1.0) end).to_throw()
end)

test("rf/defaults-to-32", function()
  local rf = gpu_core.FPRegisterFile.new()
  expect(rf:size()).to_be(32)
end)

-- ============================================================================
-- LocalMemory
-- ============================================================================

test("mem/unwritten-returns-zero", function()
  local mem = gpu_core.LocalMemory.new(16)
  expect(mem:load(0)).to_be(0.0)
  expect(mem:load(15)).to_be(0.0)
end)

test("mem/stores-and-loads", function()
  local mem = gpu_core.LocalMemory.new(16)
  mem:store(5, 2.718)
  expect_near(2.718, mem:load(5), 1e-6)
end)

test("mem/reset-clears", function()
  local mem = gpu_core.LocalMemory.new(8)
  mem:store(3, 42.0)
  mem:reset()
  expect(mem:load(3)).to_be(0.0)
end)

test("mem/raises-on-oob-load", function()
  local mem = gpu_core.LocalMemory.new(8)
  expect(function() mem:load(8) end).to_throw()
  expect(function() mem:load(-1) end).to_throw()
end)

test("mem/raises-on-oob-store", function()
  local mem = gpu_core.LocalMemory.new(8)
  expect(function() mem:store(8, 1.0) end).to_throw()
end)

-- ============================================================================
-- GenericISA — arithmetic
-- ============================================================================

test("isa-arith/fadd", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 3.0)
  rf:write(2, 4.0)
  isa:execute(gpu_core.fadd(0, 1, 2), rf, mem)
  expect_near(7.0, rf:read(0), 1e-6)
end)

test("isa-arith/fsub", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 10.0)
  rf:write(2, 3.0)
  isa:execute(gpu_core.fsub(0, 1, 2), rf, mem)
  expect_near(7.0, rf:read(0), 1e-6)
end)

test("isa-arith/fmul", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 3.0)
  rf:write(2, 5.0)
  isa:execute(gpu_core.fmul(0, 1, 2), rf, mem)
  expect_near(15.0, rf:read(0), 1e-6)
end)

test("isa-arith/ffma", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 2.0)
  rf:write(1, 3.0)
  rf:write(2, 1.0)
  isa:execute(gpu_core.ffma(3, 0, 1, 2), rf, mem)
  expect_near(7.0, rf:read(3), 1e-6)
end)

test("isa-arith/fneg-positive", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 5.0)
  isa:execute(gpu_core.fneg(0, 1), rf, mem)
  expect_near(-5.0, rf:read(0), 1e-6)
end)

test("isa-arith/fneg-negative", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, -3.0)
  isa:execute(gpu_core.fneg(0, 1), rf, mem)
  expect_near(3.0, rf:read(0), 1e-6)
end)

test("isa-arith/fabs-negative", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, -7.5)
  isa:execute(gpu_core.fabs(0, 1), rf, mem)
  expect_near(7.5, rf:read(0), 1e-6)
end)

test("isa-arith/fabs-positive", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 4.2)
  isa:execute(gpu_core.fabs(0, 1), rf, mem)
  expect_near(4.2, rf:read(0), 1e-6)
end)

test("isa-arith/mov", function()
  local isa, rf, mem = fresh_isa()
  rf:write(2, 9.9)
  isa:execute(gpu_core.mov(0, 2), rf, mem)
  expect_near(9.9, rf:read(0), 1e-6)
end)

test("isa-arith/limm", function()
  local isa, rf, mem = fresh_isa()
  isa:execute(gpu_core.limm(3, 3.14159), rf, mem)
  expect_near(3.14159, rf:read(3), 1e-5)
end)

-- ============================================================================
-- GenericISA — memory
-- ============================================================================

test("isa-mem/store", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 0.0)
  rf:write(1, 42.0)
  isa:execute(gpu_core.store(0, 1, 5), rf, mem)
  expect_near(42.0, mem:load(5), 1e-6)
end)

test("isa-mem/load", function()
  local isa, rf, mem = fresh_isa()
  mem:store(10, 3.14)
  rf:write(1, 5.0)
  isa:execute(gpu_core.load(0, 1, 5), rf, mem)
  expect_near(3.14, rf:read(0), 1e-5)
end)

test("isa-mem/load-unwritten-zero", function()
  local isa, rf, mem = fresh_isa()
  rf:write(1, 0.0)
  isa:execute(gpu_core.load(0, 1, 20), rf, mem)
  expect(rf:read(0)).to_be(0.0)
end)

test("isa-mem/store-then-load-roundtrip", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 0.0)
  rf:write(1, 7.77)
  isa:execute(gpu_core.store(0, 1, 3), rf, mem)
  rf:write(2, 0.0)
  isa:execute(gpu_core.load(2, 0, 3), rf, mem)
  expect_near(7.77, rf:read(2), 1e-5)
end)

-- ============================================================================
-- GenericISA — control flow
-- ============================================================================

test("isa-cf/beq-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 5.0)
  rf:write(1, 5.0)
  local r = isa:execute(gpu_core.beq(0, 1, 3), rf, mem)
  expect(r.next_pc_offset).to_be(3)
end)

test("isa-cf/beq-not-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 5.0)
  rf:write(1, 6.0)
  local r = isa:execute(gpu_core.beq(0, 1, 3), rf, mem)
  expect(r.next_pc_offset).to_be(0)
end)

test("isa-cf/blt-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 2.0)
  rf:write(1, 5.0)
  local r = isa:execute(gpu_core.blt(0, 1, -2), rf, mem)
  expect(r.next_pc_offset).to_be(-2)
end)

test("isa-cf/blt-not-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 5.0)
  rf:write(1, 3.0)
  local r = isa:execute(gpu_core.blt(0, 1, -2), rf, mem)
  expect(r.next_pc_offset).to_be(0)
end)

test("isa-cf/bne-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 1.0)
  rf:write(1, 2.0)
  local r = isa:execute(gpu_core.bne(0, 1, 4), rf, mem)
  expect(r.next_pc_offset).to_be(4)
end)

test("isa-cf/bne-not-taken", function()
  local isa, rf, mem = fresh_isa()
  rf:write(0, 3.0)
  rf:write(1, 3.0)
  local r = isa:execute(gpu_core.bne(0, 1, 4), rf, mem)
  expect(r.next_pc_offset).to_be(0)
end)

test("isa-cf/jmp-stores-target", function()
  local isa, rf, mem = fresh_isa()
  local r = isa:execute(gpu_core.jmp(10), rf, mem)
  expect(r.jmp_target).to_be(10)
end)

test("isa-cf/nop-not-halted", function()
  local isa, rf, mem = fresh_isa()
  local r = isa:execute(gpu_core.nop(), rf, mem)
  expect(r.halted).to_be(false)
  expect(r.next_pc_offset).to_be(0)
end)

test("isa-cf/halt-sets-flag", function()
  local isa, rf, mem = fresh_isa()
  local r = isa:execute(gpu_core.halt(), rf, mem)
  expect(r.halted).to_be(true)
end)

test("isa-cf/unknown-opcode-raises", function()
  local isa, rf, mem = fresh_isa()
  expect(function()
    isa:execute({opcode="BOGUS", rd=0, rs1=0, rs2=0, rs3=0, immediate=0}, rf, mem)
  end).to_throw()
end)

-- ============================================================================
-- GPUCore — basic operation
-- ============================================================================

test("core/creates-with-defaults", function()
  local core = gpu_core.GPUCore.new()
  expect(core.halted).to_be(false)
  expect(core.pc).to_be(0)
  expect(core.cycle).to_be(0)
end)

test("core/load-program-resets-state", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.halt() })
  expect(core.pc).to_be(0)
  expect(core.halted).to_be(false)
end)

test("core/step-returns-trace-table", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.limm(0, 1.0), gpu_core.halt() })
  local t = core:step()
  expect(type(t)).to_be("table")
  expect(t.cycle).to_be(0)
  expect(t.pc).to_be(0)
  expect(type(t.registers_changed)).to_be("table")
  expect(type(t.memory_changed)).to_be("table")
  expect(type(t.halted)).to_be("boolean")
end)

test("core/limm-then-halt", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.limm(0, 42.0), gpu_core.halt() })
  core:step()
  core:step()
  expect_near(42.0, core.registers:read(0), 1e-6)
  expect(core.halted).to_be(true)
end)

test("core/run-returns-traces", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.nop(), gpu_core.halt() })
  local traces = core:run()
  expect(#traces).to_be(2)
  expect(traces[2].halted).to_be(true)
end)

test("core/run-stops-at-halt", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.halt(), gpu_core.nop() })
  local traces = core:run()
  expect(#traces).to_be(1)
end)

test("core/step-empty-program-halts", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({})
  local t = core:step()
  expect(t.halted).to_be(true)
end)

test("core/reset-clears-registers-and-pc", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.limm(0, 5.0), gpu_core.halt() })
  core:run()
  core:reset()
  expect(core.registers:read(0)).to_be(0.0)
  expect(core.pc).to_be(0)
  expect(core.halted).to_be(false)
  expect(core.cycle).to_be(0)
end)

test("core/step-after-halted", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.halt() })
  core:step()
  local t = core:step()
  expect(t.halted).to_be(true)
end)

-- ============================================================================
-- GPUCore — complete programs
-- ============================================================================

test("programs/saxpy-2-3-1", function()
  local core = gpu_core.GPUCore.new()
  core:load_program(gpu_core.SAXPY_PROGRAM(2.0, 3.0, 1.0))
  core:run()
  expect_near(7.0, core.registers:read(3), 1e-6)
end)

test("programs/saxpy-1.5-4-0.5", function()
  local core = gpu_core.GPUCore.new()
  core:load_program(gpu_core.SAXPY_PROGRAM(1.5, 4.0, 0.5))
  core:run()
  expect_near(6.5, core.registers:read(3), 1e-6)
end)

test("programs/dot-product", function()
  local core = gpu_core.GPUCore.new()
  core:load_program(gpu_core.DOT_PRODUCT_PROGRAM)
  core:run()
  expect_near(32.0, core.registers:read(6), 1e-6)
end)

test("programs/loop-sum-1-to-4", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.limm(0, 0.0),
    gpu_core.limm(1, 1.0),
    gpu_core.limm(2, 1.0),
    gpu_core.limm(3, 5.0),
    gpu_core.fadd(0, 0, 1),
    gpu_core.fadd(1, 1, 2),
    gpu_core.blt(1, 3, -2),
    gpu_core.halt(),
  })
  core:run()
  expect_near(10.0, core.registers:read(0), 1e-6)
end)

test("programs/fabs", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.limm(0, -3.14),
    gpu_core.fabs(1, 0),
    gpu_core.halt(),
  })
  core:run()
  expect_near(3.14, core.registers:read(1), 1e-5)
end)

test("programs/jmp-skips-instructions", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.jmp(2),
    gpu_core.limm(0, 99.0),
    gpu_core.limm(1, 7.0),
    gpu_core.halt(),
  })
  core:run()
  expect_near(0.0, core.registers:read(0), 1e-6)
  expect_near(7.0, core.registers:read(1), 1e-6)
end)

test("programs/memory-store-load-roundtrip", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.limm(0, 0.0),
    gpu_core.limm(1, 3.14),
    gpu_core.store(0, 1, 10),
    gpu_core.load(2, 0, 10),
    gpu_core.halt(),
  })
  core:run()
  expect_near(3.14, core.registers:read(2), 1e-5)
end)

test("programs/beq-branches-on-equality", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.limm(0, 5.0),
    gpu_core.limm(1, 5.0),
    gpu_core.beq(0, 1, 2),
    gpu_core.limm(2, 99.0),
    gpu_core.halt(),
  })
  core:run()
  expect_near(0.0, core.registers:read(2), 1e-6)
end)

test("programs/max-steps-limits-execution", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.jmp(0) })
  local traces = core:run(5)
  expect(#traces).to_be(5)
  expect(traces[5].halted).to_be(false)
end)

-- ============================================================================
-- Trace content
-- ============================================================================

test("trace/includes-cycle-counter", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.limm(0, 1.0), gpu_core.halt() })
  local t1 = core:step()
  local t2 = core:step()
  expect(t1.cycle).to_be(0)
  expect(t2.cycle).to_be(1)
end)

test("trace/limm-records-register-change", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.limm(2, 5.0), gpu_core.halt() })
  local t = core:step()
  expect_near(5.0, t.registers_changed[2], 1e-6)
end)

test("trace/store-records-memory-change", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({
    gpu_core.limm(0, 0.0),
    gpu_core.limm(1, 7.0),
    gpu_core.store(0, 1, 4),
    gpu_core.halt(),
  })
  core:step()
  core:step()
  local t = core:step()
  expect_near(7.0, t.memory_changed[4], 1e-6)
end)

test("trace/description-is-string", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.nop(), gpu_core.halt() })
  local t = core:step()
  expect(type(t.description)).to_be("string")
end)

test("trace/next-pc-advances", function()
  local core = gpu_core.GPUCore.new()
  core:load_program({ gpu_core.nop(), gpu_core.nop(), gpu_core.halt() })
  local t1 = core:step()
  expect(t1.next_pc).to_be(1)
  local t2 = core:step()
  expect(t2.next_pc).to_be(2)
end)

os.exit(Harness.run_main(suite), true)
