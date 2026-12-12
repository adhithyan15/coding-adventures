-- test_hazard_detection.lua — Tests for pipeline hazard detection
--
-- These tests verify that the hazard detectors correctly identify and
-- classify hazards in a pipelined CPU:
--
--   1. DataHazardDetector       — RAW hazards, forwarding, load-use stalls
--   2. ControlHazardDetector    — branch mispredictions, flushes
--   3. StructuralHazardDetector — resource conflicts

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

local hazard_mod               = require("coding_adventures.hazard_detection")
local PipelineSlot             = hazard_mod.PipelineSlot
local HazardResult             = hazard_mod.HazardResult
local DataHazardDetector       = hazard_mod.DataHazardDetector
local ControlHazardDetector    = hazard_mod.ControlHazardDetector
local StructuralHazardDetector = hazard_mod.StructuralHazardDetector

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

-- ========================================================================
-- PipelineSlot tests
-- ========================================================================

test("PipelineSlot/new_defaults", function()
    local s = PipelineSlot.new()
    expect(s.valid).to_be(true)
    expect(s.pc).to_be(0)
    expect(s.dest_reg).to_be(-1)
    expect(s.mem_read).to_be(false)
    expect(s.is_branch).to_be(false)
end)

test("PipelineSlot/empty_invalid", function()
    local s = PipelineSlot.empty()
    expect(s.valid).to_be(false)
end)

test("PipelineSlot/custom_fields", function()
    local s = PipelineSlot.new({
        valid       = true,
        pc          = 0x100,
        dest_reg    = 3,
        dest_value  = 42,
        source_regs = { 1, 2 },
        mem_read    = true,
    })
    expect(s.pc).to_be(0x100)
    expect(s.dest_reg).to_be(3)
    expect(s.dest_value).to_be(42)
    expect(s.source_regs).to_equal({ 1, 2 })
    expect(s.mem_read).to_be(true)
end)

-- ========================================================================
-- HazardResult tests
-- ========================================================================

test("HazardResult/default_action_none", function()
    local r = HazardResult.new()
    expect(r.action).to_be("none")
    expect(r.stall_cycles).to_be(0)
    expect(r.forwarded_value).to_be(0)
    expect(r.forwarded_from).to_be("")
end)

test("HazardResult/custom_fields", function()
    local r = HazardResult.new({
        action          = "forward_ex",
        forwarded_value = 99,
        forwarded_from  = "EX",
        reason          = "test",
    })
    expect(r.action).to_be("forward_ex")
    expect(r.forwarded_value).to_be(99)
    expect(r.forwarded_from).to_be("EX")
end)

-- ========================================================================
-- DataHazardDetector tests
-- ========================================================================

local function make_producer(dest_reg, dest_value, mem_read)
    return PipelineSlot.new({
        valid      = true,
        pc         = 0x10,
        dest_reg   = dest_reg,
        dest_value = dest_value,
        mem_read   = mem_read or false,
    })
end

local function make_consumer(src_regs)
    return PipelineSlot.new({
        valid       = true,
        pc          = 0x14,
        source_regs = src_regs,
    })
end

test("DataHazardDetector/none_when_id_bubble", function()
    local det = DataHazardDetector.new()
    local id  = PipelineSlot.empty()
    local ex  = PipelineSlot.empty()
    local mem = PipelineSlot.empty()
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("none")
end)

test("DataHazardDetector/none_when_no_source_regs", function()
    local det = DataHazardDetector.new()
    local id  = PipelineSlot.new({ valid = true, source_regs = {} })
    local ex  = make_producer(1, 100, false)
    local mem = PipelineSlot.empty()
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("none")
end)

test("DataHazardDetector/none_when_no_pending_writes", function()
    local det = DataHazardDetector.new()
    local id  = make_consumer({ 1, 2 })
    local ex  = make_producer(5, 0)   -- writes R5, not R1 or R2
    local mem = make_producer(6, 0)   -- writes R6
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("none")
end)

test("DataHazardDetector/forward_ex_raw_hazard", function()
    local det = DataHazardDetector.new()
    -- ADD R1, R2, R3 is in EX (writing R1)
    -- SUB R4, R1, R5 is in ID (reading R1) → should forward from EX
    local id  = make_consumer({ 1, 5 })
    local ex  = make_producer(1, 42, false)  -- writes R1, value=42
    local mem = PipelineSlot.empty()
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("forward_ex")
    expect(r.forwarded_value).to_be(42)
    expect(r.forwarded_from).to_be("EX")
end)

test("DataHazardDetector/forward_mem_raw_hazard", function()
    local det = DataHazardDetector.new()
    -- R3 is being written in MEM (2 cycles before ID)
    local id  = make_consumer({ 3 })
    local ex  = make_producer(7, 0)   -- writes R7, not R3
    local mem = make_producer(3, 77)  -- writes R3, value=77
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("forward_mem")
    expect(r.forwarded_value).to_be(77)
    expect(r.forwarded_from).to_be("MEM")
end)

test("DataHazardDetector/stall_load_use_hazard", function()
    local det = DataHazardDetector.new()
    -- LDR R1, [R2] is in EX (mem_read=true, writing R1)
    -- ADD R3, R1, R4 is in ID (reading R1)
    -- R1 won't be available until after MEM — can't forward, must stall
    local id  = make_consumer({ 1, 4 })
    local ex  = make_producer(1, 0, true)  -- LDR: mem_read=true
    local mem = PipelineSlot.empty()
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("stall")
    expect(r.stall_cycles).to_be(1)
end)

