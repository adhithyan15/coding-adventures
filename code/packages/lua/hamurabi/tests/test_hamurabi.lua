-- tests/test_hamurabi.lua
-- ============================================================================
-- Unit and Adversarial Security Tests for Hamurabi Simulation Core (Lua 5.4)
--
-- Covers:
--   - Package metadata and exports
--   - Initial state construction and deterministic seeding
--   - All 8 HamurabiError error arms with exact precedence
--   - Integer overflow & saturating addition guards (CWE-190)
--   - Type confusion and float rejection (CWE-843)
--   - Infinite loop / LCG collapse guard for even rng_inc (CWE-835 / CWE-400)
--   - State invariant boundaries (VER04m state_inv)
--   - Immutability of state records across transitions (VER04m)
--   - Teletype report formatting and ratings (Charlemagne, Acre, Nero, Disaster)
-- ============================================================================

package.path = "./?.lua;../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local hamurabi = require("coding_adventures.hamurabi")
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

local function clone_state(s)
    local c = {}
    for k, v in pairs(s) do c[k] = v end
    return c
end

local function default_order()
    return { acres_delta = 0, bushels_to_feed = 2000, acres_to_plant = 100 }
end

-- ---------------------------------------------------------------------------
-- Module metadata
-- ---------------------------------------------------------------------------

test("metadata/exports-version", function()
    expect(hamurabi.VERSION).is_not.to_be_nil()
    expect(hamurabi.VERSION).to_be("0.1.0")
end)

test("metadata/exports-canonical-constants", function()
    expect(hamurabi.PCG_MULTIPLIER).to_be(6364136223846793005)
    expect(hamurabi.HAMURABI_STREAM_ID).to_be(54)
    expect(hamurabi.HAMURABI_INC).to_be(109)
end)

test("metadata/exports-ratings", function()
    expect(hamurabi.Rating.Charlemagne).to_be("Charlemagne")
    expect(hamurabi.Rating.Acre).to_be("Acre")
    expect(hamurabi.Rating.Nero).to_be("Nero")
    expect(hamurabi.Rating.Disaster).to_be("Disaster")
end)

test("metadata/exports-hamurabi-error-enum", function()
    expect(hamurabi.HamurabiError.GameAlreadyEnded).to_be("GameAlreadyEnded")
    expect(hamurabi.HamurabiError.InvalidOrderBounds).to_be("InvalidOrderBounds")
    expect(hamurabi.HamurabiError.InsufficientBushelsForLand).to_be("InsufficientBushelsForLand")
    expect(hamurabi.HamurabiError.InsufficientAcresToSell).to_be("InsufficientAcresToSell")
    expect(hamurabi.HamurabiError.InsufficientBushelsToFeed).to_be("InsufficientBushelsToFeed")
    expect(hamurabi.HamurabiError.InsufficientAcresToPlant).to_be("InsufficientAcresToPlant")
    expect(hamurabi.HamurabiError.InsufficientPopulationToPlant).to_be("InsufficientPopulationToPlant")
    expect(hamurabi.HamurabiError.InsufficientGrainForSeed).to_be("InsufficientGrainForSeed")
end)

-- ---------------------------------------------------------------------------
-- Initial game state (new_game)
-- ---------------------------------------------------------------------------

test("new-game/initializes-year-1-sumerian-balances", function()
    local state = hamurabi.new_game(1337)
    expect(state.year).to_be(1)
    expect(state.population).to_be(100)
    expect(state.bushels).to_be(2800)
    expect(state.acres).to_be(1000)
    expect(state.land_price >= 17 and state.land_price <= 26).to_be(true)
    expect(state.harvest_per_acre).to_be(3)
    expect(state.rats_eaten).to_be(200)
    expect(state.starved_last_year).to_be(0)
    expect(state.starved_total).to_be(0)
    expect(state.percent_starved_sum).to_be(0)
    expect(state.immigrants_last_year).to_be(5)
    expect(state.plague_struck).to_be(false)
    expect(state.status).to_be("Playing")
    expect(state.rng_inc & 1).to_be(1)
    expect(state.rng_inc).to_be(109)
end)

test("new-game/rejects-non-integer-seed-types", function()
    expect(function() hamurabi.new_game("1337") end).to_throw()
    expect(function() hamurabi.new_game(1337.5) end).to_throw()
    expect(function() hamurabi.new_game(true) end).to_throw()
    expect(function() hamurabi.new_game(nil) end).to_throw()
    expect(function() hamurabi.new_game({}) end).to_throw()
end)

-- ---------------------------------------------------------------------------
-- All eight error arms (order refusal)
-- ---------------------------------------------------------------------------

