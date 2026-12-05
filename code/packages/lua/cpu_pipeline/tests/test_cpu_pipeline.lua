-- test_cpu_pipeline.lua — Tests for the CPU pipeline package
--
-- These tests verify the configurable N-stage instruction pipeline.
-- We test at multiple levels:
--
--   1. Token creation (new, bubble)
--   2. PipelineConfig validation
--   3. Preset configurations (5-stage, 13-stage)
--   4. Pipeline step() — basic advancement
--   5. Stall behavior (bubble insertion, frozen stages)
--   6. Flush behavior (bubble replacement, PC redirect)
--   7. Forwarding signals
--   8. Halt propagation
--   9. Statistics (IPC, CPI, stall counts)
--  10. Trace / snapshot accuracy

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local cpu_pipeline   = require("coding_adventures.cpu_pipeline")
local Pipeline       = cpu_pipeline.Pipeline
local PipelineConfig = cpu_pipeline.PipelineConfig
local PipelineStage  = cpu_pipeline.PipelineStage
local HazardResponse = cpu_pipeline.HazardResponse
local Token          = cpu_pipeline.Token

local tb = require("coding_adventures.test_bootstrap")
local Harness = tb.Harness
local Verdict = tb.Verdict
local expect = tb.Expect.expect

local suite = Harness.Suite.new()

-- ========================================================================
-- Test helpers
-- ========================================================================

-- Build a minimal no-op pipeline over the given config.
-- fetch always returns 0; decode/execute/memory are identity;
-- writeback is a no-op.
local function noop_pipeline(config)
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(config, fetch, decode, execute, memory, writeback)
    expect(result.ok).to_be(true)
    return result.pipeline
end

-- Build a no-op 5-stage pipeline.
local function make_5stage()
    return noop_pipeline(PipelineConfig.classic_5_stage())
end

-- ========================================================================
-- Token tests
-- ========================================================================

suite:add("token/new_defaults", function()
    local t = Token.new()
    expect(t.pc).to_be(0)
    expect(t.raw_instruction).to_be(0)
    expect(t.opcode).to_be("")
    expect(t.rs1).to_be(-1)
    expect(t.rs2).to_be(-1)
    expect(t.rd).to_be(-1)
    expect(t.is_bubble).to_be(false)
    expect(t.reg_write).to_be(false)
    expect(t.is_halt).to_be(false)
    return Verdict.pass()
end)

suite:add("token/new_bubble", function()
    local b = Token.new_bubble()
    expect(b.is_bubble).to_be(true)
    expect(b:to_string()).to_be("---")
    return Verdict.pass()
end)

suite:add("token/to_string_normal", function()
    local t = Token.new()
    t.opcode = "ADD"
    t.pc     = 100
    expect(t:to_string()).to_be("ADD@100")
    return Verdict.pass()
end)

suite:add("token/to_string_undecoded", function()
    local t = Token.new()
    t.pc = 200
    expect(t:to_string()).to_be("instr@200")
    return Verdict.pass()
end)

suite:add("token/clone_independent", function()
    local t = Token.new()
    t.pc     = 42
    t.opcode = "SUB"
    t.stage_entered["IF"] = 5

    local c = Token.clone(t)
    expect(c.pc).to_be(42)
    expect(c.opcode).to_be("SUB")
    expect(c.stage_entered["IF"]).to_be(5)

    -- Mutating original should not affect clone
    t.pc = 99
    t.stage_entered["IF"] = 99
    expect(c.pc).to_be(42)
    expect(c.stage_entered["IF"]).to_be(5)
    return Verdict.pass()
end)

suite:add("token/clone_nil", function()
    expect(Token.clone(nil)).to_be_nil()
    return Verdict.pass()
end)

-- ========================================================================
-- PipelineConfig tests
-- ========================================================================

suite:add("config/classic_5_stage_names", function()
    local cfg = PipelineConfig.classic_5_stage()
    expect(cfg:num_stages()).to_be(5)
    expect(cfg.stages[1].name).to_be("IF")
    expect(cfg.stages[2].name).to_be("ID")
    expect(cfg.stages[3].name).to_be("EX")
    expect(cfg.stages[4].name).to_be("MEM")
    expect(cfg.stages[5].name).to_be("WB")
    return Verdict.pass()
end)

suite:add("config/classic_5_stage_categories", function()
    local cfg = PipelineConfig.classic_5_stage()
    expect(cfg.stages[1].category).to_be("fetch")
    expect(cfg.stages[2].category).to_be("decode")
    expect(cfg.stages[3].category).to_be("execute")
    expect(cfg.stages[4].category).to_be("memory")
    expect(cfg.stages[5].category).to_be("writeback")
    return Verdict.pass()
end)

