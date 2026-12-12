-- ============================================================================
-- Bit-exact conformance of trig against the shared TRIG-REF-1 vectors
-- ============================================================================

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local trig = require("coding_adventures.trig")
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

local function here()
    local src = debug.getinfo(1, "S").source
    if src:sub(1, 1) == "@" then
        local dir = src:sub(2):match("^(.*)[/\\][^/\\]*$")
        if dir then return dir end
    end
    return "."
end

local FIXTURE = here() .. "/../../../../specs/fixtures/trig-reference-v1"

local GROUPS = { "edge", "sweep-binade", "sweep-cw", "sweep-prng" }

local QNAN_BITS = 0x7FF8000000000000

local OPS = {}
for _, op in ipairs({ "sin", "cos", "tan", "radians", "degrees", "sqrt", "atan", "atan2" }) do
    OPS[op] = true
end

local LIMITS = { sin = 3, cos = 3, radians = 1, degrees = 1 }
local NO_CLAIM = { tan = true }

local function bits_to_float(bits)
    return (string.unpack("<d", string.pack("<i8", bits)))
end

local function float_to_bits(value)
    return (string.unpack("<i8", string.pack("<d", value)))
end

local function hex(s)
    return tonumber(s, 16)
end

local function fmt(bits)
    return string.format("%016x", bits)
end

local function read_file(path)
    local f = assert(io.open(path, "rb"))
    local text = f:read("a")
    f:close()
    return text
end

