-- test_lz78.lua — Tests for CodingAdventures.LZ78

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local lz78 = require("coding_adventures.lz78")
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

-- ─── Helpers ──────────────────────────────────────────────────────────────────

local function tokens_equal(a, b)
  if #a ~= #b then return false end
  for i = 1, #a do
    if a[i].dict_index ~= b[i].dict_index then return false end
    if a[i].next_char  ~= b[i].next_char  then return false end
  end
  return true
end

local function rt(s)
  return lz78.decompress(lz78.compress(s))
end

-- ─── TrieCursor ───────────────────────────────────────────────────────────────

test("trie-cursor/starts-at-root-with-dict-id-0", function()
  local c = lz78.TrieCursor.new()
  expect(c:at_root()).to_be(true)
  expect(c:dict_id()).to_be(0)
end)

test("trie-cursor/step-returns-false-on-empty-trie", function()
  local c = lz78.TrieCursor.new()
  expect(c:step(65)).to_be(false)
end)

test("trie-cursor/insert-then-step-finds-child", function()
  local c = lz78.TrieCursor.new()
  c:insert(65, 1)
  expect(c:step(65)).to_be(true)
  expect(c:dict_id()).to_be(1)
end)

test("trie-cursor/insert-does-not-advance-cursor", function()
  local c = lz78.TrieCursor.new()
  c:insert(65, 1)
  expect(c:at_root()).to_be(true)
end)

test("trie-cursor/reset-returns-cursor-to-root", function()
  local c = lz78.TrieCursor.new()
  c:insert(65, 1)
  c:step(65)
  c:reset()
  expect(c:at_root()).to_be(true)
end)

test("trie-cursor/step-misses-on-unknown-byte-after-insert", function()
  local c = lz78.TrieCursor.new()
  c:insert(65, 1)
  expect(c:step(66)).to_be(false)
end)

test("trie-cursor/lz78-simulation-aabcbbabc", function()
  local cursor  = lz78.TrieCursor.new()
  local next_id = 1
  local got     = {}
  local input   = "AABCBBABC"
  for i = 1, #input do
    local byte = input:byte(i)
    if not cursor:step(byte) then
      got[#got + 1] = {cursor:dict_id(), byte}
      cursor:insert(byte, next_id)
      next_id = next_id + 1
      cursor:reset()
    end
  end
  local want = {
    {0, 65}, {1, 66}, {0, 67}, {0, 66}, {4, 65}, {4, 67}
  }
  expect(#got).to_be(#want)
  for i = 1, #want do
    expect(got[i][1]).to_be(want[i][1])
    expect(got[i][2]).to_be(want[i][2])
  end
end)

-- ─── encode ───────────────────────────────────────────────────────────────────

test("encode/empty-input-produces-no-tokens", function()
  expect(#lz78.encode("")).to_be(0)
end)

test("encode/single-byte-produces-one-literal-token", function()
  local tokens = lz78.encode("A")
  expect(#tokens).to_be(1)
  expect(tokens[1].dict_index).to_be(0)
  expect(tokens[1].next_char).to_be(65)
end)

test("encode/no-repetition-all-literals", function()
  local tokens = lz78.encode("ABCDE")
  expect(#tokens).to_be(5)
  for _, tok in ipairs(tokens) do
    expect(tok.dict_index).to_be(0)
  end
end)

test("encode/aabcbbabc-produces-correct-tokens", function()
  local want = {
    {dict_index = 0, next_char = 65},
    {dict_index = 1, next_char = 66},
    {dict_index = 0, next_char = 67},
    {dict_index = 0, next_char = 66},
    {dict_index = 4, next_char = 65},
    {dict_index = 4, next_char = 67},
  }
  expect(tokens_equal(lz78.encode("AABCBBABC"), want)).to_be(true)
end)

test("encode/ababab-ends-with-flush-token", function()
  local want = {
    {dict_index = 0, next_char = 65},
    {dict_index = 0, next_char = 66},
    {dict_index = 1, next_char = 66},
    {dict_index = 3, next_char = 0},
  }
  expect(tokens_equal(lz78.encode("ABABAB"), want)).to_be(true)
end)

test("encode/all-identical-bytes-aaaaaaa", function()
  expect(#lz78.encode("AAAAAAA")).to_be(4)
end)

-- ─── decode ───────────────────────────────────────────────────────────────────

test("decode/empty-tokens-returns-empty-string", function()
  expect(lz78.decode({})).to_be("")
end)

test("decode/single-literal-token", function()
  expect(lz78.decode({{dict_index=0, next_char=65}}, 1)).to_be("A")
end)

test("decode/aabcbbabc-round-trips", function()
  local tokens = lz78.encode("AABCBBABC")
  expect(lz78.decode(tokens, 9)).to_be("AABCBBABC")
end)

test("decode/ababab-round-trips-with-original-length", function()
  local tokens = lz78.encode("ABABAB")
  expect(lz78.decode(tokens, 6)).to_be("ABABAB")
end)

-- ─── compress / decompress ────────────────────────────────────────────────────

local round_trip_cases = {
  {"empty",     ""},
  {"single",    "A"},
  {"no-rep",    "ABCDE"},
  {"identical", "AAAAAAA"},
  {"aabcbbabc", "AABCBBABC"},
  {"ababab",    "ABABAB"},
  {"hello",     "hello world"},
  {"repeated",  string.rep("ABC", 100)},
}

for _, case_ in ipairs(round_trip_cases) do
  local label, data = case_[1], case_[2]
  test("round-trip/" .. label, function()
    expect(rt(data)).to_be(data)
  end)
end

test("round-trip/binary-with-null-bytes", function()
  local data = "\0\0\0\255\255"
  expect(rt(data)).to_be(data)
end)

test("round-trip/full-byte-range-0-255", function()
  local chars = {}
  for i = 0, 255 do chars[i + 1] = string.char(i) end
  local data = table.concat(chars)
  expect(rt(data)).to_be(data)
end)

-- ─── Parameters ───────────────────────────────────────────────────────────────

test("max-dict-size/indices-never-exceed-limit", function()
  local tokens = lz78.encode("ABCABCABCABCABC", 10)
  for _, tok in ipairs(tokens) do
    expect(tok.dict_index).to_be_less_than(10)
  end
end)

test("max-dict-size/limit-1-no-dictionary-entries-added", function()
  local tokens = lz78.encode("AAAA", 1)
  for _, tok in ipairs(tokens) do
    expect(tok.dict_index).to_be(0)
  end
end)

-- ─── Wire format ──────────────────────────────────────────────────────────────

test("wire-format/compressed-size-matches-format", function()
  local data = "AB"
  local compressed = lz78.compress(data)
  local tokens = lz78.encode(data)
  expect(#compressed).to_be(8 + #tokens * 4)
end)

test("wire-format/compress-is-deterministic", function()
  local data = "hello world test"
  expect(lz78.compress(data)).to_be(lz78.compress(data))
end)

-- ─── Compression effectiveness ────────────────────────────────────────────────

test("compression-effectiveness/repetitive-data-smaller", function()
  local data = string.rep("ABC", 1000)
  expect(#lz78.compress(data)).to_be_less_than(#data)
end)

test("compression-effectiveness/all-same-byte-compresses-significantly", function()
  local data = string.rep("A", 10000)
  local compressed = lz78.compress(data)
  expect(#compressed).to_be_less_than(#data)
  expect(lz78.decompress(compressed)).to_be(data)
end)

os.exit(Harness.run_main(suite), true)