test("error-arms/1-game-already-ended", function()
    local won_state = clone_state(hamurabi.new_game(1337))
    won_state.status = "Won(Charlemagne)"
    local order = default_order()

    local ok, err = hamurabi.validate_order(won_state, order)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.GameAlreadyEnded)

    local next_st, step_err = hamurabi.step_year(won_state, order)
    expect(next_st).to_be_nil()
    expect(step_err).to_be(hamurabi.HamurabiError.GameAlreadyEnded)
end)

test("error-arms/2-invalid-order-bounds", function()
    local state = hamurabi.new_game(1337)
    local bad_state = clone_state(state)
    bad_state.land_price = 10 -- valid is 17..=26

    local ok, err = hamurabi.validate_order(bad_state, default_order())
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InvalidOrderBounds)

    local float_order = { acres_delta = 0.5, bushels_to_feed = 2000, acres_to_plant = 100 }
    local ok2, err2 = hamurabi.validate_order(state, float_order)
    expect(ok2).to_be(false)
    expect(err2).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
end)

test("error-arms/3-insufficient-bushels-for-land", function()
    local state = hamurabi.new_game(1337)
    local buy_too_much = { acres_delta = 200, bushels_to_feed = 0, acres_to_plant = 0 }
    local ok, err = hamurabi.validate_order(state, buy_too_much)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientBushelsForLand)
end)

test("error-arms/4-insufficient-acres-to-sell", function()
    local state = hamurabi.new_game(1337)
    local sell_too_much = { acres_delta = -1001, bushels_to_feed = 0, acres_to_plant = 0 }
    local ok, err = hamurabi.validate_order(state, sell_too_much)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientAcresToSell)
end)

test("error-arms/5-insufficient-bushels-to-feed", function()
    local state = hamurabi.new_game(1337)
    local feed_too_much = { acres_delta = 0, bushels_to_feed = 2801, acres_to_plant = 0 }
    local ok, err = hamurabi.validate_order(state, feed_too_much)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientBushelsToFeed)
end)

test("error-arms/6-insufficient-acres-to-plant", function()
    local state = hamurabi.new_game(1337)
    local plant_too_much = { acres_delta = 0, bushels_to_feed = 1000, acres_to_plant = 1001 }
    local ok, err = hamurabi.validate_order(state, plant_too_much)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientAcresToPlant)
end)

test("error-arms/7-insufficient-population-to-plant", function()
    local small_pop = clone_state(hamurabi.new_game(1337))
    small_pop.population = 50 -- can tend at most 500 acres

    local labor_exceeded = { acres_delta = 0, bushels_to_feed = 1000, acres_to_plant = 501 }
    local ok, err = hamurabi.validate_order(small_pop, labor_exceeded)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientPopulationToPlant)
end)

test("error-arms/8-insufficient-grain-for-seed", function()
    local state = hamurabi.new_game(1337)
    local seed_starved = { acres_delta = 0, bushels_to_feed = 2500, acres_to_plant = 800 }
    local ok, err = hamurabi.validate_order(state, seed_starved)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InsufficientGrainForSeed)
end)

-- ---------------------------------------------------------------------------
-- Adversarial CWE security tests
-- ---------------------------------------------------------------------------

test("security/rejects-even-rng-inc", function()
    local valid_order = { acres_delta = 0, bushels_to_feed = 2000, acres_to_plant = 1000 }
    local state = hamurabi.new_game(1)
    state.rng_inc = 0
    local ok, err = hamurabi.validate_order(state, valid_order)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InvalidOrderBounds)

    state.rng_inc = 2
    local ok2, err2 = hamurabi.validate_order(state, valid_order)
    expect(ok2).to_be(false)
    expect(err2).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
end)

test("security/rejects-hostile-state-bounds", function()
    local valid_order = { acres_delta = 0, bushels_to_feed = 2000, acres_to_plant = 1000 }
    local state = hamurabi.new_game(1)

    state.year = 0
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.year = 11
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.year = 255
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.year = 1

    state.land_price = 0
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.land_price = 100
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.land_price = 20

    state.harvest_per_acre = 0
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
    state.harvest_per_acre = 99
    expect(select(2, hamurabi.validate_order(state, valid_order))).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
end)

test("security/rejects-revenue-overflow-on-land-sale", function()
    local state = hamurabi.new_game(1)
    state.acres = 200000000
    state.bushels = 2800
    state.land_price = 25
    local order = { acres_delta = -180000000, bushels_to_feed = 0, acres_to_plant = 0 }
    local ok, err = hamurabi.validate_order(state, order)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
end)