suite:add("config/deep_13_stage_count", function()
    local cfg = PipelineConfig.deep_13_stage()
    expect(cfg:num_stages()).to_be(13)
    return Verdict.pass()
end)

suite:add("config/validate_rejects_lt_2_stages", function()
    local cfg = PipelineConfig.new({
        PipelineStage.new("IF", "fetch", "fetch"),
    })
    local ok, err = cfg:validate()
    expect(ok).to_be(false)
    expect(err).to_contain("at least 2")
    return Verdict.pass()
end)

suite:add("config/validate_rejects_duplicate_names", function()
    local cfg = PipelineConfig.new({
        PipelineStage.new("IF", "fetch",     "fetch"),
        PipelineStage.new("IF", "duplicate", "writeback"),
    })
    local ok, err = cfg:validate()
    expect(ok).to_be(false)
    expect(err).to_contain("duplicate")
    return Verdict.pass()
end)

suite:add("config/validate_rejects_no_fetch", function()
    local cfg = PipelineConfig.new({
        PipelineStage.new("EX", "execute",   "execute"),
        PipelineStage.new("WB", "writeback", "writeback"),
    })
    local ok, err = cfg:validate()
    expect(ok).to_be(false)
    expect(err).to_contain("fetch")
    return Verdict.pass()
end)

suite:add("config/validate_rejects_no_writeback", function()
    local cfg = PipelineConfig.new({
        PipelineStage.new("IF", "fetch",   "fetch"),
        PipelineStage.new("EX", "execute", "execute"),
    })
    local ok, err = cfg:validate()
    expect(ok).to_be(false)
    expect(err).to_contain("writeback")
    return Verdict.pass()
end)

suite:add("config/validate_accepts_5_stage", function()
    local cfg = PipelineConfig.classic_5_stage()
    local ok, err = cfg:validate()
    expect(ok).to_be(true)
    expect(err).to_be_nil()
    return Verdict.pass()
end)

-- ========================================================================
-- Pipeline construction tests
-- ========================================================================

suite:add("pipeline_new/ok_true_valid", function()
    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        function(_pc) return 0 end,
        function(_r, t) return t end,
        function(t) return t end,
        function(t) return t end,
        function(_t) end
    )
    expect(result.ok).to_be(true)
    expect(result.err).to_be_nil()
    return Verdict.pass()
end)

suite:add("pipeline_new/ok_false_invalid", function()
    local bad_cfg = PipelineConfig.new({
        PipelineStage.new("IF", "only", "fetch"),
    })
    local result = Pipeline.new(
        bad_cfg,
        function(_pc) return 0 end,
        function(_r, t) return t end,
        function(t) return t end,
        function(t) return t end,
        function(_t) end
    )
    expect(result.ok).to_be(false)
    expect(result.err).to_be_truthy()
    return Verdict.pass()
end)

suite:add("pipeline_new/starts_cycle_0_not_halted", function()
    local p = make_5stage()
    expect(p:get_cycle()).to_be(0)
    expect(p:is_halted()).to_be(false)
    return Verdict.pass()
end)

suite:add("pipeline_new/starts_pc_0", function()
    local p = make_5stage()
    expect(p:get_pc()).to_be(0)
    return Verdict.pass()
end)

-- ========================================================================
-- Basic step() tests
-- ========================================================================

suite:add("pipeline_step/advances_cycle", function()
    local p = make_5stage()
    p:step()
    expect(p:get_cycle()).to_be(1)
    p:step()
    expect(p:get_cycle()).to_be(2)
    p:step()
    expect(p:get_cycle()).to_be(3)
    return Verdict.pass()
end)

suite:add("pipeline_step/advances_pc_by_4", function()
    local p = make_5stage()
    p:set_pc(0)
    p:step()
    -- After step, PC should have advanced once (for the fetch)
    expect(p:get_pc()).to_be(4)
    p:step()
    expect(p:get_pc()).to_be(8)
    return Verdict.pass()
end)

suite:add("pipeline_step/fetches_into_if_on_first_step", function()
    local p = make_5stage()
    p:step()
    local snap = p:snapshot()
    local count = 0
    for _ in pairs(snap.stages) do count = count + 1 end
    expect(count).to_be_greater_than_or_equal(1)
    expect(snap.cycle).to_be(1)
    return Verdict.pass()
end)

