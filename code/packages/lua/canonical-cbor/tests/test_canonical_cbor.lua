-- ============================================================================
-- Tests for coding_adventures.canonical_cbor (CBR01).
--
-- Runs directly under Lua 5.4 via `coding_adventures.test_bootstrap` (TAP v14).
--
-- Knuth-style literate test suite covering:
-- 1. Value model, constructors, type safety, and defensive immutability.
-- 2. Error diagnostics and clean code (all 14 closed error IDs).
-- 3. Convenience wrappers and atomic rollback.
-- 4. Shared CBR01 conformance corpus (all 55 cases from cases.json).
-- 5. Non-minimal integer header widening across major types 0..6.
-- 6. DecodeMapSpans accuracy, 0-based offset verification, and CBR01 invariant.
-- 7. 7-class Lua CVE Resilience Showcase:
--    CVE-1: Lua 5.4 64-bit 0xFFFFFFFFFFFFFFFF == -1 signed-comparison bypass.
--    CVE-2: Pre-allocation OOM bomb defense.
--    CVE-3: Deep nesting recursion exhaustion (depth 128 vs 129).
--    CVE-4: Canonical length-first map key ordering & duplicate key defense.
--    CVE-5: UTF-8 overlong and surrogate smuggling defense.
--    CVE-6: Trailing-byte smuggling and metatable TOCTOU spoofing.
--    CVE-7: Secret payload reflection leak defense & SpannedMapEntry redaction.
-- 8. Deterministic PRNG round-trip and map-permutation property tests.
-- 9. Natural encode-too-large buffer overflow trigger.
-- 10. 10,000-iteration adversarial byte-mutation fuzzing loop.
-- ============================================================================

package.path = "./?.lua;../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local tb = require("coding_adventures.test_bootstrap")
local expect = tb.Expect.expect
local Harness = tb.Harness
local Verdict = tb.Verdict

local cbor = require("coding_adventures.canonical_cbor")
local constants = cbor.constants
local messages = cbor.messages
local types = require("coding_adventures.canonical_cbor.types")
local codec = require("coding_adventures.canonical_cbor.codec")
local corpus = require("corpus")

local hex_to_bytes = corpus.hex_to_bytes
local bytes_to_hex = corpus.bytes_to_hex

local function build_nested_array(n)
  local cur = cbor.CborArray({})
  for _ = 1, n do
    cur = cbor.CborArray({ cur })
  end
  return cur
end

local function build_nested_array_wire(n)
  return string.rep("\x81", n) .. "\x80"
end

local function make_prng(seed)
  local state = seed
  local function next_u32()
    state = (state * 1664525 + 1013904223) & 0xFFFFFFFF
    return state
  end
  local function next_int(max)
    return next_u32() % max
  end
  local function next_u64()
    local hi = next_u32()
    local lo = next_u32()
    return (hi << 32) | lo
  end
  local function next_bytes(len)
    local t = {}
    for i = 1, len do
      t[i] = string.char(next_int(256))
    end
    return table.concat(t)
  end
  return {
    next_u32 = next_u32,
    next_int = next_int,
    next_u64 = next_u64,
    next_bytes = next_bytes,
  }
end

local suite = Harness.Suite.new()

-- =========================================================================
-- 1. Value Model, Constructors, Type Safety, and Immutability
-- =========================================================================