test("DataHazardDetector/stall_priority_over_forward", function()
    local det = DataHazardDetector.new()
    -- R1 in EX (load-use) and R2 in MEM (normal forward)
    -- load-use stall has higher priority
    local id  = make_consumer({ 1, 2 })
    local ex  = make_producer(1, 0, true)   -- load-use on R1
    local mem = make_producer(2, 55)        -- forward on R2
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("stall")
end)

test("DataHazardDetector/forward_ex_priority_over_forward_mem", function()
    local det = DataHazardDetector.new()
    -- R3 is in both EX (non-load) and MEM
    -- EX wins because it's closer (more recent)
    local id  = make_consumer({ 3 })
    local ex  = make_producer(3, 10, false)
    local mem = make_producer(3, 20)
    local r   = det:detect(id, ex, mem)
    expect(r.action).to_be("forward_ex")
    expect(r.forwarded_value).to_be(10)
end)

test("DataHazardDetector/reason_non_empty", function()
    local det = DataHazardDetector.new()
    local id  = make_consumer({ 1 })
    local ex  = make_producer(1, 5, false)
    local r   = det:detect(id, ex, PipelineSlot.empty())
    expect(#r.reason).to_be_greater_than(0)
end)

-- ========================================================================
-- ControlHazardDetector tests
-- ========================================================================

test("ControlHazardDetector/none_when_ex_empty", function()
    local det = ControlHazardDetector.new()
    local r = det:detect(PipelineSlot.empty())
    expect(r.action).to_be("none")
end)

test("ControlHazardDetector/none_when_not_branch", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid     = true,
        pc        = 0x20,
        is_branch = false,
    })
    local r = det:detect(ex)
    expect(r.action).to_be("none")
end)

test("ControlHazardDetector/none_when_predicted_not_taken", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid                  = true,
        pc                     = 0x20,
        is_branch              = true,
        branch_taken           = false,
        branch_predicted_taken = false,
        branch_target          = 0x80,
    })
    local r = det:detect(ex)
    expect(r.action).to_be("none")
end)

test("ControlHazardDetector/none_when_predicted_taken", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid                  = true,
        pc                     = 0x20,
        is_branch              = true,
        branch_taken           = true,
        branch_predicted_taken = true,
        branch_target          = 0x80,
    })
    local r = det:detect(ex)
    expect(r.action).to_be("none")
end)

test("ControlHazardDetector/flush_predicted_not_taken_actually_taken", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid                  = true,
        pc                     = 0x20,
        is_branch              = true,
        branch_taken           = true,
        branch_predicted_taken = false,  -- predicted not-taken
        branch_target          = 0x80,   -- actual target
    })
    local r = det:detect(ex)
    expect(r.action).to_be("flush")
    expect(r.flush_target).to_be(0x80)  -- redirect to branch target
end)

test("ControlHazardDetector/flush_predicted_taken_actually_not_taken", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid                  = true,
        pc                     = 0x20,
        is_branch              = true,
        branch_taken           = false,
        branch_predicted_taken = true,   -- predicted taken
        branch_target          = 0x80,
    })
    local r = det:detect(ex)
    expect(r.action).to_be("flush")
    -- Redirect to PC + 4 (sequential next)
    expect(r.flush_target).to_be(0x24)
end)

test("ControlHazardDetector/reason_mentions_mispredicted", function()
    local det = ControlHazardDetector.new()
    local ex = PipelineSlot.new({
        valid                  = true,
        pc                     = 0x20,
        is_branch              = true,
        branch_taken           = true,
        branch_predicted_taken = false,
        branch_target          = 0x80,
    })
    local r = det:detect(ex)
    expect(r.reason).to_contain("mispredicted")
end)

-- ========================================================================
-- StructuralHazardDetector tests
-- ========================================================================

test("StructuralHazardDetector/none_with_split_cache", function()
    local det = StructuralHazardDetector.new()
    local mem = PipelineSlot.new({
        valid    = true,
        pc       = 0x10,
        dest_reg = 1,
        mem_read = true,
    })
    local wb = PipelineSlot.empty()
    -- With split cache (default), no structural hazard
    local r = det:detect(mem, wb, true)
    expect(r.action).to_be("none")
end)

test("StructuralHazardDetector/stall_unified_cache_conflict", function()
    local det = StructuralHazardDetector.new()
    local mem = PipelineSlot.new({
        valid    = true,
        pc       = 0x10,
        dest_reg = 1,
        mem_read = true,
    })
    local wb = PipelineSlot.empty()
    -- Unified cache: IF and MEM both need memory
    local r = det:detect(mem, wb, false)  -- false = unified cache
    expect(r.action).to_be("stall")
end)

test("StructuralHazardDetector/none_different_dest_regs", function()
    local det = StructuralHazardDetector.new()
    local mem = PipelineSlot.new({ valid = true, dest_reg = 1 })
    local wb  = PipelineSlot.new({ valid = true, dest_reg = 2 })
    local r   = det:detect(mem, wb, true)
    expect(r.action).to_be("none")
end)

test("StructuralHazardDetector/stall_same_dest_reg_mem_wb", function()
    local det = StructuralHazardDetector.new()
    local mem = PipelineSlot.new({ valid = true, dest_reg = 3 })
    local wb  = PipelineSlot.new({ valid = true, dest_reg = 3 })
    local r   = det:detect(mem, wb, true)
    expect(r.action).to_be("stall")
end)

test("StructuralHazardDetector/none_when_stages_empty", function()
    local det = StructuralHazardDetector.new()
    local r = det:detect(PipelineSlot.empty(), PipelineSlot.empty(), true)
    expect(r.action).to_be("none")
end)

os.exit(Harness.run_main(suite), true)