local function load_group(group)
    local text = read_file(FIXTURE .. "/" .. group .. ".tsv")
    assert(text:sub(-1) == "\n", group .. ".tsv does not end in a newline")
    local rows = {}
    for line in text:gmatch("([^\n]*)\n") do
        local fields = {}
        for field in (line .. "\t"):gmatch("([^\t]*)\t") do
            fields[#fields + 1] = field
        end
        rows[#rows + 1] = {
            group = group,
            op = fields[1],
            x = fields[2],
            y = fields[3],
            cr = fields[4],
            flags = fields[5],
        }
    end
    return rows
end

local ROWS = {}
local ROWS_BY_GROUP = {}
for _, group in ipairs(GROUPS) do
    ROWS_BY_GROUP[group] = load_group(group)
    for _, row in ipairs(ROWS_BY_GROUP[group]) do
        ROWS[#ROWS + 1] = row
    end
end

local function call_op(op, x)
    local fn = trig[op]
    if fn == nil then
        error("trig has no function " .. tostring(op))
    end
    if op == "atan2" then
        local ys, xs = x:match("^(%x+),(%x+)$")
        return fn(bits_to_float(hex(ys)), bits_to_float(hex(xs)))
    end
    return fn(bits_to_float(hex(x)))
end

local function is_nan(v)
    return v ~= v
end

local function ordered(bits)
    local mag = bits & 0x7FFFFFFFFFFFFFFF
    if bits < 0 then return -mag end
    return mag
end

-- ---------------------------------------------------------------------------
-- The tests
-- ---------------------------------------------------------------------------

test("TRIG-REF-1/fixture-groups-match-manifest-row-counts", function()
    local manifest = read_file(FIXTURE .. "/manifest.json")
    expect(manifest:find('"algorithm": "TRIG%-REF%-1"')).to_be_truthy()
    for _, group in ipairs(GROUPS) do
        local count = #ROWS_BY_GROUP[group]
        expect(count > 0).to_be(true)
        local escaped = group:gsub("%-", "%%-")
        local rows = manifest:match('"file": "' .. escaped .. '%.tsv"[^}]-"rows": (%d+)')
        expect(count).to_be(tonumber(rows))
    end
end)

test("TRIG-REF-1/well-formed-rows-with-known-ops", function()
    local hexdigit = "^%x%x%x%x%x%x%x%x%x%x%x%x%x%x%x%x$"
    for _, row in ipairs(ROWS) do
        expect(OPS[row.op] == true).to_be(true)
        local parts = {}
        for p in row.x:gmatch("[^,]+") do parts[#parts + 1] = p end
        expect(#parts).to_be(row.op == "atan2" and 2 or 1)
        for _, p in ipairs(parts) do
            expect(p:match(hexdigit)).to_be_truthy()
            expect(p).to_be(p:lower())
        end
        if row.y ~= "error" then expect(row.y:match(hexdigit)).to_be_truthy() end
        if row.cr ~= "-" then expect(row.cr:match(hexdigit)).to_be_truthy() end
    end
end)

test("TRIG-REF-1/embeds-constants-equal-to-manifest", function()
    local manifest = read_file(FIXTURE .. "/manifest.json")
    local consts = {}
    local block = manifest:match('"constants": (%b{})')
    for name, value in block:gmatch('"([%w_]+)": "(%x+)"') do
        consts[name] = hex(value)
    end
    local function check(name, value)
        expect(value).is_not.to_be_nil()
        expect(math.type(value)).to_be("float")
        expect(float_to_bits(value)).to_be(consts[name])
    end
    check("PI", trig.PI)
    check("TWO_PI", trig.TWO_PI)
    check("HALF_PI", trig.HALF_PI)
    check("INV_PIO2", trig.INV_PIO2)
    expect(trig.PIO2).is_not.to_be_nil()
    for i = 1, 5 do check("PIO2_" .. i, trig.PIO2[i]) end
    check("MAGIC", trig.MAGIC)
    check("LIMIT", trig.LIMIT)
    check("TINY", trig.TINY)
    expect(trig.S).is_not.to_be_nil()
    expect(trig.C).is_not.to_be_nil()
    for n = 1, 9 do check("S" .. n, trig.S[n]) end
    for n = 2, 9 do check("C" .. n, trig.C[n]) end
    check("RAD_PER_DEG", trig.RAD_PER_DEG)
    check("DEG_PER_RAD", trig.DEG_PER_RAD)
end)

test("TRIG-REF-1/decimal-literals-parse-to-pinned-bits", function()
    local literals = {
        { 1e-15, 0x3CD203AF9EE75616 },
        { 1.0e308, 0x7FE1CCF385EBC8A0 },
        { 1e-17, 0x3C670EF54646D497 },
        { 1e-300, 0x01A56E1FC2F8F359 },
        { 7.450580596923828e-9, 0x3E40000000000000 },
    }
    for _, pair in ipairs(literals) do
        expect(float_to_bits(pair[1])).to_be(pair[2])
    end
end)

test("TRIG-REF-1/degree-constants-equal-divisions", function()
    expect(trig.RAD_PER_DEG).is_not.to_be_nil()
    expect(trig.DEG_PER_RAD).is_not.to_be_nil()
    expect(float_to_bits(trig.RAD_PER_DEG)).to_be(float_to_bits(trig.PI / 180.0))
    expect(float_to_bits(trig.DEG_PER_RAD)).to_be(float_to_bits(180.0 / trig.PI))
end)

for _, group in ipairs(GROUPS) do
    test("TRIG-REF-1/bit-exact-vectors/" .. group, function()
        local failures, examples, checked = {}, {}, 0
        for _, row in ipairs(ROWS_BY_GROUP[group]) do
            checked = checked + 1
            local op = row.op
            local problem
            local ok, got = pcall(call_op, op, row.x)
            if row.y == "error" then
                if ok then problem = "no error raised" end
            elseif not ok then
                problem = "raised: " .. tostring(got)
            elseif hex(row.y) == QNAN_BITS then
                if not is_nan(got) then
                    problem = "expected NaN, got " .. fmt(float_to_bits(got))
                end
            elseif math.type(got) ~= "float" then
                problem = "expected a float, got " .. tostring(math.type(got))
            elseif float_to_bits(got) ~= hex(row.y) then
                problem = "expected " .. row.y .. ", got " .. fmt(float_to_bits(got))
            end
            if problem then
                failures[op] = (failures[op] or 0) + 1
                if #examples < 5 then
                    examples[#examples + 1] = op .. " " .. row.x .. ": " .. problem
                end
            end
        end
        expect(checked > 0).to_be(true)
        local summary = {}
        for op, n in pairs(failures) do summary[#summary + 1] = op .. "=" .. n end
        table.sort(summary)
        expect(summary).to_equal({})
    end)
end

test("TRIG-REF-1/within-cr-accuracy-limits", function()
    local worst = {}
    for op in pairs(LIMITS) do worst[op] = 0 end
    for _, row in ipairs(ROWS) do
        local op = row.op
        if row.cr ~= "-" and not NO_CLAIM[op] then
            expect(LIMITS[op]).is_not.to_be_nil()
            local got = call_op(op, row.x)
            local steps = math.abs(ordered(float_to_bits(got)) - ordered(hex(row.cr)))
            if steps > worst[op] then worst[op] = steps end
        end
    end
    for op, bound in pairs(LIMITS) do
        expect(worst[op] <= bound).to_be(true)
    end
end)

test("TRIG-REF-1/fails-on-unknown-op", function()
    local ok = pcall(call_op, "no_such_op", "0000000000000000")
    expect(ok).to_be(false)
    for _, row in ipairs(ROWS) do expect(OPS[row.op] == true).to_be(true) end
end)

-- ---------------------------------------------------------------------
-- The behaviours PHY00a 3.3 names, asserted directly
-- ---------------------------------------------------------------------

test("PHY00a/sin-signed-zeros", function()
    expect(float_to_bits(trig.sin(-0.0))).to_be(0x8000000000000000 | 0)
    expect(float_to_bits(trig.sin(0.0))).to_be(0)
end)

test("PHY00a/cos-signed-zeros-is-1", function()
    expect(trig.cos(0.0)).to_be(1.0)
    expect(trig.cos(-0.0)).to_be(1.0)
end)

test("PHY00a/tiny-arguments", function()
    local tiny = bits_to_float(0x3E3FFFFFFFFFFFFF)
    expect(float_to_bits(trig.sin(tiny))).to_be(float_to_bits(tiny))
    expect(float_to_bits(trig.sin(5e-324))).to_be(float_to_bits(5e-324))
    expect(trig.cos(tiny)).to_be(1.0)
end)

test("PHY00a/nan-outside-domain", function()
    local inf = math.huge
    local cases = { 0.0 / 0.0, inf, -inf, 1e20, 2.0 ^ 29 * (1 + 2.0 ^ -52), 1.7976931348623157e308 }
    for _, x in ipairs(cases) do
        for _, fn in ipairs({ "sin", "cos", "tan" }) do
            expect(is_nan(trig[fn](x))).to_be(true)
        end
    end
end)

test("PHY00a/finite-at-last-in-domain-argument", function()
    expect(float_to_bits(trig.sin(2.0 ^ 29))).to_be(0x3FD4E67C0E2622DF)
    expect(float_to_bits(trig.cos(2.0 ^ 29))).to_be(0xBFEE3EDD2DFEEF90 | 0)
end)

test("PHY00a/converts-integer-arguments-to-floats-once", function()
    expect(float_to_bits(trig.sin(1))).to_be(float_to_bits(trig.sin(1.0)))
    expect(float_to_bits(trig.cos(3))).to_be(float_to_bits(trig.cos(3.0)))
    expect(float_to_bits(trig.radians(180))).to_be(float_to_bits(trig.PI))
    expect(math.type(trig.sin(0))).to_be("float")
    expect(math.type(trig.cos(0))).to_be("float")
    expect(math.type(trig.radians(0))).to_be("float")
    expect(math.type(trig.degrees(0))).to_be("float")
    expect(math.type(trig.tan(0))).to_be("float")
    expect(math.type(trig.atan(0))).to_be("float")
    expect(math.type(trig.atan2(0, 1))).to_be("float")
    expect(math.type(trig.sqrt(0))).to_be("float")
    expect(math.type(trig.sqrt(4))).to_be("float")
    expect(float_to_bits(trig.sin(1000000000))).to_be(float_to_bits(trig.sin(1e9 * 1.0)))
    expect(float_to_bits(trig.radians(-0.0))).to_be(0x8000000000000000 | 0)
    expect(float_to_bits(trig.degrees(-0.0))).to_be(0x8000000000000000 | 0)
end)

test("PHY00a/radians-and-degrees-single-multiplies", function()
    expect(float_to_bits(trig.radians(180.0))).to_be(float_to_bits(trig.PI))
    expect(trig.degrees(trig.PI)).to_be(180.0)
    expect(trig.degrees(1.7e308)).to_be(math.huge)
    expect(is_nan(trig.radians(0.0 / 0.0))).to_be(true)
end)

test("PHY00a/tan-pole-sentinel", function()
    expect(trig.tan(trig.HALF_PI)).to_be(1e308)
    expect(trig.tan(-trig.HALF_PI)).to_be(-1e308)
end)

test("PHY00a/atan2-nan-argument", function()
    local nan = 0.0 / 0.0
    expect(is_nan(trig.atan2(nan, 1.0))).to_be(true)
    expect(is_nan(trig.atan2(1.0, nan))).to_be(true)
    expect(is_nan(trig.atan2(-1.0, nan))).to_be(true)
    expect(is_nan(trig.atan2(nan, nan))).to_be(true)
end)

test("PHY00a/atan2-non-ieee-conventions", function()
    expect(float_to_bits(trig.atan2(-0.0, -1.0))).to_be(float_to_bits(trig.PI))
    expect(float_to_bits(trig.atan2(0.0, 0.0))).to_be(0)
    expect(is_nan(trig.atan2(math.huge, math.huge))).to_be(true)
    expect(float_to_bits(trig.atan2(1e300, 1e-300))).to_be(float_to_bits(trig.HALF_PI))
end)

test("PHY00a/atan-keeps-sign-of-zero", function()
    expect(float_to_bits(trig.atan(-0.0))).to_be(0x8000000000000000 | 0)
end)

test("PHY00a/floor-modulus-quadrants-for-negative-k", function()
    expect(float_to_bits(trig.sin(-trig.HALF_PI))).to_be(float_to_bits(-trig.sin(trig.HALF_PI)))
    expect(math.abs(trig.cos(-5 * trig.HALF_PI)) < 1e-15).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
