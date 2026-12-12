-- test_hostile_headers.lua — security regression tests
--
-- Each case is a few bytes whose header claims an enormous count or length.  An
-- implementation that looped or allocated from the claim would run for minutes
-- or exhaust memory; these tests assert bounded time and sane results, plus
-- round trips over every input of length <= 2 and a seeded random sample.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local codec = require("coding_adventures.lzss")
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

local function u32(n)
  return string.char((n >> 24) & 255, (n >> 16) & 255, (n >> 8) & 255, n & 255)
end

local function hdr(len, blocks)
  return u32(len) .. u32(blocks)
end

local function quick(f)
  local start = os.clock()
  local ok, result = pcall(f)
  expect(os.clock() - start).to_be_less_than(10)
  return ok, result
end

test("hostile-headers/max-header-only", function()
  local ok, r = quick(function() return codec.decompress(string.rep("\255", 8)) end)
  expect(ok).to_be(true)
  expect(r).to_be("")
end)

test("hostile-headers/max-length-with-one-literal", function()
  local ok, r = quick(function() return codec.decompress(hdr(0xFFFFFFFF, 1) .. bin(0, 120)) end)
  expect(ok).to_be(true)
  expect(r).to_be("x")
end)

test("hostile-headers/block-count-larger-than-remaining-bytes", function()
  local ok, r = quick(function() return codec.decompress(hdr(2, 0xFFFFFFFF) .. bin(0, 104, 105)) end)
  expect(ok).to_be(true)
  expect(r).to_be("hi")
end)

test("hostile-headers/length-inconsistent-with-tokens", function()
  expect(codec.decompress(hdr(1, 1) .. bin(0, 104, 105))).to_be("h")
end)

test("hostile-headers/invalid-match-offsets-are-skipped", function()
  expect(codec.decompress(hdr(100, 1) .. bin(1, 0, 0, 5))).to_be("")
  expect(codec.decompress(hdr(100, 1) .. bin(1, 255, 255, 255))).to_be("")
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