suite:add("pipeline_step/snapshot_cycle_number", function()
    local p = make_5stage()
    local snap = p:step()
    expect(snap.cycle).to_be(1)
    snap = p:step()
    expect(snap.cycle).to_be(2)
    return Verdict.pass()
end)

suite:add("pipeline_step/does_not_advance_when_halted", function()
    local p = make_5stage()
    p.halted = true
    p:step()
    expect(p:get_cycle()).to_be(0)
    return Verdict.pass()
end)

suite:add("pipeline_step/custom_predict_fn", function()
    local p = make_5stage()
    p:set_predict_fn(function(pc) return pc + 2 end)
    p:set_pc(0)
    p:step()
    expect(p:get_pc()).to_be(2)
    p:step()
    expect(p:get_pc()).to_be(4)
    return Verdict.pass()
end)

-- ========================================================================
-- Halt propagation tests
-- ========================================================================

suite:add("halt/halt_reaches_wb", function()
    -- Use a decode callback that marks every instruction as halt
    local function fetch(_pc)    return 0 end
    local function decode(_r, t)
        t.opcode  = "HALT"
        t.is_halt = true
        return t
    end
    local function execute(t) return t end
    local function memory(t)  return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    -- Run 5 cycles to let the halt instruction reach WB
    for _ = 1, 5 do
        p:step()
        if p:is_halted() then break end
    end

    expect(p:is_halted()).to_be(true)
    return Verdict.pass()
end)

suite:add("halt/stats_count_non_bubble", function()
    -- Use noop pipeline and run 10 cycles
    local p = make_5stage()
    p:run(10)
    local stats = p:get_stats()
    expect(stats.total_cycles).to_be(10)
    -- instructions_completed counts non-bubbles in WB — first 4 cycles WB is nil
    -- so 10 - 4 = 6 instructions complete
    expect(stats.instructions_completed).to_be(6)
    return Verdict.pass()
end)

-- ========================================================================
-- Stall tests
-- ========================================================================

suite:add("stall/inserts_bubble_and_freezes", function()
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    -- Hazard fn: stall on cycle 2 (once only)
    local stalled_count = 0
    p:set_hazard_fn(function(stages)
        if stalled_count < 1 and stages[2] ~= nil and not stages[2].is_bubble then
            stalled_count = stalled_count + 1
            return HazardResponse.new({ action = "stall" })
        end
        return HazardResponse.new({ action = "none" })
    end)

    -- Step once to fill IF
    p:step()
    -- Step again — this triggers the stall
    local snap = p:step()

    expect(snap.stalled).to_be(true)
    local stats = p:get_stats()
    expect(stats.stall_cycles).to_be(1)
    return Verdict.pass()
end)

suite:add("stall/increments_stall_cycles", function()
    local stall_count = 0
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    p:set_hazard_fn(function(_stages)
        if stall_count < 2 then
            stall_count = stall_count + 1
            return HazardResponse.new({ action = "stall" })
        end
        return HazardResponse.new({ action = "none" })
    end)

    p:run(5)
    expect(p:get_stats().stall_cycles).to_be(2)
    return Verdict.pass()
end)

-- ========================================================================
-- Flush tests
-- ========================================================================

suite:add("flush/redirects_pc", function()
    local flushed = false
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    p:set_hazard_fn(function(_stages)
        if not flushed then
            flushed = true
            return HazardResponse.new({
                action      = "flush",
                redirect_pc = 100,
            })
        end
        return HazardResponse.new({ action = "none" })
    end)

    p:step()  -- trigger flush
    -- After flush, PC should be 100 + 4 = 104
    expect(p:get_pc()).to_be(104)
    return Verdict.pass()
end)

suite:add("flush/increments_flush_cycles", function()
    local flush_count = 0
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    p:set_hazard_fn(function(_stages)
        if flush_count < 3 then
            flush_count = flush_count + 1
            return HazardResponse.new({ action = "flush", redirect_pc = 0 })
        end
        return HazardResponse.new({ action = "none" })
    end)

    p:run(6)
    expect(p:get_stats().flush_cycles).to_be(3)
    return Verdict.pass()
end)

suite:add("flush/snapshot_flushing_true", function()
    local flushed = false
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    p:set_hazard_fn(function(_stages)
        if not flushed then
            flushed = true
            return HazardResponse.new({ action = "flush", redirect_pc = 0 })
        end
        return HazardResponse.new({ action = "none" })
    end)

    local snap = p:step()
    expect(snap.flushing).to_be(true)
    return Verdict.pass()
end)

-- ========================================================================
-- Forwarding tests
-- ========================================================================

