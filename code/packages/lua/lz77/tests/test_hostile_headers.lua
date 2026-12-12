-- test_hostile_headers.lua — security regression tests
--
-- Each case is a few bytes whose header claims an enormous count or length.  An
-- implementation that looped or allocated from the claim would run for minutes
-- or exhaust memory; these tests assert bounded time and sane results, plus
-- round trips over every input of length <= 2 and a seeded random sample.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local codec = require("coding_adventures.lz77")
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

local function bin(...)
  return string.char(...)
end

local function quick(f)
  local start = os.clock()
  local ok, result = pcall(f)
  expect(os.clock() - start).to_be_less_than(10)
  return ok, result
end

test("hostile-headers/max-count-header-only", function()
  local ok, r = quick(function() return codec.decompress(bin(255, 255, 255, 255)) end)
  expect(ok).to_be(true)
  expect(r).to_be("")
end)

test("hostile-headers/count-larger-than-remaining-bytes", function()
  local d = bin(255, 255, 255, 255, 0, 0, 0, 104, 0, 0, 0, 105)
  local ok, r = quick(function() return codec.decompress(d) end)
  expect(ok).to_be(true)
  expect(r).to_be("hi")
  expect(codec.decompress(d .. bin(0, 0, 0))).to_be("hi")
end)

test("hostile-headers/count-smaller-than-remaining-bytes", function()
  expect(codec.decompress(bin(0, 0, 0, 1, 0, 0, 0, 104, 0, 0, 0, 105))).to_be("h")
end)

test("hostile-headers/invalid-offsets-stop-decoding", function()
  expect(codec.decompress(bin(0, 0, 0, 1, 0, 5, 3, 120))).to_be("")
  expect(codec.decompress(bin(0, 0, 0, 1, 0, 0, 3, 120))).to_be("")
  expect(codec.decompress(bin(0, 0, 0, 2, 0, 0, 0, 97, 0, 9, 2, 122))).to_be("a")
end)

test("hostile-headers/round-trips-every-input-len-le-2", function()
  local inputs = {""}
  for a = 0, 255 do
    inputs[#inputs + 1] = bin(a)
    for b = 0, 255 do inputs[#inputs + 1] = bin(a, b) end
  end
  for _, d in ipairs(inputs) do
    expect(codec.decompress(codec.compress(d))).to_be(d)
  end
end)

test("hostile-headers/round-trips-seeded-random-sample", function()
  math.randomseed(0x5EED)
  local alphabets = {2, 4, 16, 256}
  for i = 0, 299 do
    local n = 3 + math.random(0, 596)
    local t = {}
    for j = 1, n do t[j] = math.random(0, alphabets[(i % 4) + 1] - 1) end
    local d = string.char(table.unpack(t))
    expect(codec.decompress(codec.compress(d))).to_be(d)
  end
end)

os.exit(Harness.run_main(suite), true)
