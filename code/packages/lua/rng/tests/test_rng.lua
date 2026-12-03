-- Tests for coding_adventures.rng
--
-- Reference values computed from the Go implementation (seed = 1):
--   LCG:        [1817669548, 2187888307, 2784682393]
--   Xorshift64: [1082269761, 201397313,  1854285353]
--   PCG32:      [1412771199, 1791099446, 124312908]
--
-- Lua 5.4 test_bootstrap suite (TAP v14).

package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local rng = require("coding_adventures.rng")

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function(ctx)
    local ok, err = pcall(fn, ctx)
    if ok then
      return Verdict.pass()
    end
    if type(err) == "table" and err.name == "AssertionError" then
      return Verdict.fail("not-deep-equal", tostring(err))
    end
    error(err, 0)
  end)
end

-- ============================================================================
-- MODULE
-- ============================================================================

test("module/has_version", function()
  expect(rng.VERSION).is_not.to_be_nil()
  expect(rng.VERSION).to_be("0.1.0")
end)

test("module/exports_lcg_class", function()
  expect(rng.LCG).is_not.to_be_nil()
end)

test("module/exports_xorshift64_class", function()
  expect(rng.Xorshift64).is_not.to_be_nil()
end)

test("module/exports_pcg32_class", function()
  expect(rng.PCG32).is_not.to_be_nil()
end)

-- ============================================================================
-- LCG
-- ============================================================================

test("lcg/first_output_seed_1", function()
  local g = rng.LCG.new(1)
  expect(g:next_u32()).to_be(1817669548)
end)

test("lcg/second_output_seed_1", function()
  local g = rng.LCG.new(1)
  g:next_u32()
  expect(g:next_u32()).to_be(2187888307)
end)

test("lcg/third_output_seed_1", function()
  local g = rng.LCG.new(1)
  g:next_u32()
  g:next_u32()
  expect(g:next_u32()).to_be(2784682393)
end)

test("lcg/seed_0_is_valid_and_deterministic", function()
  local g = rng.LCG.new(0)
  local v = g:next_u32()
  expect(v >= 0 and v <= 0xFFFFFFFF).to_be(true)
end)

test("lcg/same_seed_identical_sequences", function()
  local g1 = rng.LCG.new(42)
  local g2 = rng.LCG.new(42)
  for _ = 1, 10 do
    expect(g1:next_u32()).to_be(g2:next_u32())
  end
end)

test("lcg/different_seeds_different_first_values", function()
  local g1 = rng.LCG.new(1)
  local g2 = rng.LCG.new(2)
  expect(g1:next_u32()).is_not.to_be(g2:next_u32())
end)

test("lcg/next_u32_in_range", function()
  local g = rng.LCG.new(7)
  for _ = 1, 20 do
    local v = g:next_u32()
    expect(v >= 0).to_be(true)
    expect(v <= 0xFFFFFFFF).to_be(true)
  end
end)

test("lcg/next_u64_returns_64bit_value", function()
  local g = rng.LCG.new(1)
  local v = g:next_u64()
  expect(v).is_not.to_be_nil()
  expect(math.type(v) == "integer" or math.type(v) == "float").to_be(true)
end)

test("lcg/next_u64_is_deterministic", function()
  local g1 = rng.LCG.new(99)
  local g2 = rng.LCG.new(99)
  expect(g1:next_u64()).to_be(g2:next_u64())
end)

test("lcg/next_float_in_unit_interval", function()
  local g = rng.LCG.new(123)
  for _ = 1, 20 do
    local f = g:next_float()
    expect(f >= 0.0).to_be(true)
    expect(f < 1.0).to_be(true)
  end
end)

test("lcg/next_int_in_range_within_bounds", function()
  local g = rng.LCG.new(5)
  for _ = 1, 50 do
    local v = g:next_int_in_range(1, 6)
    expect(v >= 1).to_be(true)
    expect(v <= 6).to_be(true)
  end
end)

test("lcg/next_int_in_range_covers_full_range", function()
  local g = rng.LCG.new(0)
  local seen = {}
  for _ = 1, 200 do
    local v = g:next_int_in_range(0, 4)
    seen[v] = true
  end
  for idx = 0, 4 do
    expect(seen[idx]).to_be(true)
  end
end)

test("lcg/next_int_in_range_min_equals_max", function()
  local g = rng.LCG.new(3)
  for _ = 1, 10 do
    expect(g:next_int_in_range(7, 7)).to_be(7)
  end
end)

-- ============================================================================
-- Xorshift64
-- ============================================================================

test("xorshift64/first_output_seed_1", function()
  local g = rng.Xorshift64.new(1)
  expect(g:next_u32()).to_be(1082269761)
end)

test("xorshift64/second_output_seed_1", function()
  local g = rng.Xorshift64.new(1)
  g:next_u32()
  expect(g:next_u32()).to_be(201397313)
end)

test("xorshift64/third_output_seed_1", function()
  local g = rng.Xorshift64.new(1)
  g:next_u32()
  g:next_u32()
  expect(g:next_u32()).to_be(1854285353)
end)

test("xorshift64/seed_0_replaced_with_1", function()
  local g0 = rng.Xorshift64.new(0)
  local g1 = rng.Xorshift64.new(1)
  expect(g0:next_u32()).to_be(g1:next_u32())
end)

