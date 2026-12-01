-- tests/test_conformance.lua
-- ============================================================================
-- Shared corpus conformance tests against
-- code/specs/fixtures/lunar-lander-v1/cases.json.
--
-- Verifies 100% bit-exact parity across:
--   - All 39 conformance cases
--   - Multi-turn trajectories and intermediate states
--   - Touchdown solver, ground penetration interpolation, fuel refund
--   - All LanderError error arms and canonical precedence
-- ============================================================================

local info = debug.getinfo(1, "S").source
local script_path = info:match("^@(.+)$")
local script_dir = script_path and script_path:match("^(.*)[/\\]") or "."
package.path = script_dir .. "/../src/?.lua;" .. script_dir .. "/../src/?/init.lua;" .. script_dir .. "/../../test_bootstrap/src/?.lua;" .. script_dir .. "/../../test_bootstrap/src/?/init.lua;" .. script_dir .. "/?.lua;" .. package.path

local lander = require("coding_adventures.lunar_lander")
local json_helper = require("json_helper")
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

local function find_cases_json()
    local candidates = {
        script_dir .. "/../../../../specs/fixtures/lunar-lander-v1/cases.json",
        script_dir .. "/../../../../../specs/fixtures/lunar-lander-v1/cases.json",
        "../../../../specs/fixtures/lunar-lander-v1/cases.json",
        "../../../../../specs/fixtures/lunar-lander-v1/cases.json",
        "../../../specs/fixtures/lunar-lander-v1/cases.json",
        "code/specs/fixtures/lunar-lander-v1/cases.json",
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

local function to_lua_state(s)
    return {
        time_seconds = s.time_seconds,
        altitude_mft = s.altitude_mft,
        velocity_mft_s = s.velocity_mft_s,
        fuel_lbs = s.fuel_lbs,
        dry_mass_lbs = s.dry_mass_lbs,
        status = s.status,
        impact_velocity_mft_s = s.impact_velocity_mft_s,
    }
end

local function to_lua_cmd(c)
    return {
        burn_rate_lbs_s = c.burn_rate_lbs_s,
        duration_seconds = c.duration_seconds,
    }
end

local raw_json, _ = find_cases_json()
local corpus = json_helper.decode(raw_json)

test("conformance/loads-39-cases", function()
    expect(corpus.cases).to_be_defined()
    expect(#corpus.cases).to_be(39)
end)

for _, case in ipairs(corpus.cases) do
    test("conformance/" .. case.id, function()
        local initial_state = to_lua_state(case.initial_state)

        if case.turns and #case.turns > 0 then
            local current_state = initial_state
            for _, turn in ipairs(case.turns) do
                local cmd = to_lua_cmd(turn.command)
                local expected = to_lua_state(turn.expected_state)

                local ok, _ = lander.validate_burn(current_state, cmd)
                expect(ok).to_be(true)

                local next_state, step_err = lander.step_burn(current_state, cmd)
                expect(step_err).to_be_nil()
                expect(next_state).to_be_defined()

                expect(next_state.time_seconds).to_be(expected.time_seconds)
                expect(next_state.altitude_mft).to_be(expected.altitude_mft)
                expect(next_state.velocity_mft_s).to_be(expected.velocity_mft_s)
                expect(next_state.fuel_lbs).to_be(expected.fuel_lbs)
                expect(next_state.dry_mass_lbs).to_be(expected.dry_mass_lbs)
                expect(next_state.status).to_be(expected.status)
                expect(next_state.impact_velocity_mft_s).to_be(expected.impact_velocity_mft_s)

                current_state = next_state
            end
        elseif case.command then
            local cmd = to_lua_cmd(case.command)
            local expected_err = case.expected_error

            local ok, val_err = lander.validate_burn(initial_state, cmd)
            expect(ok).to_be(false)
            expect(val_err).to_be(expected_err)

            local next_state, step_err = lander.step_burn(initial_state, cmd)
            expect(next_state).to_be_nil()
            expect(step_err).to_be(expected_err)
        else
            error("Case " .. case.id .. " has neither turns nor command")
        end
    end)
end

os.exit(Harness.run_main(suite), true)
