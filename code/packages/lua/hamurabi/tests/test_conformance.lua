-- tests/test_conformance.lua
-- ============================================================================
-- Shared corpus conformance tests against code/specs/fixtures/hamurabi-v1/cases.json.
--
-- Verifies 100% bit-exact parity across:
--   - All 31 conformance cases
--   - 10-year trajectories and intermediate states
--   - All 8 HamurabiError error arms
--   - Authentic teletype report strings
-- ============================================================================

package.path = "./?.lua;../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local hamurabi = require("coding_adventures.hamurabi")
local json_helper = require("json_helper")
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

local function find_cases_json()
    local candidates = {
        "../../../../specs/fixtures/hamurabi-v1/cases.json",
        "../../../specs/fixtures/hamurabi-v1/cases.json",
        "../../specs/fixtures/hamurabi-v1/cases.json",
        "specs/fixtures/hamurabi-v1/cases.json",
    }
    for _, path in ipairs(candidates) do
        local f = io.open(path, "rb")
        if f then
            local content = f:read("*a")
            f:close()
            return content, path
        end
    end
    error("could not locate cases.json fixture")
end

local function clone_state(s)
    local c = {}
    for k, v in pairs(s) do c[k] = v end
    return c
end

local raw_json = find_cases_json()
local corpus = json_helper.decode(raw_json)

test("conformance/loads-31-cases", function()
    expect(corpus.cases).is_not.to_be_nil()
    expect(#corpus.cases).to_be(31)
end)

for _, case in ipairs(corpus.cases) do
    test("conformance/" .. case.id, function()
        local state
        if case.initial_state then
            state = clone_state(case.initial_state)
        else
            state = hamurabi.new_game(case.seed)
        end

        -- If seed and initial_state are present, verify new_game matches initial_state
        if case.seed and case.initial_state and state.year == 1 and state.population == 100 and state.acres == 1000 then
            local fresh = hamurabi.new_game(case.seed)
            for k, exp_val in pairs(case.initial_state) do
                expect(fresh[k]).to_be(exp_val)
            end
        end

        if case.turns then
            local current_state = state
            for _, turn_data in ipairs(case.turns) do
                local order = turn_data.order
                local exp_err = turn_data.expected_error

                if exp_err then
                    local ok, err = hamurabi.validate_order(current_state, order)
                    expect(ok).to_be(false)
                    expect(err).to_be(exp_err)

                    local next_st, step_err = hamurabi.step_year(current_state, order)
                    expect(next_st).to_be_nil()
                    expect(step_err).to_be(exp_err)
                else
                    local val_ok, val_err = hamurabi.validate_order(current_state, order)
                    expect(val_ok).to_be(true)
                    expect(val_err).to_be_nil()

                    local next_st, step_err = hamurabi.step_year(current_state, order)
                    expect(step_err).to_be_nil()
                    expect(next_st).is_not.to_be_nil()

                    -- Invariance: returned state must be a fresh table (VER04m)
                    expect(next_st).is_not.to_be(current_state)

                    -- Verify all expected fields
                    local exp_st = turn_data.expected_state
                    for k, exp_val in pairs(exp_st) do
                        expect(next_st[k]).to_be(exp_val)
                    end

                    -- Verify expected teletype report if present
                    if turn_data.expected_report then
                        local report = hamurabi.format_report(next_st)
                        expect(report).to_be(turn_data.expected_report)
                    end

                    current_state = next_st
                end
            end
        elseif case.order and case.expected_error then
            local order = case.order
            local exp_err = case.expected_error

            local val_ok, val_err = hamurabi.validate_order(state, order)
            expect(val_ok).to_be(false)
            expect(val_err).to_be(exp_err)

            local next_st, step_err = hamurabi.step_year(state, order)
            expect(next_st).to_be_nil()
            expect(step_err).to_be(exp_err)
        end
    end)
end

os.exit(Harness.run_main(suite), true)
