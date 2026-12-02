-- tests/test_lunar_lander.lua
-- ============================================================================
-- Unit tests, CWE weakness closure, and ASCII telemetry verification
-- for coding_adventures.lunar_lander.
-- ============================================================================

local info = debug.getinfo(1, "S").source
local script_path = info:match("^@(.+)$")
local script_dir = script_path and script_path:match("^(.*)[/\\]") or "."
package.path = script_dir .. "/../src/?.lua;" .. script_dir .. "/../src/?/init.lua;" .. script_dir .. "/../../test_bootstrap/src/?.lua;" .. script_dir .. "/../../test_bootstrap/src/?/init.lua;" .. script_dir .. "/?.lua;" .. package.path

local lander = require("coding_adventures.lunar_lander")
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

test("core/initial-flight-invariants", function()
    local flight = lander.new_flight()
    expect(flight.time_seconds).to_be(0)
    expect(flight.altitude_mft).to_be(lander.INITIAL_ALTITUDE_MFT)
    expect(flight.velocity_mft_s).to_be(lander.INITIAL_VELOCITY_MFT_S)
    expect(flight.fuel_lbs).to_be(lander.INITIAL_FUEL_LBS)
    expect(flight.dry_mass_lbs).to_be(lander.DRY_MASS_LBS)
    expect(flight.status).to_be("InFlight")
    expect(flight.impact_velocity_mft_s).to_be_nil()
    expect(lander.state_inv(flight)).to_be(true)
end)

test("core/isqrt-exactness", function()
    expect(lander.isqrt(0)).to_be(0)
    expect(lander.isqrt(1)).to_be(1)
    expect(lander.isqrt(2)).to_be(1)
    expect(lander.isqrt(3)).to_be(1)
    expect(lander.isqrt(4)).to_be(2)
    expect(lander.isqrt(15)).to_be(3)
    expect(lander.isqrt(16)).to_be(4)
    expect(lander.isqrt(10274400000000)).to_be(3205370)
    expect(lander.isqrt_u64(10274400000000)).to_be(3205370)
    expect(lander.isqrt_u128(10274400000000)).to_be(3205370)
end)

test("core/trunc-div-exactness", function()
    expect(lander.trunc_div(-1500, 1000)).to_be(-1)
    expect(lander.trunc_div(1500, 1000)).to_be(1)
    expect(lander.trunc_div(1500, -1000)).to_be(-1)
    expect(lander.trunc_div(-1500, -1000)).to_be(1)
    expect(lander.trunc_div(500, 1000)).to_be(0)
    expect(lander.trunc_div(-500, 1000)).to_be(0)
end)

test("core/div-euclid-exactness", function()
    expect(lander.div_euclid(-46070, -5310)).to_be(9)
    expect(lander.div_euclid(-46070, 5310)).to_be(-9)
    expect(lander.div_euclid(46070, 5310)).to_be(8)
    expect(lander.div_euclid(46070, -5310)).to_be(-8)

    local a = -46070
    local b = -5310
    local q = lander.div_euclid(a, b)
    local r = a - q * b
    expect(r >= 0 and r < math.abs(b)).to_be(true)
end)

test("security/cwe-843-cwe-681-type-confusion", function()
    local state = lander.new_flight()
    local valid_cmd = { burn_rate_lbs_s = 100, duration_seconds = 5 }

    local float_alt_state = lander.new_flight()
    float_alt_state.altitude_mft = 120000000.0
    local ok, err = lander.validate_burn(float_alt_state, valid_cmd)
    expect(ok).to_be(false)
    expect(err).to_be(lander.LanderError.ArithmeticOverflow)

    local float_burn_cmd = { burn_rate_lbs_s = 100.0, duration_seconds = 5 }
    local ok2, err2 = lander.validate_burn(state, float_burn_cmd)
    expect(ok2).to_be(false)
    expect(err2).to_be(lander.LanderError.ArithmeticOverflow)

    local float_dur_cmd = { burn_rate_lbs_s = 100, duration_seconds = 5.0 }
    local ok3, err3 = lander.validate_burn(state, float_dur_cmd)
    expect(ok3).to_be(false)
    expect(err3).to_be(lander.LanderError.ArithmeticOverflow)

    local str_cmd = { burn_rate_lbs_s = "100", duration_seconds = 5 }
    local ok4, err4 = lander.validate_burn(state, str_cmd)
    expect(ok4).to_be(false)
    expect(err4).to_be(lander.LanderError.ArithmeticOverflow)

    local bool_cmd = { burn_rate_lbs_s = 100, duration_seconds = true }
    local ok5, err5 = lander.validate_burn(state, bool_cmd)
    expect(ok5).to_be(false)
    expect(err5).to_be(lander.LanderError.ArithmeticOverflow)
end)

test("security/cwe-369-division-by-zero", function()
    local hostile_state = {
        time_seconds = 0,
        altitude_mft = 100000000,
        velocity_mft_s = -2000000,
        fuel_lbs = 0,
        dry_mass_lbs = 0,
        status = "InFlight",
        impact_velocity_mft_s = nil,
    }
    local cmd = { burn_rate_lbs_s = 100, duration_seconds = 5 }
    local ok, err = lander.validate_burn(hostile_state, cmd)
    expect(ok).to_be(false)
    expect(err).to_be(lander.LanderError.ArithmeticOverflow)

    local next_state, step_err = lander.step_burn(hostile_state, cmd)
    expect(next_state).to_be_nil()
    expect(step_err).to_be(lander.LanderError.ArithmeticOverflow)
end)