suite:add("forwarding/forward_from_ex_no_stall", function()
    local forwarded = false
    local function fetch(_pc)    return 0 end
    local function decode(_r, t) return t end
    local function execute(t)    return t end
    local function memory(t)     return t end
    local function writeback(_t) end

    local result = Pipeline.new(
        PipelineConfig.classic_5_stage(),
        fetch, decode, execute, memory, writeback
    )
    local p = result.pipeline

    p:set_hazard_fn(function(_stages)
        if not forwarded then
            forwarded = true
            return HazardResponse.new({
                action         = "forward_from_ex",
                forward_value  = 42,
                forward_source = "EX",
            })
        end
        return HazardResponse.new({ action = "none" })
    end)

    -- Just verify the pipeline doesn't crash and doesn't stall
    local snap = p:step()
    expect(snap.stalled).to_be(false)
    expect(snap.flushing).to_be(false)
    local stats = p:get_stats()
    expect(stats.stall_cycles).to_be(0)
    return Verdict.pass()
end)

-- ========================================================================
-- Statistics tests
-- ========================================================================

suite:add("stats/ipc_zero_before_cycles", function()
    local p = make_5stage()
    local stats = p:get_stats()
    expect(stats:ipc()).to_be(0.0)
    return Verdict.pass()
end)

suite:add("stats/cpi_zero_before_complete", function()
    local p = make_5stage()
    -- Step 3 times — not enough to complete any instruction (need 5 to fill)
    for _ = 1, 3 do p:step() end
    local stats = p:get_stats()
    -- 0 instructions completed yet
    expect(stats.instructions_completed).to_be(0)
    expect(stats:cpi()).to_be(0.0)
    return Verdict.pass()
end)

suite:add("stats/ipc_approaches_1", function()
    local p = make_5stage()
    p:run(100)
    local stats = p:get_stats()
    -- 100 cycles total, 96 instructions completed (first 4 cycles fill the pipe)
    expect(stats.total_cycles).to_be(100)
    expect(stats.instructions_completed).to_be(96)
    local ipc = stats:ipc()
    expect(ipc).to_be_greater_than(0.9)
    return Verdict.pass()
end)

suite:add("stats/to_string_non_empty", function()
    local p = make_5stage()
    p:run(10)
    local s = p:get_stats():to_string()
    expect(#s).to_be_greater_than(0)
    expect(s).to_contain("IPC")
    return Verdict.pass()
end)

-- ========================================================================
-- Trace / snapshot tests
-- ========================================================================

suite:add("trace/one_snapshot_per_step", function()
    local p = make_5stage()
    for _ = 1, 5 do p:step() end
    local trace = p:get_trace()
    expect(#trace).to_be(5)
    return Verdict.pass()
end)

suite:add("trace/incrementing_cycle_numbers", function()
    local p = make_5stage()
    for _ = 1, 3 do p:step() end
    local trace = p:get_trace()
    for i, snap in ipairs(trace) do
        expect(snap.cycle).to_be(i)
    end
    return Verdict.pass()
end)

suite:add("trace/snapshot_pc_matches", function()
    local p = make_5stage()
    p:set_pc(0)
    local snap = p:step()
    -- After first step, PC advanced to 4
    expect(snap.pc).to_be(4)
    return Verdict.pass()
end)

suite:add("trace/stage_contents_nil_empty", function()
    local p = make_5stage()
    -- Before any step, all stages are empty
    expect(p:stage_contents("WB")).to_be_nil()
    return Verdict.pass()
end)

suite:add("trace/snapshot_to_string", function()
    local p = make_5stage()
    local snap = p:step()
    local s = snap:to_string()
    expect(s).to_contain("cycle 1")
    return Verdict.pass()
end)

-- ========================================================================
-- 3-stage pipeline configuration test
-- ========================================================================

suite:add("custom_3_stage/runs_without_error", function()
    local cfg = PipelineConfig.new({
        PipelineStage.new("IF", "Instruction Fetch",      "fetch"),
        PipelineStage.new("EX", "Decode + Execute",       "execute"),
        PipelineStage.new("WB", "Memory + Write Back",    "writeback"),
    })
    local p = noop_pipeline(cfg)
    p:run(10)
    local stats = p:get_stats()
    expect(stats.total_cycles).to_be(10)
    -- 10 - 2 = 8 instructions complete (2 cycles to fill 3-stage pipe)
    expect(stats.instructions_completed).to_be(8)
    return Verdict.pass()
end)

local code = Harness.run_main(suite)
os.exit(code, true)