test("security/rejects-harvest-overflow", function()
    local state = hamurabi.new_game(1)
    state.population = 500000000
    state.acres = 1000000000
    state.bushels = 2000000000
    local order = { acres_delta = 0, bushels_to_feed = 0, acres_to_plant = 900000000 }
    local ok, err = hamurabi.validate_order(state, order)
    expect(ok).to_be(false)
    expect(err).to_be(hamurabi.HamurabiError.InvalidOrderBounds)
end)

test("security/saturates-starved-counters-at-max-u32", function()
    local state = hamurabi.new_game(1)
    state.starved_total = hamurabi.MAX_U32
    state.percent_starved_sum = hamurabi.MAX_U32 - 10
    local order = { acres_delta = 0, bushels_to_feed = 1000, acres_to_plant = 0 }
    local next_st, err = hamurabi.step_year(state, order)
    expect(err).to_be_nil()
    expect(next_st).is_not.to_be_nil()
    expect(next_st.starved_total).to_be(hamurabi.MAX_U32)
    expect(next_st.percent_starved_sum).to_be(hamurabi.MAX_U32)
end)

test("security/preserves-state-immutability", function()
    local state = hamurabi.new_game(1)
    local orig_pop = state.population
    local orig_bushels = state.bushels
    local order = { acres_delta = 0, bushels_to_feed = 2000, acres_to_plant = 500 }

    local next_st = hamurabi.step_year(state, order)
    expect(next_st).is_not.to_be(state)
    expect(state.population).to_be(orig_pop)
    expect(state.bushels).to_be(orig_bushels)
end)

-- ---------------------------------------------------------------------------
-- format_report and status helpers
-- ---------------------------------------------------------------------------

test("report/formats-playing-teletype", function()
    local state = hamurabi.new_game(1337)
    local report = hamurabi.format_report(state)
    expect(report:find("HAMURABI: I BEG TO REPORT TO YOU") ~= nil).to_be(true)
    expect(report:find("POPULATION IS NOW 100.") ~= nil).to_be(true)
end)

test("report/formats-plague-notice", function()
    local state = hamurabi.new_game(1337)
    state.plague_struck = true
    local report = hamurabi.format_report(state)
    expect(report:find("A HORRIBLE PLAGUE STRUCK! HALF THE PEOPLE DIED.") ~= nil).to_be(true)
end)

test("report/formats-impeachment", function()
    local state = hamurabi.new_game(1337)
    state.status = "Impeached(starved=50, percent=50)"
    local report = hamurabi.format_report(state)
    expect(report:find("YOU STARVED 50 PEOPLE IN ONE YEAR!!!") ~= nil).to_be(true)
    expect(report:find("IMPEACHED AND THROWN OUT OF OFFICE") ~= nil).to_be(true)
end)

test("report/formats-extinction", function()
    local state = hamurabi.new_game(1337)
    state.status = "GameOverExtinction"
    local report = hamurabi.format_report(state)
    expect(report).to_be("EVERYONE HAS DIED. THE CITY OF LAGASH IS EXTINCT!\n")
end)

test("report/formats-all-4-winning-ratings", function()
    local state = hamurabi.new_game(1337)
    state.year = 11

    state.status = "Won(Charlemagne)"
    expect(hamurabi.format_report(state):find("CHARLEMAGNE, DISRAELI, AND JEFFERSON") ~= nil).to_be(true)

    state.status = "Won(Acre)"
    expect(hamurabi.format_report(state):find("REASONABLE ACREAGE") ~= nil).to_be(true)

    state.status = "Won(Nero)"
    expect(hamurabi.format_report(state):find("NERO WOULD HAVE BEEN PROUD") ~= nil).to_be(true)

    state.status = "Won(Disaster)"
    expect(hamurabi.format_report(state):find("OFFICIAL NATIONAL DISASTER") ~= nil).to_be(true)
end)

test("status/helper-predicates", function()
    expect(hamurabi.is_playing("Playing")).to_be(true)
    expect(hamurabi.is_playing("Won(Charlemagne)")).to_be(false)

    expect(hamurabi.is_won("Won(Charlemagne)")).to_be(true)
    expect(hamurabi.get_won_rating("Won(Charlemagne)")).to_be("Charlemagne")

    expect(hamurabi.is_impeached("Impeached(starved=46, percent=46)")).to_be(true)
    local starved, percent = hamurabi.parse_impeached("Impeached(starved=46, percent=46)")
    expect(starved).to_be(46)
    expect(percent).to_be(46)

    expect(hamurabi.is_game_over_extinction("GameOverExtinction")).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
