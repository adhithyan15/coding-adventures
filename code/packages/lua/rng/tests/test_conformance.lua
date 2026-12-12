-- test_conformance.lua — the shared rng corpus (spec rng.md, "Conformance
-- corpus"), read from its flat form code/specs/fixtures/rng-v1/cases.txt.
--
-- The corpus pins exact outputs every language's rng package must reproduce;
-- its results come from the independent reference
-- code/scripts/rng_conformance.py. Each line is whitespace-separated:
--
--     case <id> <generator> <seed>
--     next_u32 <result>
--     next_u64 <result>
--     next_float <16 hex digits of the IEEE-754 bits>
--     next_int_in_range <min> <max> <result | error>
--     end
--
-- Runs from the tests directory. Lua integers are signed 64-bit and
-- wrap, and tonumber turns decimals beyond 2^63 into floats, so numbers are
-- parsed digit by digit with wrapping arithmetic: an unsigned 64-bit value
-- becomes the integer with the same bit pattern.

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

local CORPUS = "../../../../specs/fixtures/rng-v1/cases.txt"

-- Decimal (optionally negative) or hex text to a wrapping 64-bit integer.
local function parse(text, base)
  base = base or 10
  local negative = text:sub(1, 1) == "-"
  if negative then text = text:sub(2) end
  local n = 0
  for i = 1, #text do
    n = n * base + tonumber(text:sub(i, i), base)
  end
  if negative then n = -n end
  return n
end

local function float_bits(x)
  return (string.unpack(">i8", string.pack(">d", x)))
end

local GENERATORS = { lcg = rng.LCG, xorshift64 = rng.Xorshift64, pcg32 = rng.PCG32 }

test("rng_v1_corpus/reproduces_every_case", function()
  local file = assert(io.open(CORPUS, "r"))
  local cases, calls, g = 0, 0, nil
  for line in file:lines() do
    if line ~= "" and line:sub(1, 1) ~= "#" then
      local t = {}
      for word in line:gmatch("%S+") do t[#t + 1] = word end
      local op = t[1]
      if op == "case" then
        g = GENERATORS[t[3]].new(parse(t[4]))
        cases = cases + 1
      elseif op == "end" then
        g = nil
      elseif op == "next_u32" then
        calls = calls + 1
        expect(g:next_u32()).to_be(parse(t[2]))
      elseif op == "next_u64" then
        calls = calls + 1
        expect(g:next_u64()).to_be(parse(t[2]))
      elseif op == "next_float" then
        calls = calls + 1
        expect(float_bits(g:next_float())).to_be(parse(t[2], 16))
      elseif op == "next_int_in_range" then
        calls = calls + 1
        local lo, hi = parse(t[2]), parse(t[3])
        if t[4] == "error" then
          -- Raised before any draw, so the sequence carries on.
          expect(function() g:next_int_in_range(lo, hi) end).to_throw()
        else
          expect(g:next_int_in_range(lo, hi)).to_be(parse(t[4]))
        end
      else
        error("malformed corpus line: " .. line)
      end
    end
  end
  file:close()
  -- Guard against a truncated or empty file passing vacuously.
  expect(cases >= 27).to_be(true)
  expect(calls >= 150).to_be(true)
end)

test("range_v2_regressions/reaches_beyond_2_pow_32_for_wide_ranges", function()
  local g = rng.PCG32.new(3)
  local beyond = false
  for _ = 1, 64 do
    if g:next_int_in_range(0, 1 << 40) >= 1 << 32 then beyond = true end
  end
  expect(beyond).to_be(true)
end)

test("range_v2_regressions/covers_whole_integer_domain_without_dividing_by_zero", function()
  local g = rng.LCG.new(3)
  local negative, positive = false, false
  for _ = 1, 64 do
    local v = g:next_int_in_range(math.mininteger, math.maxinteger)
    negative = negative or v < 0
    positive = positive or v > 0
  end
  expect(negative and positive).to_be(true)
end)

test("range_v2_regressions/handles_spans_that_are_multiples_of_2_pow_32", function()
  local g = rng.Xorshift64.new(3)
  for _ = 1, 100 do
    local v = g:next_int_in_range(0, (1 << 33) - 1)
    expect(v >= 0 and v < 1 << 33).to_be(true)
  end
end)

test("range_v2_regressions/terminates_for_span_2_pow_63_plus_1", function()
  local g = rng.Xorshift64.new(3)
  for _ = 1, 100 do
    expect(g:next_int_in_range(math.mininteger, 0) <= 0).to_be(true)
  end
end)

test("range_v2_regressions/blames_caller_line_for_invalid_range", function()
  local g = rng.LCG.new(1)
  local ok, err = pcall(function()
    local v = g:next_int_in_range(2, 1) -- the line the error must name
    return v
  end)
  expect(ok).to_be(false)
  expect(err:find("test_conformance.lua:%d+:")).to_be_truthy()
  local line = debug.getinfo(1, "l").currentline - 5
  expect(err:find(":" .. line .. ":", 1, true)).to_be_truthy()
end)

test("range_v2_regressions/rejects_non_integer_or_reversed_bounds_without_drawing", function()
  local g, fresh = rng.LCG.new(9), rng.LCG.new(9)
  expect(function() g:next_int_in_range(1, 0) end).to_throw()
  expect(function() g:next_int_in_range(0.5, 2) end).to_throw()
  expect(function() g:next_int_in_range(0, 2 ^ 70) end).to_throw()
  expect(g:next_u32()).to_be(fresh:next_u32())
end)

os.exit(Harness.run_main(suite), true)