test("security/cwe-190-integer-overflow-and-bounds", function()
    local state = lander.new_flight()
    local valid_cmd = { burn_rate_lbs_s = 100, duration_seconds = 5 }

    state.altitude_mft = lander.MAX_ALTITUDE_MFT + 1
    local ok, err = lander.validate_burn(state, valid_cmd)
    expect(ok).to_be(false)
    expect(err).to_be(lander.LanderError.ArithmeticOverflow)

    state = lander.new_flight()
    state.velocity_mft_s = lander.MIN_VELOCITY_MFT_S - 1
    local ok2, err2 = lander.validate_burn(state, valid_cmd)
    expect(ok2).to_be(false)
    expect(err2).to_be(lander.LanderError.ArithmeticOverflow)

    state = lander.new_flight()
    state.velocity_mft_s = lander.MAX_VELOCITY_MFT_S + 1
    local ok3, err3 = lander.validate_burn(state, valid_cmd)
    expect(ok3).to_be(false)
    expect(err3).to_be(lander.LanderError.ArithmeticOverflow)

    state = lander.new_flight()
    state.fuel_lbs = lander.INITIAL_FUEL_LBS + 1
    local ok4, err4 = lander.validate_burn(state, valid_cmd)
    expect(ok4).to_be(false)
    expect(err4).to_be(lander.LanderError.ArithmeticOverflow)

    state = lander.new_flight()
    state.time_seconds = lander.MAX_TIME_SECONDS
    local add_one_s = { burn_rate_lbs_s = 0, duration_seconds = 1 }
    local ok5, err5 = lander.validate_burn(state, add_one_s)
    expect(ok5).to_be(false)
    expect(err5).to_be(lander.LanderError.ArithmeticOverflow)

    state = lander.new_flight()
    local excessive_burn = { burn_rate_lbs_s = lander.MAX_BURN_RATE_LBS_S + 1, duration_seconds = 5 }
    local ok6, err6 = lander.validate_burn(state, excessive_burn)
    expect(ok6).to_be(false)
    expect(err6).to_be(lander.LanderError.ExcessiveBurnRate)

    local zero_duration = { burn_rate_lbs_s = 50, duration_seconds = 0 }
    local ok7, err7 = lander.validate_burn(state, zero_duration)
    expect(ok7).to_be(false)
    expect(err7).to_be(lander.LanderError.InvalidDuration)

    local excessive_dur = { burn_rate_lbs_s = 50, duration_seconds = lander.MAX_DURATION_S + 1 }
    local ok8, err8 = lander.validate_burn(state, excessive_dur)
    expect(ok8).to_be(false)
    expect(err8).to_be(lander.LanderError.InvalidDuration)
end)

test("telemetry/paint-scene-and-ascii-hud", function()
    local state = lander.new_flight()
    local scene = lander.to_paint_scene(state, 0)
    expect(scene.width).to_be(76.0)
    expect(scene.height).to_be(5.0)

    local hud = lander.render_telemetry_ascii(state, 0)
    local lines = {}
    for line in (hud .. "\n"):gmatch("(.-)\r?\n") do
        if #line > 0 then
            lines[#lines + 1] = line
        end
    end
    expect(#lines).to_be(5)

    for _, line in ipairs(lines) do
        local char_count = utf8.len(line)
        expect(char_count).to_be(76)
    end

    expect(hud).to_contain("LUNAR LANDER TELEMETRY")
    expect(hud).to_contain("TIME:")
    expect(hud).to_contain("ALTITUDE:")
    expect(hud).to_contain("VELOCITY:")
    expect(hud).to_contain("FUEL:")
    expect(hud).to_contain("BURN:")
    expect(hud).to_contain("RATE:")
    expect(hud).to_contain("DESCENT")
    expect(hud).to_contain("█")

    local mid_state = lander.new_flight()
    mid_state.fuel_lbs = 8250
    mid_state.altitude_mft = 60000000
    local hud_mid = lander.render_telemetry_ascii(mid_state, 100)
    expect(hud_mid).to_contain("█")
    expect(hud_mid).to_contain("░")

    local scene2 = lander.telemetry_scene(state)
    expect(scene2.width).to_be(76.0)
    local hud2 = lander.render_telemetry(state)
    expect(hud2).to_be(hud)
end)

test("telemetry/states-and-landing-outcomes", function()
    local state = lander.new_flight()

    state.velocity_mft_s = 50000
    local hud_ascent = lander.render_telemetry_ascii(state, 100)
    expect(hud_ascent).to_contain("ASCENT")
    expect(hud_ascent).to_contain("▲")

    state.velocity_mft_s = 0
    local hud_hover = lander.render_telemetry_ascii(state, 50)
    expect(hud_hover).to_contain("HOVER")
    expect(hud_hover).to_contain("◆")

    local outcomes = {
        { outcome = "Perfect", text = "PERFECT" },
        { outcome = "Hard", text = "HARD" },
        { outcome = "Crash", text = "CRASH" },
        { outcome = "Fatal", text = "FATAL" },
        { outcome = "Crater", text = "CRATER" },
    }

    for _, item in ipairs(outcomes) do
        state.status = "Landed(" .. item.outcome .. ")"
        state.impact_velocity_mft_s = -1000
        local hud_landed = lander.render_telemetry_ascii(state, 0)
        expect(hud_landed).to_contain("STATUS:")
        expect(hud_landed).to_contain(item.text)
        expect(hud_landed).to_contain("★")
    end
end)

os.exit(Harness.run_main(suite), true)
