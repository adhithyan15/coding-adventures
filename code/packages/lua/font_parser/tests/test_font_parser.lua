-- Tests for coding_adventures.font_parser
--
-- Exercises the public API against:
--  1. The real Inter Regular v4.0 font (ttf fixture).
--  2. Synthetic minimal OpenType binaries built in-memory to test
--     kern-specific logic (Inter v4.0 uses GPOS, not the legacy kern table).

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local fp = require("coding_adventures.font_parser")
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

-- ─────────────────────────────────────────────────────────────────────────────
-- Helpers
-- ─────────────────────────────────────────────────────────────────────────────

local FONT_PATH = "../../../../fixtures/fonts/Inter-Regular.ttf"

local function inter_bytes()
  local f = assert(io.open(FONT_PATH, "rb"))
  local data = f:read("*a")
  f:close()
  return data
end

local INTER_BYTES = inter_bytes()

local function load_inter()
  return fp.load(INTER_BYTES)
end

-- Build a minimal valid OpenType binary containing:
--   Tables: cmap (Format 4 sentinel), head, hhea, hmtx, kern (Format 0), maxp
--
-- `pairs` is a Lua array of {left, right, value} tables.
-- All values are integers in font units.
local function build_synthetic_font(pairs)
  local function w16(v)  return string.pack(">I2", v & 0xFFFF) end
  local function wi16(v) return string.pack(">i2", v) end
  local function w32(v)  return string.pack(">I4", v & 0xFFFFFFFF) end
  local function tag(s)  return string.sub(s .. "\0\0\0\0", 1, 4) end

  local num_tables = 6
  local dir_size = 12 + num_tables * 16

  local head_len = 54
  local hhea_len = 36
  local maxp_len = 6
  local cmap_len = 36
  local hmtx_len = 5 * 4
  local n_pairs  = #pairs
  local kern_len = 4 + 6 + 8 + n_pairs * 6

  local head_off = dir_size
  local hhea_off = head_off + head_len
  local maxp_off = hhea_off + hhea_len
  local cmap_off = maxp_off + maxp_len
  local hmtx_off = cmap_off + cmap_len
  local kern_off = hmtx_off + hmtx_len

  local buf = ""

  -- Offset table
  buf = buf .. w32(0x00010000) .. w16(num_tables) .. w16(64) .. w16(2) .. w16(32)

  -- Table records (sorted alphabetically: cmap < head < hhea < hmtx < kern < maxp)
  local records = {
    {tag("cmap"), cmap_off, cmap_len},
    {tag("head"), head_off, head_len},
    {tag("hhea"), hhea_off, hhea_len},
    {tag("hmtx"), hmtx_off, hmtx_len},
    {tag("kern"), kern_off, kern_len},
    {tag("maxp"), maxp_off, maxp_len},
  }
  for _, r in ipairs(records) do
    buf = buf .. r[1] .. w32(0) .. w32(r[2]) .. w32(r[3])
  end

  -- head (54 bytes)
  buf = buf
    .. w32(0x00010000) .. w32(0x00010000) .. w32(0) .. w32(0x5F0F3CF5)
    .. w16(0) .. w16(1000)
    .. string.rep("\0", 16)
    .. wi16(0) .. wi16(0) .. wi16(0) .. wi16(0)
    .. w16(0) .. w16(8) .. wi16(2) .. wi16(0) .. wi16(0)

  -- hhea (36 bytes)
  buf = buf
    .. w32(0x00010000) .. wi16(800) .. wi16(-200) .. wi16(0)
    .. w16(1000)
    .. wi16(0) .. wi16(0) .. wi16(0)
    .. wi16(1) .. wi16(0) .. wi16(0)
    .. string.rep("\0", 8)
    .. wi16(0) .. w16(5)

  -- maxp (6 bytes)
  buf = buf .. w32(0x00005000) .. w16(5)

  -- cmap: version=0, numSubtables=1, enc record (plat=3, enc=1, off=12),
  -- Format 4 subtable with 1 segment (0xFFFF terminator).
  buf = buf
    .. w16(0) .. w16(1)
    .. w16(3) .. w16(1) .. w32(12)
    .. w16(4) .. w16(24) .. w16(0)
    .. w16(2) .. w16(2) .. w16(0) .. w16(0)
    .. w16(0xFFFF)
    .. w16(0)
    .. w16(0xFFFF)
    .. wi16(1)
    .. w16(0)

  -- hmtx: 5 full records {600, 50}
  for _ = 1, 5 do
    buf = buf .. w16(600) .. wi16(50)
  end

  -- kern table
  local sub_len = 6 + 8 + n_pairs * 6

  local sorted = {}
  for _, p in ipairs(pairs) do sorted[#sorted + 1] = p end
  table.sort(sorted, function(a, b)
    return a[1] * 65536 + a[2] < b[1] * 65536 + b[2]
  end)

  buf = buf
    .. w16(0) .. w16(1)
    .. w16(0) .. w16(sub_len) .. w16(0x0001)
    .. w16(n_pairs) .. w16(0) .. w16(0) .. w16(0)

  for _, p in ipairs(sorted) do
    buf = buf .. w16(p[1]) .. w16(p[2]) .. wi16(p[3])
  end

  return buf
end

-- ─────────────────────────────────────────────────────────────────────────────
-- Tests: load
-- ─────────────────────────────────────────────────────────────────────────────

test("load/buffer-too-short-on-empty", function()
  local ok, err = pcall(fp.load, "")
  expect(ok).to_be(false)
  expect(err.kind).to_be("BufferTooShort")
end)

test("load/invalid-magic-bytes", function()
  local buf = string.pack(">I4", 0xDEADBEEF) .. string.rep("\0", 252)
  local ok, err = pcall(fp.load, buf)
  expect(ok).to_be(false)
  expect(err.kind).to_be("InvalidMagic")
end)

test("load/table-not-found-when-no-head", function()
  local buf = string.pack(">I4", 0x00010000) .. string.pack(">I2", 0) .. string.rep("\0", 6)
  local ok, err = pcall(fp.load, buf)
  expect(ok).to_be(false)
  expect(err.kind).to_be("TableNotFound")
end)

test("load/inter-regular-succeeds", function()
  local font = load_inter()
  expect(font).is_not.to_be_nil()
  expect(font._type).to_be("FontFile")
end)

test("load/synthetic-font-succeeds", function()
  local font = fp.load(build_synthetic_font({{1, 2, -140}}))
  expect(font).is_not.to_be_nil()
end)

-- ─────────────────────────────────────────────────────────────────────────────
-- Tests: font_metrics
-- ─────────────────────────────────────────────────────────────────────────────

test("font-metrics/units-per-em-2048", function()
  local font = load_inter()
  expect(fp.font_metrics(font).units_per_em).to_be(2048)
end)

test("font-metrics/family-name-inter", function()
  local font = load_inter()
  expect(fp.font_metrics(font).family_name).to_be("Inter")
end)

test("font-metrics/subfamily-name-regular", function()
  local font = load_inter()
  expect(fp.font_metrics(font).subfamily_name).to_be("Regular")
end)

test("font-metrics/ascender-positive", function()
  local font = load_inter()
  expect(fp.font_metrics(font).ascender > 0).to_be(true)
end)

test("font-metrics/descender-non-positive", function()
  local font = load_inter()
  expect(fp.font_metrics(font).descender <= 0).to_be(true)
end)

test("font-metrics/num-glyphs-large", function()
  local font = load_inter()
  expect(fp.font_metrics(font).num_glyphs > 100).to_be(true)
end)

test("font-metrics/x-height-positive", function()
  local font = load_inter()
  local m = fp.font_metrics(font)
  expect(m.x_height).is_not.to_be_nil()
  expect(m.x_height > 0).to_be(true)
end)

test("font-metrics/cap-height-positive", function()
  local font = load_inter()
  local m = fp.font_metrics(font)
  expect(m.cap_height).is_not.to_be_nil()
  expect(m.cap_height > 0).to_be(true)
end)

test("font-metrics/synthetic-units-per-em-1000", function()
  local f = fp.load(build_synthetic_font({}))
  expect(fp.font_metrics(f).units_per_em).to_be(1000)
end)

test("font-metrics/synthetic-family-name-unknown", function()
  local f = fp.load(build_synthetic_font({}))
  expect(fp.font_metrics(f).family_name).to_be("(unknown)")
end)

-- ─────────────────────────────────────────────────────────────────────────────
-- Tests: glyph_id
-- ─────────────────────────────────────────────────────────────────────────────

test("glyph-id/A-non-nil", function()
  local font = load_inter()
  expect(fp.glyph_id(font, 0x0041)).is_not.to_be_nil()
end)

test("glyph-id/V-non-nil", function()
  local font = load_inter()
  expect(fp.glyph_id(font, 0x0056)).is_not.to_be_nil()
end)

test("glyph-id/space-non-nil", function()
  local font = load_inter()
  expect(fp.glyph_id(font, 0x0020)).is_not.to_be_nil()
end)

test("glyph-id/A-and-V-differ", function()
  local font = load_inter()
  local gid_a = fp.glyph_id(font, 0x0041)
  local gid_v = fp.glyph_id(font, 0x0056)
  expect(gid_a).is_not.to_be(gid_v)
end)

test("glyph-id/above-bmp-returns-nil", function()
  local font = load_inter()
  expect(fp.glyph_id(font, 0x10000)).to_be_nil()
end)

test("glyph-id/negative-returns-nil", function()
  local font = load_inter()
  expect(fp.glyph_id(font, -1)).to_be_nil()
end)

-- ─────────────────────────────────────────────────────────────────────────────
-- Tests: glyph_metrics
-- ─────────────────────────────────────────────────────────────────────────────

test("glyph-metrics/A-advance-width-positive", function()
  local font = load_inter()
  local gid = fp.glyph_id(font, 0x0041)
  local gm = fp.glyph_metrics(font, gid)
  expect(gm).is_not.to_be_nil()
  expect(gm.advance_width > 0).to_be(true)
end)

test("glyph-metrics/A-advance-width-range", function()
  local font = load_inter()
  local gid = fp.glyph_id(font, 0x0041)
  local gm = fp.glyph_metrics(font, gid)
  expect(gm.advance_width >= 100 and gm.advance_width <= 2400).to_be(true)
end)

test("glyph-metrics/out-of-range-returns-nil", function()
  local font = load_inter()
  local m = fp.font_metrics(font)
  expect(fp.glyph_metrics(font, m.num_glyphs)).to_be_nil()
end)

test("glyph-metrics/negative-returns-nil", function()
  local font = load_inter()
  expect(fp.glyph_metrics(font, -1)).to_be_nil()
end)

-- ─────────────────────────────────────────────────────────────────────────────
-- Tests: kerning
-- ─────────────────────────────────────────────────────────────────────────────

test("kerning/inter-A-V-returns-0", function()
  local font = load_inter()
  local gid_a = fp.glyph_id(font, 0x0041)
  local gid_v = fp.glyph_id(font, 0x0056)
  expect(fp.kerning(font, gid_a, gid_v)).to_be(0)
end)

test("kerning/synthetic-pair-1-2", function()
  local font = fp.load(build_synthetic_font({{1, 2, -140}, {3, 4, 80}}))
  expect(fp.kerning(font, 1, 2)).to_be(-140)
end)

test("kerning/synthetic-pair-3-4", function()
  local font = fp.load(build_synthetic_font({{1, 2, -140}, {3, 4, 80}}))
  expect(fp.kerning(font, 3, 4)).to_be(80)
end)

test("kerning/absent-pair-returns-0", function()
  local font = fp.load(build_synthetic_font({{1, 2, -140}, {3, 4, 80}}))
  expect(fp.kerning(font, 1, 4)).to_be(0)
end)

test("kerning/reversed-pair-returns-0", function()
  local font = fp.load(build_synthetic_font({{1, 2, -140}}))
  expect(fp.kerning(font, 2, 1)).to_be(0)
end)

os.exit(Harness.run_main(suite), true)