test("xorshift64/same_seed_identical_sequences", function()
  local g1 = rng.Xorshift64.new(55)
  local g2 = rng.Xorshift64.new(55)
  for _ = 1, 10 do
    expect(g1:next_u32()).to_be(g2:next_u32())
  end
end)

test("xorshift64/next_u32_in_range", function()
  local g = rng.Xorshift64.new(7)
  for _ = 1, 20 do
    local v = g:next_u32()
    expect(v >= 0).to_be(true)
    expect(v <= 0xFFFFFFFF).to_be(true)
  end
end)

test("xorshift64/next_float_in_unit_interval", function()
  local g = rng.Xorshift64.new(123)
  for _ = 1, 20 do
    local f = g:next_float()
    expect(f >= 0.0).to_be(true)
    expect(f < 1.0).to_be(true)
  end
end)

test("xorshift64/next_int_in_range_within_bounds", function()
  local g = rng.Xorshift64.new(5)
  for _ = 1, 50 do
    local v = g:next_int_in_range(1, 6)
    expect(v >= 1).to_be(true)
    expect(v <= 6).to_be(true)
  end
end)

test("xorshift64/next_int_in_range_covers_full_range", function()
  local g = rng.Xorshift64.new(2)
  local seen = {}
  for _ = 1, 200 do
    local v = g:next_int_in_range(0, 4)
    seen[v] = true
  end
  for idx = 0, 4 do
    expect(seen[idx]).to_be(true)
  end
end)

test("xorshift64/next_int_in_range_min_equals_max", function()
  local g = rng.Xorshift64.new(3)
  for _ = 1, 10 do
    expect(g:next_int_in_range(42, 42)).to_be(42)
  end
end)

test("xorshift64/next_u64_is_deterministic", function()
  local g1 = rng.Xorshift64.new(77)
  local g2 = rng.Xorshift64.new(77)
  expect(g1:next_u64()).to_be(g2:next_u64())
end)

-- ============================================================================
-- PCG32
-- ============================================================================

test("pcg32/first_output_seed_1", function()
  local g = rng.PCG32.new(1)
  expect(g:next_u32()).to_be(1412771199)
end)

test("pcg32/second_output_seed_1", function()
  local g = rng.PCG32.new(1)
  g:next_u32()
  expect(g:next_u32()).to_be(1791099446)
end)

test("pcg32/third_output_seed_1", function()
  local g = rng.PCG32.new(1)
  g:next_u32()
  g:next_u32()
  expect(g:next_u32()).to_be(124312908)
end)

test("pcg32/same_seed_identical_sequences", function()
  local g1 = rng.PCG32.new(12345)
  local g2 = rng.PCG32.new(12345)
  for _ = 1, 10 do
    expect(g1:next_u32()).to_be(g2:next_u32())
  end
end)

test("pcg32/different_seeds_different_sequences", function()
  local g1 = rng.PCG32.new(1)
  local g2 = rng.PCG32.new(2)
  expect(g1:next_u32()).is_not.to_be(g2:next_u32())
end)

test("pcg32/seed_0_is_valid", function()
  local g = rng.PCG32.new(0)
  local v = g:next_u32()
  expect(v >= 0 and v <= 0xFFFFFFFF).to_be(true)
end)

test("pcg32/next_u32_in_range", function()
  local g = rng.PCG32.new(7)
  for _ = 1, 20 do
    local v = g:next_u32()
    expect(v >= 0).to_be(true)
    expect(v <= 0xFFFFFFFF).to_be(true)
  end
end)

test("pcg32/next_float_in_unit_interval", function()
  local g = rng.PCG32.new(123)
  for _ = 1, 20 do
    local f = g:next_float()
    expect(f >= 0.0).to_be(true)
    expect(f < 1.0).to_be(true)
  end
end)

test("pcg32/next_int_in_range_within_bounds", function()
  local g = rng.PCG32.new(5)
  for _ = 1, 50 do
    local v = g:next_int_in_range(1, 6)
    expect(v >= 1).to_be(true)
    expect(v <= 6).to_be(true)
  end
end)

test("pcg32/next_int_in_range_covers_full_range", function()
  local g = rng.PCG32.new(3)
  local seen = {}
  for _ = 1, 200 do
    local v = g:next_int_in_range(0, 4)
    seen[v] = true
  end
  for idx = 0, 4 do
    expect(seen[idx]).to_be(true)
  end
end)

test("pcg32/next_int_in_range_min_equals_max", function()
  local g = rng.PCG32.new(9)
  for _ = 1, 10 do
    expect(g:next_int_in_range(100, 100)).to_be(100)
  end
end)

test("pcg32/next_u64_is_deterministic", function()
  local g1 = rng.PCG32.new(11)
  local g2 = rng.PCG32.new(11)
  expect(g1:next_u64()).to_be(g2:next_u64())
end)

test("pcg32/differs_from_lcg_same_seed", function()
  local lcg = rng.LCG.new(1)
  local pcg = rng.PCG32.new(1)
  expect(pcg:next_u32()).is_not.to_be(lcg:next_u32())
end)

os.exit(Harness.run_main(suite), true)