suite:add("values/cbor-unsigned-constructor-equality-and-immutability", function()
  local u = cbor.CborUnsigned(42)
  expect(u.kind).to_be("unsigned")
  expect(u.value).to_be(42)
  expect(tostring(u)).to_be("CborUnsigned(42)")

  local u2 = cbor.CborUnsigned(42)
  expect(u == u2).to_be(true)
  expect(u == cbor.CborUnsigned(43)).to_be(false)

  -- Read-only metatable:
  expect(getmetatable(u)).to_be(false)
  local ok = pcall(function() u.value = 99 end)
  expect(ok).to_be(false)

  -- Reject non-integers and floats:
  expect(function() cbor.CborUnsigned(1.0) end).to_throw()
  expect(function() cbor.CborUnsigned("42") end).to_throw()
  expect(function() cbor.CborUnsigned(nil) end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-negative-constructor-equality-and-immutability", function()
  local n = cbor.CborNegative(41) -- represents -42
  expect(n.kind).to_be("negative")
  expect(n.value).to_be(41)
  expect(tostring(n)).to_be("CborNegative(41)")

  local n2 = cbor.CborNegative(41)
  expect(n == n2).to_be(true)
  expect(n == cbor.CborNegative(42)).to_be(false)

  expect(getmetatable(n)).to_be(false)
  expect(function() n.value = 0 end).to_throw()
  expect(function() cbor.CborNegative(1.5) end).to_throw()
  expect(function() cbor.CborNegative(nil) end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-bytes-constructor-equality-and-immutability", function()
  local b = cbor.CborBytes("\x01\x02\x03")
  expect(b.kind).to_be("bytes")
  expect(b.bytes).to_be("\x01\x02\x03")
  expect(tostring(b)).to_be("CborBytes(#3)")

  -- From integer array:
  local b_arr = cbor.CborBytes({ 1, 2, 3 })
  expect(b == b_arr).to_be(true)

  expect(getmetatable(b)).to_be(false)
  expect(function() b.bytes = "other" end).to_throw()
  expect(function() cbor.CborBytes(123) end).to_throw()
  expect(function() cbor.CborBytes({ -1 }) end).to_throw()
  expect(function() cbor.CborBytes({ 256 }) end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-text-constructor-strict-utf8-and-immutability", function()
  local t = cbor.CborText("hello")
  expect(t.kind).to_be("text")
  expect(t.text).to_be("hello")
  expect(t == cbor.CborText("hello")).to_be(true)
  expect(t == cbor.CborText("world")).to_be(false)

  expect(getmetatable(t)).to_be(false)
  expect(function() t.text = "bye" end).to_throw()
  expect(function() cbor.CborText(123) end).to_throw()
  -- Invalid UTF-8:
  expect(function() cbor.CborText("\xFF") end).to_throw()
  expect(function() cbor.CborText("\xED\xA0\x80") end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-array-constructor-equality-and-immutability", function()
  local arr = cbor.CborArray({ cbor.CborUnsigned(1), cbor.CborBool(true) })
  expect(arr.kind).to_be("array")
  expect(#arr.items).to_be(2)
  expect(tostring(arr)).to_be("CborArray(#2)")

  local arr2 = cbor.CborArray({ cbor.CborUnsigned(1), cbor.CborBool(true) })
  expect(arr == arr2).to_be(true)
  expect(arr == cbor.CborArray({ cbor.CborUnsigned(1) })).to_be(false)

  expect(getmetatable(arr)).to_be(false)
  expect(function() arr.items = {} end).to_throw()
  expect(function() arr.items[1] = cbor.CborNull() end).to_throw()

  -- Reject non-CBOR items:
  expect(function() cbor.CborArray({ 123 }) end).to_throw()
  expect(function() cbor.CborArray({ "raw string" }) end).to_throw()
  expect(function() cbor.CborArray("not a table") end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-map-entry-and-cbor-map-constructor", function()
  local entry = cbor.CborMapEntry(cbor.CborText("k"), cbor.CborUnsigned(1))
  expect(entry.kind).to_be("map_entry")
  expect(entry.key == cbor.CborText("k")).to_be(true)
  expect(entry.value == cbor.CborUnsigned(1)).to_be(true)
  expect(entry == cbor.CborMapEntry(cbor.CborText("k"), cbor.CborUnsigned(1))).to_be(true)

  local map_val = cbor.CborMap({ entry })
  expect(map_val.kind).to_be("map")
  expect(#map_val.entries).to_be(1)
  expect(tostring(map_val)).to_be("CborMap(#1)")

  expect(getmetatable(entry)).to_be(false)
  expect(getmetatable(map_val)).to_be(false)
  expect(function() entry.key = cbor.CborNull() end).to_throw()
  expect(function() map_val.entries = {} end).to_throw()

  -- Reject invalid items:
  expect(function() cbor.CborMapEntry("raw", cbor.CborNull()) end).to_throw()
  expect(function() cbor.CborMapEntry(cbor.CborNull(), "raw") end).to_throw()
  expect(function() cbor.CborMap({ "not an entry" }) end).to_throw()
  return Verdict.pass()
end)

suite:add("values/cbor-tag-bool-and-null-constructors", function()
  local tag = cbor.CborTag(24, cbor.CborUnsigned(100))
  expect(tag.kind).to_be("tag")
  expect(tag.tag).to_be(24)
  expect(tag.value == cbor.CborUnsigned(100)).to_be(true)
  expect(tostring(tag)).to_be("CborTag(24, CborUnsigned(100))")
  expect(tag == cbor.CborTag(24, cbor.CborUnsigned(100))).to_be(true)

  local b_t = cbor.CborBool(true)
  local b_f = cbor.CborBool(false)
  expect(b_t.kind).to_be("boolean")
  expect(b_t.value).to_be(true)
  expect(b_f.value).to_be(false)
  expect(b_t == b_f).to_be(false)

  local null_val = cbor.CborNull()
  expect(null_val.kind).to_be("null")
  expect(tostring(null_val)).to_be("CborNull")
  expect(null_val == cbor.CborNull()).to_be(true)

  expect(function() cbor.CborTag(24.5, cbor.CborNull()) end).to_throw()
  expect(function() cbor.CborTag(24, "raw") end).to_throw()
  expect(function() cbor.CborBool("true") end).to_throw()
  return Verdict.pass()
end)

suite:add("values/span-and-spanned-map-entry-redaction", function()
  local span = cbor.Span(10, 25)
  expect(span.start).to_be(10)
  expect(span.finish).to_be(25)
  expect(span:length()).to_be(15)
  expect(tostring(span)).to_be("[10, 25)")
  expect(span == cbor.Span(10, 25)).to_be(true)

  local spanned = cbor.SpannedMapEntry(cbor.CborText("secret_key"), cbor.CborText("secret_val"), span)
  expect(spanned.key == cbor.CborText("secret_key")).to_be(true)
  expect(spanned.value == cbor.CborText("secret_val")).to_be(true)
  expect(spanned.value_span == span).to_be(true)
  expect(spanned == cbor.SpannedMapEntry(cbor.CborText("secret_key"), cbor.CborText("secret_val"), span)).to_be(true)

  -- Redaction check:
  local rep = tostring(spanned)
  expect(rep:find("secret_key", 1, true)).to_be_nil()
  expect(rep:find("secret_val", 1, true)).to_be_nil()
  expect(rep:find("<redacted>", 1, true) ~= nil).to_be(true)

  expect(getmetatable(span)).to_be(false)
  expect(getmetatable(spanned)).to_be(false)
  expect(function() cbor.Span(-1, 5) end).to_throw()
  expect(function() cbor.Span(5, 3) end).to_throw()
  return Verdict.pass()
end)

suite:add("values/decode-map-spans-result-constructors", function()
  local res_non_map = cbor.DecodeMapSpansResult.non_map()
  expect(res_non_map:is_map()).to_be(false)
  expect(res_non_map.entries).to_be_nil()
  expect(tostring(res_non_map)).to_be("DecodeMapSpansResult.non_map()")

  local entry = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(true), cbor.Span(0, 1))
  local res_map = cbor.DecodeMapSpansResult.map({ entry })
  expect(res_map:is_map()).to_be(true)
  expect(#res_map.entries).to_be(1)
  expect(res_map.entries[1] == entry).to_be(true)
  expect(tostring(res_map)).to_be("DecodeMapSpansResult.map(#1)")

  expect(getmetatable(res_map)).to_be(false)
  expect(getmetatable(res_non_map)).to_be(false)
  expect(function() res_map.entries = nil end).to_throw()
  expect(function() cbor.DecodeMapSpansResult.map({ "not spanned" }) end).to_throw()
  return Verdict.pass()
end)

-- =========================================================================
-- 2. Error Diagnostics & Clean Code (All 14 Closed Error IDs)
-- =========================================================================

suite:add("errors/provides-all-14-closed-payload-blind-diagnostics", function()
  local expected_ids = {
    "unexpected-eof",
    "trailing-bytes",
    "reserved",
    "indefinite",
    "non-minimal-integer",
    "invalid-utf8",
    "non-canonical-map-order",
    "unsupported-simple",
    "float-not-supported",
    "too-deep",
    "length-too-large",
    "duplicate-map-key",
    "encode-too-deep",
    "encode-too-large",
  }

  expect(messages.REDACTED_PLACEHOLDER).to_be("<redacted>")

  for _, id in ipairs(expected_ids) do
    expect(messages.is_valid_id(id)).to_be(true)
    local msg = messages.message_for(id)
    expect(msg:find("^canonical%-cbor: ") ~= nil).to_be(true)

    local err = cbor.CborError(id)
    expect(err.id).to_be(id)
    expect(err.message).to_be(msg)
    expect(tostring(err)).to_be(msg)

    local err_same = cbor.CborError(id)
    expect(err == err_same).to_be(true)
  end

  -- Unknown ID error:
  expect(function() messages.message_for("unknown-id") end).to_throw()
  return Verdict.pass()
end)

-- =========================================================================
-- 3. Convenience Wrappers & Atomic Rollback
-- =========================================================================

suite:add("wrappers/encode-and-encode-into-match-checked-counterparts", function()
  local val = cbor.CborUnsigned(123)
  local enc1 = cbor.encode_checked(val)
  local enc2 = cbor.encode(val)
  expect(enc2).to_be(enc1)

  local dst1 = {}
  cbor.encode_into_checked(val, dst1)
  expect(#dst1).to_be(1)
  expect(dst1[1]).to_be(enc1)

  local dst2 = {}
  cbor.encode_into(val, dst2)
  expect(#dst2).to_be(1)
  expect(dst2[1]).to_be(enc1)

  -- Reject non-table or metatable dst:
  expect(function() cbor.encode_into_checked(val, "not table") end).to_throw()
  local spoofed = setmetatable({}, { __newindex = function() end })
  expect(function() cbor.encode_into_checked(val, spoofed) end).to_throw()
  return Verdict.pass()
end)

suite:add("wrappers/atomic-rollback-of-dst-table-on-encoding-failure", function()
  local dst = { "initial_payload" }
  local bad_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborText("key"), cbor.CborUnsigned(1)),
    cbor.CborMapEntry(cbor.CborText("key"), cbor.CborUnsigned(2)),
  })

  local ok, err = pcall(function()
    cbor.encode_into_checked(bad_map, dst)
  end)
  expect(ok).to_be(false)
  expect(err.id).to_be("duplicate-map-key")
  expect(#dst).to_be(1)
  expect(dst[1]).to_be("initial_payload")
  return Verdict.pass()
end)

-- =========================================================================
-- 4. Shared CBR01 Conformance Corpus (cases.json)
-- =========================================================================

local doc = corpus.load_corpus()

suite:add("corpus/verifies-fixture-profile-and-case-count", function()
  expect(doc.profile).to_be("rfc8949-section-4.2.3-length-first")
  expect(#doc.cases).to_be(55)
  return Verdict.pass()
end)

for _, cs in ipairs(doc.cases) do
  suite:add("corpus/" .. cs.id .. "-" .. cs.operation, function()
    local op = cs.operation
    local input = cs.input
    local expected = cs.expected

    if op == "round-trip" then
      local in_bytes = hex_to_bytes(input)
      local val = cbor.decode(in_bytes)
      local out_bytes = cbor.encode_checked(val)
      expect(bytes_to_hex(out_bytes)).to_be(expected)
      local val2 = cbor.decode(out_bytes)
      expect(val == val2).to_be(true)

    elseif op == "encode-map" then
      local entries = {}
      for pair in input:gmatch("[^;]+") do
        local k_hex, v_hex = pair:match("^([^=]+)=([^=]+)$")
        local k = cbor.decode(hex_to_bytes(k_hex))
        local v = cbor.decode(hex_to_bytes(v_hex))
        entries[#entries + 1] = cbor.CborMapEntry(k, v)
      end
      local map_val = cbor.CborMap(entries)
      local out_bytes = cbor.encode_checked(map_val)
      expect(bytes_to_hex(out_bytes)).to_be(expected)

    elseif op == "generated-round-trip" then
      if input == "nested-array:128" then
        local val = build_nested_array(128)
        local wire = build_nested_array_wire(128)
        local enc = cbor.encode_checked(val)
        expect(enc).to_be(wire)
        local dec = cbor.decode(wire)
        expect(val == dec).to_be(true)
      elseif input == "bytes-repeat:1048571:00" then
        local payload = string.rep("\x00", 1048571)
        local val = cbor.CborBytes(payload)
        local enc = cbor.encode_checked(val)
        expect(#enc).to_be(1048576)
        local dec = cbor.decode(enc)
        expect(val == dec).to_be(true)
      else
        error("unknown generated-round-trip input: " .. tostring(input), 0)
      end

    elseif op == "decode-error" then
      local wire
      if input == "nested-array-wire:129" then
        wire = build_nested_array_wire(129)
      else
        wire = hex_to_bytes(input)
      end
      local ok, err = pcall(function()
        cbor.decode(wire)
      end)
      expect(ok).to_be(false)
      expect(err.id).to_be(expected)
      expect(err.message:find("^canonical%-cbor: ") ~= nil).to_be(true)

    elseif op == "encode-error" then
      local val
      if input == "duplicate-map-key" then
        val = cbor.CborMap({
          cbor.CborMapEntry(cbor.CborText("dup"), cbor.CborUnsigned(1)),
          cbor.CborMapEntry(cbor.CborText("dup"), cbor.CborUnsigned(2)),
        })
      elseif input == "nested-array:129" then
        val = build_nested_array(129)
      elseif input == "bytes-repeat:1048572:00" then
        val = cbor.CborBytes(string.rep("\x00", 1048572))
      else
        error("unknown encode-error input: " .. tostring(input), 0)
      end
      local ok, err = pcall(function()
        cbor.encode_checked(val)
      end)
      expect(ok).to_be(false)
      expect(err.id).to_be(expected)
      expect(err.message:find("^canonical%-cbor: ") ~= nil).to_be(true)

    else
      error("unknown operation: " .. tostring(op), 0)
    end
    return Verdict.pass()
  end)
end

-- =========================================================================
-- 5. Non-Minimal Header Widening Rejection Across Major Types
-- =========================================================================

suite:add("non-minimal/rejects-widened-headers-across-major-types-0-to-6", function()
  for major = 0, 6 do
    local major_shift = major << 5

    -- 1-byte widening for value 23 (info code 24):
    local payload_23 = ""
    if major == 2 or major == 3 then
      payload_23 = string.rep("\x00", 23)
    elseif major == 4 then
      payload_23 = string.rep("\xF6", 23)
    elseif major == 5 then
      payload_23 = string.rep("\xF6", 46)
    elseif major == 6 then
      payload_23 = "\x00"
    end
    local wire_1 = string.char(major_shift | 24, 23) .. payload_23
    local ok1, err1 = pcall(cbor.decode, wire_1)
    expect(ok1).to_be(false)
    expect(err1.id).to_be("non-minimal-integer")

    -- 2-byte widening for value 255 (info code 25):
    local payload_255 = ""
    if major == 2 or major == 3 then
      payload_255 = string.rep("\x00", 255)
    elseif major == 4 then
      payload_255 = string.rep("\xF6", 255)
    elseif major == 5 then
      payload_255 = string.rep("\xF6", 510)
    elseif major == 6 then
      payload_255 = "\x00"
    end
    local wire_2 = string.char(major_shift | 25, 0x00, 0xFF) .. payload_255
    local ok2, err2 = pcall(cbor.decode, wire_2)
    expect(ok2).to_be(false)
    expect(err2.id).to_be("non-minimal-integer")

    -- 4-byte widening for value 65535 (info code 26):
    local wire_4 = string.char(major_shift | 26, 0x00, 0x00, 0xFF, 0xFF)
    local ok4, err4 = pcall(cbor.decode, wire_4)
    expect(ok4).to_be(false)
    expect(err4.id).to_be("non-minimal-integer")

    -- 8-byte widening for value 4294967295 (info code 27):
    local wire_8 = string.char(major_shift | 27, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF)
    local ok8, err8 = pcall(cbor.decode, wire_8)
    expect(ok8).to_be(false)
    expect(err8.id).to_be("non-minimal-integer")
  end
  return Verdict.pass()
end)

-- =========================================================================
-- 6. DecodeMapSpans Accuracy & Pass-Through Invariant
-- =========================================================================

suite:add("spans/extracts-exact-0-based-spans-matching-slices", function()
  local wire = hex_to_bytes("a26161016162820304")
  local res = cbor.decode_map_spans(wire)
  expect(res:is_map()).to_be(true)
  local entries = res.entries
  expect(#entries).to_be(2)

  local e1 = entries[1]
  expect(e1.key == cbor.CborText("a")).to_be(true)
  expect(e1.value == cbor.CborUnsigned(1)).to_be(true)
  expect(e1.value_span.start).to_be(3)
  expect(e1.value_span.finish).to_be(4)
  local slice1 = string.sub(wire, e1.value_span.start + 1, e1.value_span.finish)
  expect(slice1).to_be(cbor.encode_checked(e1.value))

  local e2 = entries[2]
  expect(e2.key == cbor.CborText("b")).to_be(true)
  expect(e2.value == cbor.CborArray({ cbor.CborUnsigned(3), cbor.CborUnsigned(4) })).to_be(true)
  expect(e2.value_span.start).to_be(6)
  expect(e2.value_span.finish).to_be(9)
  local slice2 = string.sub(wire, e2.value_span.start + 1, e2.value_span.finish)
  expect(slice2).to_be(cbor.encode_checked(e2.value))
  return Verdict.pass()
end)

suite:add("spans/handles-non-map-root-items-cleanly", function()
  local res1 = cbor.decode_map_spans(hex_to_bytes("01"))
  expect(res1:is_map()).to_be(false)

  local res2 = cbor.decode_map_spans(hex_to_bytes("820102"))
  expect(res2:is_map()).to_be(false)
  return Verdict.pass()
end)

suite:add("spans/rejects-invalid-wire-inputs-and-headers", function()
  local ok_e, err_e = pcall(cbor.decode_map_spans, "")
  expect(ok_e).to_be(false)
  expect(err_e.id).to_be("unexpected-eof")

  local ok_o, err_o = pcall(cbor.decode_map_spans, hex_to_bytes("a2616202616101"))
  expect(ok_o).to_be(false)
  expect(err_o.id).to_be("non-canonical-map-order")

  local ok_t, err_t = pcall(cbor.decode_map_spans, hex_to_bytes("a1616101ff"))
  expect(ok_t).to_be(false)
  expect(err_t.id).to_be("trailing-bytes")

  local ok_i, err_i = pcall(cbor.decode_map_spans, hex_to_bytes("bf616101ff"))
  expect(ok_i).to_be(false)
  expect(err_i.id).to_be("indefinite")

  local ok_m, err_m = pcall(cbor.decode_map_spans, hex_to_bytes("b800"))
  expect(ok_m).to_be(false)
  expect(err_m.id).to_be("non-minimal-integer")

  local ok_r, err_r = pcall(cbor.decode_map_spans, hex_to_bytes("bc"))
  expect(ok_r).to_be(false)
  expect(err_r.id).to_be("reserved")
  return Verdict.pass()
end)

suite:add("spans/verifies-cbr01-pass-through-invariant-for-large-slices", function()
  local big_bytes = string.rep("\x55", 1048580)
  local val_wire = string.char(0x5A, 0x00, 0x10, 0x00, 0x04) .. big_bytes
  local key_wire = "\x61\x61" -- text "a"
  local full_wire = "\xA1" .. key_wire .. val_wire

  local res = cbor.decode_map_spans(full_wire)
  expect(res:is_map()).to_be(true)
  expect(#res.entries).to_be(1)
  local span = res.entries[1].value_span
  expect(span.start).to_be(#full_wire - #val_wire)
  expect(span.finish).to_be(#full_wire)
  return Verdict.pass()
end)

-- =========================================================================
-- 7. 7-Class Lua CVE Resilience Showcase
-- =========================================================================

suite:add("cve/cve-1-signed-comparison-bypass", function()
  local overflow_wires = {
    hex_to_bytes("5bffffffffffffffff"),
    hex_to_bytes("7bffffffffffffffff"),
    hex_to_bytes("9bffffffffffffffff"),
    hex_to_bytes("bbffffffffffffffff"),
    hex_to_bytes("ba40000001"),
  }
  for _, vec in ipairs(overflow_wires) do
    local ok, err = pcall(cbor.decode, vec)
    expect(ok).to_be(false)
    expect(err.id).to_be("length-too-large")
  end

  local u_max = cbor.CborUnsigned(-1)
  local enc = cbor.encode_checked(u_max)
  expect(bytes_to_hex(enc)).to_be("1bffffffffffffffff")
  local dec = cbor.decode(enc)
  expect(u_max == dec).to_be(true)
  return Verdict.pass()
end)

suite:add("cve/cve-2-pre-allocation-oom-bomb-defense", function()
  local oom_vectors = {
    hex_to_bytes("9a3b9aca00"),
    hex_to_bytes("ba3b9aca00"),
    hex_to_bytes("5a05f5e100"),
    hex_to_bytes("7a05f5e100"),
  }
  for _, vec in ipairs(oom_vectors) do
    local ok, err = pcall(cbor.decode, vec)
    expect(ok).to_be(false)
    expect(err.id).to_be("length-too-large")
  end
  return Verdict.pass()
end)

suite:add("cve/cve-3-deep-nesting-recursion-exhaustion-defense", function()
  local val_128 = build_nested_array(128)
  local wire_128 = build_nested_array_wire(128)
  expect(cbor.encode_checked(val_128)).to_be(wire_128)
  expect(cbor.decode(wire_128) == val_128).to_be(true)

  local wire_129 = build_nested_array_wire(129)
  local ok_dec, err_dec = pcall(cbor.decode, wire_129)
  expect(ok_dec).to_be(false)
  expect(err_dec.id).to_be("too-deep")

  local val_129 = build_nested_array(129)
  local ok_enc, err_enc = pcall(cbor.encode_checked, val_129)
  expect(ok_enc).to_be(false)
  expect(err_enc.id).to_be("encode-too-deep")
  return Verdict.pass()
end)

suite:add("cve/cve-4-canonical-map-key-ordering-and-duplicate-key-defense", function()
  local ok_min, err_min = pcall(cbor.decode, hex_to_bytes("1800"))
  expect(ok_min).to_be(false)
  expect(err_min.id).to_be("non-minimal-integer")

  local ok_ord, err_ord = pcall(cbor.decode, hex_to_bytes("a2616201616102"))
  expect(ok_ord).to_be(false)
  expect(err_ord.id).to_be("non-canonical-map-order")

  local ok_dup, err_dup = pcall(cbor.decode, hex_to_bytes("a2616101616102"))
  expect(ok_dup).to_be(false)
  expect(err_dup.id).to_be("non-canonical-map-order")

  local dup_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborText("role"), cbor.CborText("guest")),
    cbor.CborMapEntry(cbor.CborText("role"), cbor.CborText("admin")),
  })
  local ok_enc, err_enc = pcall(cbor.encode_checked, dup_map)
  expect(ok_enc).to_be(false)
  expect(err_enc.id).to_be("duplicate-map-key")
  return Verdict.pass()
end)

suite:add("cve/cve-5-utf8-overlong-and-surrogate-smuggling-defense", function()
  local smuggling_vectors = {
    hex_to_bytes("62c080"),
    hex_to_bytes("63e080af"),
    hex_to_bytes("64f08080af"),
    hex_to_bytes("63eda080"),
    hex_to_bytes("63edbfbf"),
    hex_to_bytes("61ff"),
  }
  for _, vec in ipairs(smuggling_vectors) do
    local ok, err = pcall(cbor.decode, vec)
    expect(ok).to_be(false)
    expect(err.id).to_be("invalid-utf8")
  end

  expect(function() cbor.CborText("\xED\xA0\x80") end).to_throw()
  expect(function() cbor.CborText("\xFF") end).to_throw()

  local emoji = "🚀"
  local t_emoji = cbor.CborText(emoji)
  local enc_emoji = cbor.encode_checked(t_emoji)
  expect(cbor.decode(enc_emoji) == t_emoji).to_be(true)
  return Verdict.pass()
end)

suite:add("cve/cve-6-trailing-byte-smuggling-and-metatable-toctou", function()
  local valid_wire = hex_to_bytes("01")
  local smuggled = valid_wire .. "\xDE\xAD\xBE\xEF"
  local ok_trail, err_trail = pcall(cbor.decode, smuggled)
  expect(ok_trail).to_be(false)
  expect(err_trail.id).to_be("trailing-bytes")

  local spoofed = setmetatable({ 1, 2, 3 }, {
    __index = function() return 99 end,
    __len = function() return 100 end,
  })
  expect(function() cbor.CborArray(spoofed) end).to_throw()
  expect(function() cbor.CborMap(spoofed) end).to_throw()
  expect(function() cbor.CborBytes(spoofed) end).to_throw()
  expect(function() cbor.decode(spoofed) end).to_throw()
  expect(function() cbor.encode_into_checked(cbor.CborNull(), spoofed) end).to_throw()
  return Verdict.pass()
end)

suite:add("cve/cve-7-secret-payload-reflection-leak-and-redaction", function()
  local secret_token = "SECRET_API_TOKEN_XYZ_12345"
  local bad_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborText(secret_token), cbor.CborUnsigned(1)),
    cbor.CborMapEntry(cbor.CborText(secret_token), cbor.CborUnsigned(2)),
  })

  local ok, err = pcall(cbor.encode_checked, bad_map)
  expect(ok).to_be(false)
  local msg = err.message
  expect(msg:find(secret_token, 1, true)).to_be_nil()
  expect(msg:find("^canonical%-cbor: ") ~= nil).to_be(true)

  local spanned = cbor.SpannedMapEntry(
    cbor.CborText(secret_token),
    cbor.CborText("PASSWORD_HASH_DO_NOT_PRINT"),
    cbor.Span(0, 10)
  )
  local rep = tostring(spanned)
  expect(rep:find(secret_token, 1, true)).to_be_nil()
  expect(rep:find("PASSWORD_HASH_DO_NOT_PRINT", 1, true)).to_be_nil()
  expect(rep:find("<redacted>", 1, true) ~= nil).to_be(true)
  return Verdict.pass()
end)

-- =========================================================================
-- 8. Deterministic Property Tests, Overflow, and Fuzzing
-- =========================================================================

suite:add("fuzz/preserves-round-trip-equality-under-prng-500", function()
  local prng = make_prng(12345)
  for _ = 1, 500 do
    local type_choice = prng.next_int(7)
    local val
    if type_choice == 0 then
      val = cbor.CborUnsigned(prng.next_u64())
    elseif type_choice == 1 then
      val = cbor.CborNegative(prng.next_u64())
    elseif type_choice == 2 then
      val = cbor.CborBytes(prng.next_bytes(prng.next_int(32)))
    elseif type_choice == 3 then
      val = cbor.CborText("text_" .. prng.next_u32())
    elseif type_choice == 4 then
      val = cbor.CborArray({
        cbor.CborUnsigned(prng.next_int(100)),
        cbor.CborBool(prng.next_int(2) == 1),
        cbor.CborNull(),
      })
    elseif type_choice == 5 then
      val = cbor.CborTag(prng.next_int(100), cbor.CborUnsigned(prng.next_int(1000)))
    else
      val = cbor.CborBool(prng.next_int(2) == 0)
    end

    local encoded = cbor.encode_checked(val)
    expect(#encoded).to_be_less_than_or_equal(constants.MAX_ENCODED_BYTES)
    local decoded = cbor.decode(encoded)
    expect(val == decoded).to_be(true)
    local re_encoded = cbor.encode_checked(decoded)
    expect(re_encoded).to_be(encoded)
  end
  return Verdict.pass()
end)

suite:add("fuzz/triggers-natural-buffer-overflow-encode-too-large", function()
  local payload = string.rep("\x00", constants.MAX_ENCODED_BYTES - 6)
  local val = cbor.CborArray({
    cbor.CborBytes(payload),
    cbor.CborNull(),
  })
  local ok, err = pcall(cbor.encode_checked, val)
  expect(ok).to_be(false)
  expect(err.id).to_be("encode-too-large")
  return Verdict.pass()
end)

suite:add("fuzz/survives-10000-iteration-adversarial-mutation-loop", function()
  local prng = make_prng(99999)
  local iters = 10000
  for _ = 1, iters do
    local len = prng.next_int(64)
    local raw = prng.next_bytes(len)

    local ok, res = pcall(cbor.decode, raw)
    if ok then
      if #raw > constants.MAX_ENCODED_BYTES then
        local ok_e, err_e = pcall(cbor.encode_checked, res)
        expect(ok_e).to_be(false)
        expect(err_e.id).to_be("encode-too-large")
      else
        local re_enc = cbor.encode_checked(res)
        expect(re_enc).to_be(raw)
        local res2 = cbor.decode(re_enc)
        expect(res == res2).to_be(true)
      end
    else
      expect(res.message:find("^canonical%-cbor: ") ~= nil).to_be(true)
      expect(messages.is_valid_id(res.id)).to_be(true)
    end
  end
  return Verdict.pass()
end)

-- =========================================================================
-- 9. Exhaustive Coverage of Equality, Immutability, and Defensive Branches
-- =========================================================================

suite:add("coverage/immutability-on-all-module-exports", function()
  local types_mod = require("coding_adventures.canonical_cbor.types")
  local codec_mod = require("coding_adventures.canonical_cbor.codec")

  expect(function() constants.NEW_KEY = 1 end).to_throw()
  expect(function() messages.NEW_KEY = 1 end).to_throw()
  expect(function() messages.ERROR_MESSAGES["foo"] = "bar" end).to_throw()
  expect(function() types_mod.NEW_KEY = 1 end).to_throw()
  expect(function() codec_mod.NEW_KEY = 1 end).to_throw()
  expect(function() cbor.NEW_KEY = 1 end).to_throw()
  expect(function() cbor.DecodeMapSpansResult.NEW_KEY = 1 end).to_throw()
  return Verdict.pass()
end)

suite:add("coverage/span-methods-and-equality-edge-cases", function()
  local s1 = cbor.Span(0, 10)
  local s2 = cbor.Span(0, 10)
  local s3 = cbor.Span(0, 11)
  local s4 = cbor.Span(1, 10)

  expect(s1:length()).to_be(10)
  expect(s1 == s2).to_be(true)
  expect(s1 == s3).to_be(false)
  expect(s1 == s4).to_be(false)
  expect(s1 == "not a span").to_be(false)

  local seen_keys = {}
  for k, v in pairs(s1) do
    seen_keys[k] = v
  end
  expect(seen_keys.start).to_be(0)
  expect(seen_keys.finish).to_be(10)
  return Verdict.pass()
end)

suite:add("coverage/spanned-map-entry-equality-edge-cases", function()
  local e1 = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(true), cbor.Span(0, 1))
  local e2 = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(true), cbor.Span(0, 1))
  local e3 = cbor.SpannedMapEntry(cbor.CborUnsigned(2), cbor.CborBool(true), cbor.Span(0, 1))
  local e4 = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(false), cbor.Span(0, 1))
  local e5 = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(true), cbor.Span(0, 2))

  expect(e1 == e2).to_be(true)
  expect(e1 == e3).to_be(false)
  expect(e1 == e4).to_be(false)
  expect(e1 == e5).to_be(false)
  expect(e1 == "not spanned entry").to_be(false)
  return Verdict.pass()
end)

suite:add("coverage/decode-map-spans-result-equality-edge-cases", function()
  local e1 = cbor.SpannedMapEntry(cbor.CborUnsigned(1), cbor.CborBool(true), cbor.Span(0, 1))
  local e2 = cbor.SpannedMapEntry(cbor.CborUnsigned(2), cbor.CborBool(false), cbor.Span(0, 1))

  local res1 = cbor.DecodeMapSpansResult.map({ e1 })
  local res2 = cbor.DecodeMapSpansResult.map({ e1 })
  local res3 = cbor.DecodeMapSpansResult.map({ e2 })
  local res4 = cbor.DecodeMapSpansResult.map({ e1, e2 })
  local non1 = cbor.DecodeMapSpansResult.non_map()
  local non2 = cbor.DecodeMapSpansResult.non_map()

  expect(res1 == res2).to_be(true)
  expect(res1 == res3).to_be(false)
  expect(res1 == res4).to_be(false)
  expect(res1 == non1).to_be(false)
  expect(non1 == res1).to_be(false)
  expect(non1 == non2).to_be(true)
  expect(res1 == "not a result").to_be(false)
  return Verdict.pass()
end)

suite:add("coverage/deep-equality-across-cbor-value-kinds", function()
  local u = cbor.CborUnsigned(1)
  local n = cbor.CborNegative(1)
  local b = cbor.CborBytes("\x01")
  local t = cbor.CborText("1")
  local arr1 = cbor.CborArray({ u })
  local arr2 = cbor.CborArray({ u, u })
  local arr3 = cbor.CborArray({ n })
  local me1 = cbor.CborMapEntry(t, u)
  local me2 = cbor.CborMapEntry(t, n)
  local me3 = cbor.CborMapEntry(cbor.CborText("2"), u)
  local map1 = cbor.CborMap({ me1 })
  local map2 = cbor.CborMap({ me1, me2 })
  local map3 = cbor.CborMap({ me2 })
  local tag1 = cbor.CborTag(1, u)
  local tag2 = cbor.CborTag(2, u)
  local tag3 = cbor.CborTag(1, n)
  local b_t = cbor.CborBool(true)
  local b_f = cbor.CborBool(false)
  local null_v = cbor.CborNull()

  expect(u == n).to_be(false)
  expect(u == "raw").to_be(false)
  expect(b == t).to_be(false)
  expect(b_t == null_v).to_be(false)
  expect(tag1 == arr1).to_be(false)
  expect(arr1 == map1).to_be(false)

  expect(arr1 == arr2).to_be(false)
  expect(arr1 == arr3).to_be(false)

  expect(me1 == me2).to_be(false)
  expect(me1 == me3).to_be(false)

  expect(map1 == map2).to_be(false)
  expect(map1 == map3).to_be(false)

  expect(tag1 == tag2).to_be(false)
  expect(tag1 == tag3).to_be(false)

  expect(b_t == b_f).to_be(false)

  local count = 0
  for _, item in ipairs(arr1.items) do
    count = count + 1
    expect(item == u).to_be(true)
  end
  expect(count).to_be(1)

  local pcount = 0
  for _ in pairs(arr1.items) do
    pcount = pcount + 1
  end
  expect(pcount).to_be(1)
  return Verdict.pass()
end)

suite:add("coverage/unforgeable-type-branding-and-spoofed-tables", function()
  local forged_text = {
    kind = "text",
    text = "\xFF\xFE",
  }
  expect(types.is_cbor_value(forged_text)).to_be(false)
  local ok_e, err_e = pcall(cbor.encode_checked, forged_text)
  expect(ok_e).to_be(false)
  expect(err_e.id).to_be("unsupported-simple")

  local spoofed = setmetatable({}, {
    __index = function(_, k)
      if k == "kind" then return "unsigned" end
      if k == "value" then return 42 end
    end,
  })
  expect(types.is_cbor_value(spoofed)).to_be(false)
  local ok_s, err_s = pcall(cbor.encode_checked, spoofed)
  expect(ok_s).to_be(false)
  expect(err_s.id).to_be("unsupported-simple")

  local entry = cbor.CborMapEntry(cbor.CborUnsigned(1), cbor.CborText("a"))
  expect(types.is_cbor_map_entry(entry)).to_be(true)
  expect(types.is_cbor_value(entry)).to_be(false)

  local ok_a, err_a = pcall(cbor.CborArray, { entry })
  expect(ok_a).to_be(false)
  expect(err_a.id).to_be("unsupported-simple")

  local ok_t, err_t = pcall(cbor.CborTag, 1, entry)
  expect(ok_t).to_be(false)
  expect(err_t.id).to_be("unsupported-simple")

  local ok_me, err_me = pcall(cbor.encode_checked, entry)
  expect(ok_me).to_be(false)
  expect(err_me.id).to_be("unsupported-simple")

  local ok_r, err_r = pcall(cbor.encode_checked, 123)
  expect(ok_r).to_be(false)
  expect(err_r.id).to_be("unsupported-simple")

  local u = cbor.CborUnsigned(10)
  expect(u == { kind = "unsigned", value = 10 }).to_be(false)
  expect(entry == { key = cbor.CborUnsigned(1), value = cbor.CborText("a") }).to_be(false)
  return Verdict.pass()
end)

suite:add("coverage/validates-dst-table-and-atomic-rollback", function()
  local ok1, err1 = pcall(cbor.encode_into_checked, cbor.CborUnsigned(1), "not-a-table")
  expect(ok1).to_be(false)
  expect(err1.id).to_be("unsupported-simple")

  local ok2, err2 = pcall(cbor.encode_into_checked, cbor.CborUnsigned(1), setmetatable({}, {}))
  expect(ok2).to_be(false)
  expect(err2.id).to_be("unsupported-simple")

  local ok3, err3 = pcall(cbor.encode_into_checked, cbor.CborUnsigned(1), { a = 1 })
  expect(ok3).to_be(false)
  expect(err3.id).to_be("unsupported-simple")

  local ok4, err4 = pcall(cbor.encode_into_checked, cbor.CborUnsigned(1), { [1] = "x", [3] = "y" })
  expect(ok4).to_be(false)
  expect(err4.id).to_be("unsupported-simple")

  local dst = { "initial_entry" }
  local dup_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborUnsigned(1), cbor.CborText("a")),
    cbor.CborMapEntry(cbor.CborUnsigned(1), cbor.CborText("b")),
  })
  local ok_dup, err_dup = pcall(cbor.encode_into_checked, dup_map, dst)
  expect(ok_dup).to_be(false)
  expect(err_dup.id).to_be("duplicate-map-key")
  expect(#dst).to_be(1)
  expect(dst[1]).to_be("initial_entry")

  local deep_val = cbor.CborUnsigned(1)
  for _ = 1, 130 do
    deep_val = cbor.CborArray({ deep_val })
  end
  local deep_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborUnsigned(1), deep_val),
  })
  local ok_deep, err_deep = pcall(cbor.encode_into_checked, deep_map, dst)
  expect(ok_deep).to_be(false)
  expect(err_deep.id).to_be("encode-too-deep")
  expect(#dst).to_be(1)
  expect(dst[1]).to_be("initial_entry")

  local huge_bytes = cbor.CborBytes(string.rep("x", 1048576))
  local huge_map = cbor.CborMap({
    cbor.CborMapEntry(cbor.CborUnsigned(1), huge_bytes),
  })
  local ok_large, err_large = pcall(cbor.encode_into_checked, huge_map, dst)
  expect(ok_large).to_be(false)
  expect(err_large.id).to_be("encode-too-large")
  expect(#dst).to_be(1)
  expect(dst[1]).to_be("initial_entry")
  return Verdict.pass()
end)

suite:add("coverage/malformed-map-headers-in-decode-map-spans", function()
  local ok_indef, err_indef = pcall(cbor.decode_map_spans, "\xBF\xFF")
  expect(ok_indef).to_be(false)
  expect(err_indef.id).to_be("indefinite")

  local ok_nonmin1, err_nonmin1 = pcall(cbor.decode_map_spans, "\xB8\x00")
  expect(ok_nonmin1).to_be(false)
  expect(err_nonmin1.id).to_be("non-minimal-integer")

  local ok_nonmin2, err_nonmin2 = pcall(cbor.decode_map_spans, "\xB9\x00\x01\x01\x02")
  expect(ok_nonmin2).to_be(false)
  expect(err_nonmin2.id).to_be("non-minimal-integer")

  local ok_nonmin4, err_nonmin4 = pcall(cbor.decode_map_spans, "\xBA\x00\x00\x00\x01\x01\x02")
  expect(ok_nonmin4).to_be(false)
  expect(err_nonmin4.id).to_be("non-minimal-integer")

  local ok_res, err_res = pcall(cbor.decode_map_spans, "\xBC")
  expect(ok_res).to_be(false)
  expect(err_res.id).to_be("reserved")

  local ok_trail, err_trail = pcall(cbor.decode_map_spans, "\xA0\xFF")
  expect(ok_trail).to_be(false)
  expect(err_trail.id).to_be("trailing-bytes")

  local ok_len, err_len = pcall(cbor.decode_map_spans, "\xA1\x01")
  expect(ok_len).to_be(false)
  expect(err_len.id).to_be("length-too-large")

  local ok_trunc, err_trunc = pcall(cbor.decode_map_spans, "\xA1\x01\x18")
  expect(ok_trunc).to_be(false)
  expect(err_trunc.id).to_be("unexpected-eof")
  return Verdict.pass()
end)

suite:add("coverage/module-level-immutability-with-payload-blind-errors", function()
  local ok_c, err_c = pcall(function() constants.NEW_KEY = 1 end)
  expect(ok_c).to_be(false)
  expect(err_c).to_be(messages.READ_ONLY_MODULE_MESSAGE)

  local ok_m, err_m = pcall(function() messages.NEW_KEY = 1 end)
  expect(ok_m).to_be(false)
  expect(err_m).to_be(messages.READ_ONLY_MODULE_MESSAGE)

  local ok_em, err_em = pcall(function() messages.ERROR_MESSAGES["foo"] = "bar" end)
  expect(ok_em).to_be(false)
  expect(err_em).to_be(messages.IMMUTABLE_ERROR_MESSAGES)

  local ok_t, err_t = pcall(function() types.NEW_KEY = 1 end)
  expect(ok_t).to_be(false)
  expect(err_t).to_be(messages.READ_ONLY_MODULE_MESSAGE)

  local ok_cd, err_cd = pcall(function() codec.NEW_KEY = 1 end)
  expect(ok_cd).to_be(false)
  expect(err_cd).to_be(messages.READ_ONLY_MODULE_MESSAGE)

  local ok_rt, err_rt = pcall(function() cbor.NEW_KEY = 1 end)
  expect(ok_rt).to_be(false)
  expect(err_rt).to_be(messages.READ_ONLY_MODULE_MESSAGE)

  local ok_un, err_un = pcall(messages.message_for, "unrecognized-id")
  expect(ok_un).to_be(false)
  expect(err_un).to_be(messages.UNKNOWN_ERROR_ID_MESSAGE)
  return Verdict.pass()
end)

suite:add("coverage/defensive-equality-formatting-and-helper-branches", function()
  local err1 = types.CborError("unexpected-eof")
  expect(types.is_cbor_error(err1)).to_be(true)
  expect(types.is_cbor_error({ id = "unexpected-eof" })).to_be(false)
  expect(err1 == "unexpected-eof").to_be(false)
  expect(err1 == { id = "unexpected-eof" }).to_be(false)

  local sp = types.Span(0, 5)
  expect(types.is_span(sp)).to_be(true)
  expect(types.is_span({ start = 0, finish = 5 })).to_be(false)
  expect(sp == { start = 0, finish = 5 }).to_be(false)

  local k = cbor.CborUnsigned(1)
  local v = cbor.CborText("test")
  local sme = types.SpannedMapEntry(k, v, sp)
  expect(types.is_spanned_map_entry(sme)).to_be(true)
  expect(types.is_spanned_map_entry({ key = k, value = v, value_span = sp })).to_be(false)
  expect(sme == { key = k, value = v, value_span = sp }).to_be(false)

  local ok_sme1, err_sme1 = pcall(types.SpannedMapEntry, "raw", v, sp)
  expect(ok_sme1).to_be(false)
  expect(err_sme1.id).to_be("unsupported-simple")

  local dmsr = types.DecodeMapSpansResult.map({ sme })
  expect(types.is_decode_map_spans_result(dmsr)).to_be(true)
  expect(types.is_decode_map_spans_result({ is_map = true })).to_be(false)
  expect(dmsr == { is_map = true }).to_be(false)

  local ok_dm1, err_dm1 = pcall(types.DecodeMapSpansResult.map, "not-a-table")
  expect(ok_dm1).to_be(false)
  expect(err_dm1.id).to_be("unsupported-simple")

  local ok_dm2, err_dm2 = pcall(types.DecodeMapSpansResult.map, { [1] = sme, [3] = sme })
  expect(ok_dm2).to_be(false)
  expect(err_dm2.id).to_be("unsupported-simple")

  local ok_arr, err_arr = pcall(cbor.CborArray, { [1] = k, [3] = k })
  expect(ok_arr).to_be(false)
  expect(err_arr.id).to_be("unsupported-simple")

  local ok_map, err_map = pcall(cbor.CborMap, { [1] = cbor.CborMapEntry(k, v), [3] = cbor.CborMapEntry(k, v) })
  expect(ok_map).to_be(false)
  expect(err_map.id).to_be("unsupported-simple")

  local ok_norm, err_norm = pcall(types.normalize_bytes, { [1] = 65, [3] = 66 }, "unsupported-simple")
  expect(ok_norm).to_be(false)
  expect(err_norm.id).to_be("unsupported-simple")

  expect(tostring(cbor.CborText("abc")):find("CborText") ~= nil).to_be(true)
  expect(tostring(cbor.CborBool(false)):find("CborBool%(false%)") ~= nil).to_be(true)
  expect(tostring(cbor.CborMapEntry(k, v)):find("CborMapEntry") ~= nil).to_be(true)

  local m1 = cbor.CborMap({ cbor.CborMapEntry(k, v) })
  local m2 = cbor.CborMap({ cbor.CborMapEntry(k, v), cbor.CborMapEntry(cbor.CborUnsigned(2), v) })
  expect(m1 == m2).to_be(false)
  return Verdict.pass()
end)

if _G.__CANONICAL_CBOR_RETURN_SUITE then
  return suite
end

os.exit(Harness.run_main(suite), true)
