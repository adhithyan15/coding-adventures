-- Comprehensive tests for the transistors package.
--
-- Covers: types, NMOS, PMOS, NPN, PNP, CMOS gates (inverter, NAND, NOR,
-- AND, OR, XOR, XNOR), TTL NAND, RTL inverter, amplifier analysis, noise margins,
-- power analysis, timing analysis, CMOS-vs-TTL comparison, and CMOS scaling.

package.path = "../src/?.lua;../src/?/init.lua;../../test_bootstrap/src/?.lua;../../test_bootstrap/src/?/init.lua;" .. package.path

local T = require("coding_adventures.transistors")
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

local function approx(a, b, tol)
    tol = tol or 1e-9
    return math.abs(a - b) <= tol * (1 + math.abs(a) + math.abs(b))
end

-- =========================================================================
-- types
-- =========================================================================

test("types/mosfet-region-constants", function()
    expect(T.MOSFET_CUTOFF).to_be("cutoff")
    expect(T.MOSFET_LINEAR).to_be("linear")
    expect(T.MOSFET_SATURATION).to_be("saturation")
end)

test("types/bjt-region-constants", function()
    expect(T.BJT_CUTOFF).to_be("cutoff")
    expect(T.BJT_ACTIVE).to_be("active")
    expect(T.BJT_SATURATION).to_be("saturation")
end)

test("types/version", function()
    expect(T.VERSION).to_be("0.1.0")
end)

test("types/MOSFETParams-defaults", function()
    local p = T.MOSFETParams()
    expect(p.vth).to_be(0.4)
    expect(p.k).to_be(0.001)
    expect(p.w).to_be(1e-6)
    expect(p.l).to_be(180e-9)
    expect(p.c_gate).to_be(1e-15)
    expect(p.c_drain).to_be(0.5e-15)
end)

test("types/MOSFETParams-overrides", function()
    local p = T.MOSFETParams({ vth = 0.3, k = 0.002 })
    expect(p.vth).to_be(0.3)
    expect(p.k).to_be(0.002)
    expect(p.w).to_be(1e-6)
end)

test("types/BJTParams-defaults", function()
    local p = T.BJTParams()
    expect(p.beta).to_be(100.0)
    expect(p.vbe_on).to_be(0.7)
    expect(p.vce_sat).to_be(0.2)
    expect(p.is).to_be(1e-14)
    expect(p.c_base).to_be(5e-12)
end)

test("types/BJTParams-overrides", function()
    local p = T.BJTParams({ beta = 200 })
    expect(p.beta).to_be(200)
    expect(p.vbe_on).to_be(0.7)
end)

test("types/CircuitParams-defaults", function()
    local p = T.CircuitParams()
    expect(p.vdd).to_be(3.3)
    expect(p.temperature).to_be(300.0)
end)

test("types/CircuitParams-overrides", function()
    local p = T.CircuitParams({ vdd = 5.0 })
    expect(p.vdd).to_be(5.0)
end)

test("types/GateOutput-defaults", function()
    local g = T.GateOutput({})
    expect(g.logic_value).to_be(0)
    expect(g.voltage).to_be(0.0)
    expect(g.transistor_count).to_be(0)
end)

test("types/GateOutput-explicit-fields", function()
    local g = T.GateOutput({ logic_value = 1, voltage = 3.3, transistor_count = 4 })
    expect(g.logic_value).to_be(1)
    expect(g.voltage).to_be(3.3)
    expect(g.transistor_count).to_be(4)
end)

test("types/validate_bit-valid", function()
    expect(T.validate_bit(0, "x")).to_be_nil()
    expect(T.validate_bit(1, "x")).to_be_nil()
end)

test("types/validate_bit-invalid", function()
    local err = T.validate_bit(2, "x")
    expect(err).is_not.to_be_nil()
    expect(err:find("x must be 0 or 1")).to_be_truthy()
end)

test("types/validate_bit-negative", function()
    expect(T.validate_bit(-1, "a")).is_not.to_be_nil()
end)

-- =========================================================================
-- NMOS
-- =========================================================================

test("NMOS/region-cutoff", function()
    local nmos = T.NMOS()
    expect(nmos:region(0.0, 0.0)).to_be("cutoff")
    expect(nmos:region(0.3, 1.0)).to_be("cutoff")
end)

test("NMOS/region-linear", function()
    local nmos = T.NMOS()
    expect(nmos:region(1.0, 0.3)).to_be("linear")
end)

test("NMOS/region-saturation", function()
    local nmos = T.NMOS()
    expect(nmos:region(1.0, 1.0)).to_be("saturation")
end)

test("NMOS/region-boundary-at-vth", function()
    local nmos = T.NMOS()
    expect(nmos:region(0.4, 0.0)).to_be("saturation")
end)

test("NMOS/drain_current-cutoff", function()
    local nmos = T.NMOS()
    expect(nmos:drain_current(0.0, 0.0)).to_be(0.0)
    expect(nmos:drain_current(0.3, 1.0)).to_be(0.0)
end)

test("NMOS/drain_current-linear-positive", function()
    local nmos = T.NMOS()
    expect(nmos:drain_current(1.0, 0.3) > 0).to_be(true)
end)

test("NMOS/drain_current-saturation-positive", function()
    local nmos = T.NMOS()
    expect(nmos:drain_current(1.0, 1.0) > 0).to_be(true)
end)

test("NMOS/drain_current-shockley-linear", function()
    local nmos = T.NMOS()
    local vgs, vds = 1.0, 0.3
    local k, vth = 0.001, 0.4
    local vov = vgs - vth
    local expected = k * (vov * vds - 0.5 * vds * vds)
    expect(approx(expected, nmos:drain_current(vgs, vds))).to_be(true)
end)

test("NMOS/drain_current-shockley-saturation", function()
    local nmos = T.NMOS()
    local vgs, vds = 1.0, 1.0
    local k, vth = 0.001, 0.4
    local vov = vgs - vth
    local expected = 0.5 * k * vov * vov
    expect(approx(expected, nmos:drain_current(vgs, vds))).to_be(true)
end)

test("NMOS/is_conducting-below-threshold", function()
    local nmos = T.NMOS()
    expect(nmos:is_conducting(0.0)).to_be(false)
    expect(nmos:is_conducting(0.39)).to_be(false)
end)

test("NMOS/is_conducting-at-and-above-threshold", function()
    local nmos = T.NMOS()
    expect(nmos:is_conducting(0.4)).to_be(true)
    expect(nmos:is_conducting(3.3)).to_be(true)
end)

test("NMOS/output_voltage-conducting", function()
    local nmos = T.NMOS()
    expect(nmos:output_voltage(3.3, 3.3)).to_be(0.0)
end)

test("NMOS/output_voltage-not-conducting", function()
    local nmos = T.NMOS()
    expect(nmos:output_voltage(0.0, 3.3)).to_be(3.3)
end)

test("NMOS/transconductance-cutoff", function()
    local nmos = T.NMOS()
    expect(nmos:transconductance(0.0, 0.0)).to_be(0.0)
end)

test("NMOS/transconductance-active", function()
    local nmos = T.NMOS()
    local vgs = 1.0
    local gm = nmos:transconductance(vgs, 1.0)
    local expected = 0.001 * (vgs - 0.4)
    expect(approx(expected, gm)).to_be(true)
end)

test("NMOS/custom-params", function()
    local custom = T.MOSFETParams({ vth = 0.2 })
    local n = T.NMOS(custom)
    expect(n:is_conducting(0.2)).to_be(true)
    expect(n:is_conducting(0.1)).to_be(false)
end)

-- =========================================================================
-- PMOS
-- =========================================================================

test("PMOS/region-cutoff", function()
    local pmos = T.PMOS()
    expect(pmos:region(0.0, 0.0)).to_be("cutoff")
    expect(pmos:region(-0.3, -0.5)).to_be("cutoff")
end)

test("PMOS/region-linear", function()
    local pmos = T.PMOS()
    expect(pmos:region(-1.0, -0.3)).to_be("linear")
end)

test("PMOS/region-saturation", function()
    local pmos = T.PMOS()
    expect(pmos:region(-1.0, -1.0)).to_be("saturation")
end)

test("PMOS/drain_current-cutoff", function()
    local pmos = T.PMOS()
    expect(pmos:drain_current(0.0, 0.0)).to_be(0.0)
end)

test("PMOS/drain_current-linear-positive", function()
    local pmos = T.PMOS()
    expect(pmos:drain_current(-1.0, -0.3) > 0).to_be(true)
end)

test("PMOS/drain_current-saturation-positive", function()
    local pmos = T.PMOS()
    expect(pmos:drain_current(-1.0, -1.0) > 0).to_be(true)
end)

test("PMOS/drain_current-shockley-saturation", function()
    local pmos = T.PMOS()
    local vgs, vds = -1.0, -1.0
    local k, vth = 0.001, 0.4
    local vov = math.abs(vgs) - vth
    local expected = 0.5 * k * vov * vov
    expect(approx(expected, pmos:drain_current(vgs, vds))).to_be(true)
end)

test("PMOS/is_conducting-below-threshold", function()
    local pmos = T.PMOS()
    expect(pmos:is_conducting(0.0)).to_be(false)
    expect(pmos:is_conducting(-0.3)).to_be(false)
end)

test("PMOS/is_conducting-at-and-above-threshold", function()
    local pmos = T.PMOS()
    expect(pmos:is_conducting(-0.4)).to_be(true)
    expect(pmos:is_conducting(-3.3)).to_be(true)
end)

test("PMOS/output_voltage-conducting", function()
    local pmos = T.PMOS()
    expect(pmos:output_voltage(-3.3, 3.3)).to_be(3.3)
end)

test("PMOS/output_voltage-not-conducting", function()
    local pmos = T.PMOS()
    expect(pmos:output_voltage(0.0, 3.3)).to_be(0.0)
end)

test("PMOS/transconductance-cutoff", function()
    local pmos = T.PMOS()
    expect(pmos:transconductance(0.0, 0.0)).to_be(0.0)
end)

test("PMOS/transconductance-conducting", function()
    local pmos = T.PMOS()
    expect(pmos:transconductance(-1.0, -1.0) > 0).to_be(true)
end)

-- =========================================================================
-- NPN
-- =========================================================================

test("NPN/region-cutoff", function()
    local npn = T.NPN()
    expect(npn:region(0.0, 5.0)).to_be("cutoff")
    expect(npn:region(0.6, 3.0)).to_be("cutoff")
end)

test("NPN/region-active", function()
    local npn = T.NPN()
    expect(npn:region(0.7, 1.0)).to_be("active")
    expect(npn:region(0.7, 5.0)).to_be("active")
end)

test("NPN/region-saturation", function()
    local npn = T.NPN()
    expect(npn:region(0.7, 0.2)).to_be("saturation")
    expect(npn:region(0.7, 0.1)).to_be("saturation")
end)

test("NPN/collector_current-cutoff", function()
    local npn = T.NPN()
    expect(npn:collector_current(0.0, 5.0)).to_be(0.0)
end)

test("NPN/collector_current-active-positive", function()
    local npn = T.NPN()
    expect(npn:collector_current(0.7, 5.0) > 0).to_be(true)
end)

test("NPN/collector_current-ebers-moll", function()
    local npn = T.NPN()
    local vbe = 0.7
    local vt = 0.026
    local expected = 1e-14 * (math.exp(math.min(vbe / vt, 40.0)) - 1.0)
    expect(approx(expected, npn:collector_current(vbe, 5.0))).to_be(true)
end)

test("NPN/collector_current-clamps-exponent", function()
    local npn = T.NPN()
    local ic = npn:collector_current(2.0, 5.0)
    expect(ic > 0).to_be(true)
    expect(ic < 1e10).to_be(true)
end)

test("NPN/base_current-cutoff", function()
    local npn = T.NPN()
    expect(npn:base_current(0.0, 5.0)).to_be(0.0)
end)

test("NPN/base_current-equals-ic-over-beta", function()
    local npn = T.NPN()
    local ic = npn:collector_current(0.7, 5.0)
    local ib = npn:base_current(0.7, 5.0)
    expect(approx(ic / 100.0, ib)).to_be(true)
end)

test("NPN/is_conducting-below-vbe-on", function()
    local npn = T.NPN()
    expect(npn:is_conducting(0.0)).to_be(false)
    expect(npn:is_conducting(0.69)).to_be(false)
end)

test("NPN/is_conducting-at-and-above-vbe-on", function()
    local npn = T.NPN()
    expect(npn:is_conducting(0.7)).to_be(true)
    expect(npn:is_conducting(1.0)).to_be(true)
end)

test("NPN/transconductance-cutoff", function()
    local npn = T.NPN()
    expect(npn:transconductance(0.0, 5.0)).to_be(0.0)
end)

test("NPN/transconductance-active", function()
    local npn = T.NPN()
    local ic = npn:collector_current(0.7, 5.0)
    local gm = npn:transconductance(0.7, 5.0)
    expect(approx(ic / 0.026, gm)).to_be(true)
end)

test("NPN/custom-params", function()
    local custom = T.BJTParams({ beta = 200, vbe_on = 0.6 })
    local n = T.NPN(custom)
    expect(n:is_conducting(0.6)).to_be(true)
    expect(n:is_conducting(0.5)).to_be(false)
end)

-- =========================================================================
-- PNP
-- =========================================================================

test("PNP/region-cutoff", function()
    local pnp = T.PNP()
    expect(pnp:region(0.0, 0.0)).to_be("cutoff")
    expect(pnp:region(-0.5, -3.0)).to_be("cutoff")
end)

test("PNP/region-active", function()
    local pnp = T.PNP()
    expect(pnp:region(-0.7, -1.0)).to_be("active")
end)

test("PNP/region-saturation", function()
    local pnp = T.PNP()
    expect(pnp:region(-0.7, -0.1)).to_be("saturation")
end)

test("PNP/collector_current-cutoff", function()
    local pnp = T.PNP()
    expect(pnp:collector_current(0.0, 0.0)).to_be(0.0)
end)

test("PNP/collector_current-conducting", function()
    local pnp = T.PNP()
    expect(pnp:collector_current(-0.7, -1.0) > 0).to_be(true)
end)

test("PNP/base_current-cutoff", function()
    local pnp = T.PNP()
    expect(pnp:base_current(0.0, 0.0)).to_be(0.0)
end)

test("PNP/base_current-equals-ic-over-beta", function()
    local pnp = T.PNP()
    local ic = pnp:collector_current(-0.7, -1.0)
    local ib = pnp:base_current(-0.7, -1.0)
    expect(approx(ic / 100.0, ib)).to_be(true)
end)

test("PNP/is_conducting-below-vbe-on", function()
    local pnp = T.PNP()
    expect(pnp:is_conducting(0.0)).to_be(false)
    expect(pnp:is_conducting(-0.5)).to_be(false)
end)

test("PNP/is_conducting-at-and-above-vbe-on", function()
    local pnp = T.PNP()
    expect(pnp:is_conducting(-0.7)).to_be(true)
    expect(pnp:is_conducting(-1.0)).to_be(true)
end)

test("PNP/transconductance-cutoff", function()
    local pnp = T.PNP()
    expect(pnp:transconductance(0.0, 0.0)).to_be(0.0)
end)

test("PNP/transconductance-conducting", function()
    local pnp = T.PNP()
    expect(pnp:transconductance(-0.7, -1.0) > 0).to_be(true)
end)

-- =========================================================================
-- CMOS Inverter
-- =========================================================================

test("CMOSInverter/has-2-transistors", function()
    local inv = T.CMOSInverter()
    local out = inv:evaluate(0.0)
    expect(out.transistor_count).to_be(2)
end)

test("CMOSInverter/not-0-is-1", function()
    local inv = T.CMOSInverter()
    local val, err = inv:evaluate_digital(0)
    expect(err).to_be_nil()
    expect(val).to_be(1)
end)

test("CMOSInverter/not-1-is-0", function()
    local inv = T.CMOSInverter()
    local val, err = inv:evaluate_digital(1)
    expect(err).to_be_nil()
    expect(val).to_be(0)
end)

test("CMOSInverter/analog-0-to-vdd", function()
    local inv = T.CMOSInverter()
    local out = inv:evaluate(0.0)
    expect(out.voltage).to_be(3.3)
    expect(out.logic_value).to_be(1)
end)

test("CMOSInverter/analog-vdd-to-0", function()
    local inv = T.CMOSInverter()
    local out = inv:evaluate(3.3)
    expect(out.voltage).to_be(0.0)
    expect(out.logic_value).to_be(0)
end)

test("CMOSInverter/analog-midpoint", function()
    local inv = T.CMOSInverter()
    local out = inv:evaluate(1.65)
    expect(out.voltage).to_be(1.65)
end)

test("CMOSInverter/static-power-zero", function()
    local inv = T.CMOSInverter()
    expect(inv:static_power()).to_be(0.0)
end)

test("CMOSInverter/dynamic-power", function()
    local inv = T.CMOSInverter()
    local p = inv:dynamic_power(1e9, 1e-15)
    local expected = 1e-15 * 3.3 * 3.3 * 1e9
    expect(approx(expected, p)).to_be(true)
end)

test("CMOSInverter/vtc-point-count", function()
    local inv = T.CMOSInverter()
    local points = inv:voltage_transfer_characteristic(10)
    expect(#points).to_be(11)
    expect(points[1][1]).to_be(0.0)
    expect(points[1][2]).to_be(3.3)
    expect(approx(3.3, points[11][1])).to_be(true)
    expect(points[11][2]).to_be(0.0)
end)

test("CMOSInverter/rejects-invalid-digital-inputs", function()
    local inv = T.CMOSInverter()
    local val, err = inv:evaluate_digital(2)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

test("CMOSInverter/accepts-custom-circuit-params", function()
    local circuit = T.CircuitParams({ vdd = 5.0 })
    local inv5 = T.CMOSInverter(circuit)
    local out = inv5:evaluate(0.0)
    expect(out.voltage).to_be(5.0)
end)

-- =========================================================================
-- CMOS NAND
-- =========================================================================

test("CMOSNand/has-4-transistors", function()
    local gate = T.CMOSNand()
    expect(gate:transistor_count()).to_be(4)
end)

for _, c in ipairs({ { 0, 0, 1 }, { 0, 1, 1 }, { 1, 0, 1 }, { 1, 1, 0 } }) do
    test(string.format("CMOSNand/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSNand()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSNand/rejects-invalid-inputs", function()
    local gate = T.CMOSNand()
    local val, err = gate:evaluate_digital(0, 3)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

test("CMOSNand/analog-both-high", function()
    local gate = T.CMOSNand()
    local out = gate:evaluate(3.3, 3.3)
    expect(out.logic_value).to_be(0)
    expect(out.voltage).to_be(0.0)
end)

test("CMOSNand/analog-both-low", function()
    local gate = T.CMOSNand()
    local out = gate:evaluate(0.0, 0.0)
    expect(out.logic_value).to_be(1)
    expect(out.voltage).to_be(3.3)
end)

-- =========================================================================
-- CMOS NOR
-- =========================================================================

for _, c in ipairs({ { 0, 0, 1 }, { 0, 1, 0 }, { 1, 0, 0 }, { 1, 1, 0 } }) do
    test(string.format("CMOSNor/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSNor()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSNor/rejects-invalid-inputs", function()
    local gate = T.CMOSNor()
    local val, err = gate:evaluate_digital(5, 0)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- CMOS AND
-- =========================================================================

for _, c in ipairs({ { 0, 0, 0 }, { 0, 1, 0 }, { 1, 0, 0 }, { 1, 1, 1 } }) do
    test(string.format("CMOSAnd/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSAnd()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSAnd/analog-6-transistors", function()
    local gate = T.CMOSAnd()
    local out = gate:evaluate(3.3, 3.3)
    expect(out.transistor_count).to_be(6)
end)

test("CMOSAnd/rejects-invalid-inputs", function()
    local gate = T.CMOSAnd()
    local val, err = gate:evaluate_digital(-1, 0)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- CMOS OR
-- =========================================================================

for _, c in ipairs({ { 0, 0, 0 }, { 0, 1, 1 }, { 1, 0, 1 }, { 1, 1, 1 } }) do
    test(string.format("CMOSOr/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSOr()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSOr/analog-6-transistors", function()
    local gate = T.CMOSOr()
    local out = gate:evaluate(0.0, 3.3)
    expect(out.transistor_count).to_be(6)
end)

test("CMOSOr/rejects-invalid-inputs", function()
    local gate = T.CMOSOr()
    local val, err = gate:evaluate_digital(0, 2)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- CMOS XOR
-- =========================================================================

for _, c in ipairs({ { 0, 0, 0 }, { 0, 1, 1 }, { 1, 0, 1 }, { 1, 1, 0 } }) do
    test(string.format("CMOSXor/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSXor()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSXor/evaluate_from_nands-matches-evaluate_digital", function()
    local gate = T.CMOSXor()
    for _, c in ipairs({{0,0},{0,1},{1,0},{1,1}}) do
        local v1, _ = gate:evaluate_digital(c[1], c[2])
        local v2, _ = gate:evaluate_from_nands(c[1], c[2])
        expect(v2).to_be(v1)
    end
end)

test("CMOSXor/analog-6-transistors", function()
    local gate = T.CMOSXor()
    local out = gate:evaluate(0.0, 3.3)
    expect(out.transistor_count).to_be(6)
end)

test("CMOSXor/rejects-invalid-inputs", function()
    local gate = T.CMOSXor()
    local val, err = gate:evaluate_digital(0, 3)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- CMOS XNOR
-- =========================================================================

for _, c in ipairs({ { 0, 0, 1 }, { 0, 1, 0 }, { 1, 0, 0 }, { 1, 1, 1 } }) do
    test(string.format("CMOSXnor/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.CMOSXnor()
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("CMOSXnor/inverse-of-xor", function()
    local gate = T.CMOSXnor()
    local xor_gate = T.CMOSXor()
    local inv = T.CMOSInverter()
    for _, c in ipairs({{0,0},{0,1},{1,0},{1,1}}) do
        local xnor_val, _ = gate:evaluate_digital(c[1], c[2])
        local xor_val, _  = xor_gate:evaluate_digital(c[1], c[2])
        local not_xor, _  = inv:evaluate_digital(xor_val)
        expect(xnor_val).to_be(not_xor)
    end
end)

test("CMOSXnor/analog-8-transistors", function()
    local gate = T.CMOSXnor()
    local out = gate:evaluate(0.0, 3.3)
    expect(out.transistor_count).to_be(8)
end)

test("CMOSXnor/rejects-invalid-inputs", function()
    local gate = T.CMOSXnor()
    local val, err = gate:evaluate_digital(0, 3)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- TTL NAND
-- =========================================================================

for _, c in ipairs({ { 0, 0, 1 }, { 0, 1, 1 }, { 1, 0, 1 }, { 1, 1, 0 } }) do
    test(string.format("TTLNand/truth-table/%d-%d", c[1], c[2]), function()
        local gate = T.TTLNand(5.0)
        local val, err = gate:evaluate_digital(c[1], c[2])
        expect(err).to_be_nil()
        expect(val).to_be(c[3])
    end)
end

test("TTLNand/has-3-transistors", function()
    local gate = T.TTLNand(5.0)
    local out = gate:evaluate(5.0, 5.0)
    expect(out.transistor_count).to_be(3)
end)

test("TTLNand/analog-both-high", function()
    local gate = T.TTLNand(5.0)
    local out = gate:evaluate(5.0, 5.0)
    expect(out.voltage).to_be(0.2)
    expect(out.logic_value).to_be(0)
end)

test("TTLNand/analog-one-low", function()
    local gate = T.TTLNand(5.0)
    local out = gate:evaluate(0.0, 5.0)
    expect(approx(4.3, out.voltage)).to_be(true)
    expect(out.logic_value).to_be(1)
end)

test("TTLNand/static-power-milliwatts", function()
    local gate = T.TTLNand(5.0)
    local p = gate:static_power()
    expect(p > 0.001).to_be(true)
end)

test("TTLNand/rejects-invalid-inputs", function()
    local gate = T.TTLNand(5.0)
    local val, err = gate:evaluate_digital(2, 0)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

test("TTLNand/propagation-delay-10ns", function()
    local gate = T.TTLNand(5.0)
    local out = gate:evaluate(5.0, 5.0)
    expect(approx(10e-9, out.propagation_delay)).to_be(true)
end)

test("TTLNand/custom-vcc", function()
    local g2 = T.TTLNand(3.3)
    expect(g2.vcc).to_be(3.3)
end)

-- =========================================================================
-- RTL Inverter
-- =========================================================================

test("RTLInverter/not-0-is-1", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local val, err = gate:evaluate_digital(0)
    expect(err).to_be_nil()
    expect(val).to_be(1)
end)

test("RTLInverter/not-1-is-0", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local val, err = gate:evaluate_digital(1)
    expect(err).to_be_nil()
    expect(val).to_be(0)
end)

test("RTLInverter/has-1-transistor", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local out = gate:evaluate(0.0)
    expect(out.transistor_count).to_be(1)
end)

test("RTLInverter/output-vcc-when-low", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local out = gate:evaluate(0.0)
    expect(out.voltage).to_be(5.0)
end)

test("RTLInverter/output-near-vcesat-when-high", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local out = gate:evaluate(5.0)
    expect(out.voltage <= 0.3).to_be(true)
end)

test("RTLInverter/propagation-delay-50ns", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local out = gate:evaluate(5.0)
    expect(approx(50e-9, out.propagation_delay)).to_be(true)
end)

test("RTLInverter/rejects-invalid-digital-inputs", function()
    local gate = T.RTLInverter(5.0, 10000, 1000)
    local val, err = gate:evaluate_digital(5)
    expect(val).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- Amplifier Analysis
-- =========================================================================

test("amplifier/common-source/negative-gain", function()
    local nmos = T.NMOS()
    local result = T.analyze_common_source(nmos, 1.0, 3.3, 10000, 1e-12)
    expect(result.voltage_gain < 0).to_be(true)
end)

test("amplifier/common-source/high-input-impedance", function()
    local nmos = T.NMOS()
    local result = T.analyze_common_source(nmos, 1.0, 3.3, 10000, 1e-12)
    expect(result.input_impedance).to_be(1e12)
end)

test("amplifier/common-source/output-impedance-equals-rd", function()
    local nmos = T.NMOS()
    local result = T.analyze_common_source(nmos, 1.0, 3.3, 10000, 1e-12)
    expect(result.output_impedance).to_be(10000)
end)

test("amplifier/common-source/positive-bandwidth", function()
    local nmos = T.NMOS()
    local result = T.analyze_common_source(nmos, 1.0, 3.3, 10000, 1e-12)
    expect(result.bandwidth > 0).to_be(true)
end)

test("amplifier/common-source/operating-point-fields", function()
    local nmos = T.NMOS()
    local result = T.analyze_common_source(nmos, 1.0, 3.3, 10000, 1e-12)
    expect(result.operating_point.vgs).is_not.to_be_nil()
    expect(result.operating_point.vds).is_not.to_be_nil()
    expect(result.operating_point.ids).is_not.to_be_nil()
    expect(result.operating_point.gm).is_not.to_be_nil()
end)

test("amplifier/common-emitter/negative-gain", function()
    local npn = T.NPN()
    local result = T.analyze_common_emitter(npn, 0.7, 5.0, 1000, 1e-12)
    expect(result.voltage_gain < 0).to_be(true)
end)

test("amplifier/common-emitter/finite-input-impedance", function()
    local npn = T.NPN()
    local result = T.analyze_common_emitter(npn, 0.7, 5.0, 1000, 1e-12)
    expect(result.input_impedance > 0).to_be(true)
    expect(result.input_impedance < 1e12).to_be(true)
end)

test("amplifier/common-emitter/output-impedance-equals-rc", function()
    local npn = T.NPN()
    local result = T.analyze_common_emitter(npn, 0.7, 5.0, 1000, 1e-12)
    expect(result.output_impedance).to_be(1000)
end)

test("amplifier/common-emitter/operating-point-fields", function()
    local npn = T.NPN()
    local result = T.analyze_common_emitter(npn, 0.7, 5.0, 1000, 1e-12)
    local op = result.operating_point
    expect(op.vbe).is_not.to_be_nil()
    expect(op.vce).is_not.to_be_nil()
    expect(op.ic).is_not.to_be_nil()
    expect(op.ib).is_not.to_be_nil()
    expect(op.gm).is_not.to_be_nil()
end)

test("amplifier/common-emitter/high-impedance-in-cutoff", function()
    local npn = T.NPN()
    local result = T.analyze_common_emitter(npn, 0.0, 5.0, 1000, 1e-12)
    expect(result.input_impedance).to_be(1e12)
end)

-- =========================================================================
-- Noise Margins
-- =========================================================================

test("noise-margins/cmos-inverter", function()
    local inv = T.CMOSInverter()
    local nm, err = T.compute_noise_margins(inv)
    expect(err).to_be_nil()
    expect(nm.vol).to_be(0.0)
    expect(nm.voh).to_be(3.3)
    expect(approx(0.4 * 3.3, nm.vil)).to_be(true)
    expect(approx(0.6 * 3.3, nm.vih)).to_be(true)
    expect(nm.nml > 0).to_be(true)
    expect(nm.nmh > 0).to_be(true)
end)

test("noise-margins/ttl-nand", function()
    local gate = T.TTLNand(5.0)
    local nm, err = T.compute_noise_margins(gate)
    expect(err).to_be_nil()
    expect(nm.vol).to_be(0.2)
    expect(approx(4.3, nm.voh)).to_be(true)
    expect(nm.vil).to_be(0.8)
    expect(nm.vih).to_be(2.0)
    expect(approx(0.6, nm.nml)).to_be(true)
    expect(approx(2.3, nm.nmh)).to_be(true)
end)

test("noise-margins/unsupported-gate-error", function()
    local nm, err = T.compute_noise_margins({ foo = "bar" })
    expect(nm).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- Power Analysis
-- =========================================================================

test("power-analysis/cmos-zero-static-power", function()
    local inv = T.CMOSInverter()
    local pa, err = T.analyze_power(inv, 1e9, 1e-15, 0.5)
    expect(err).to_be_nil()
    expect(pa.static_power).to_be(0.0)
    expect(pa.dynamic_power > 0).to_be(true)
    expect(pa.total_power).to_be(pa.static_power + pa.dynamic_power)
end)

test("power-analysis/ttl-significant-static-power", function()
    local gate = T.TTLNand(5.0)
    local pa, err = T.analyze_power(gate, 1e6, 1e-12, 0.5)
    expect(err).to_be_nil()
    expect(pa.static_power > 0).to_be(true)
end)

test("power-analysis/energy-per-switch", function()
    local inv = T.CMOSInverter()
    local pa, _ = T.analyze_power(inv, 1e9, 1e-15, 0.5)
    local expected = 1e-15 * 3.3 * 3.3
    expect(approx(expected, pa.energy_per_switch)).to_be(true)
end)

test("power-analysis/cmos-nand", function()
    local gate = T.CMOSNand()
    local pa, err = T.analyze_power(gate, 1e9, 1e-15, 0.5)
    expect(err).to_be_nil()
    expect(pa.static_power).to_be(0.0)
end)

test("power-analysis/cmos-nor", function()
    local gate = T.CMOSNor()
    local pa, err = T.analyze_power(gate, 1e9, 1e-15, 0.5)
    expect(err).to_be_nil()
    expect(pa.static_power).to_be(0.0)
end)

test("power-analysis/unsupported-gate-error", function()
    local pa, err = T.analyze_power({}, 1e9, 1e-15, 0.5)
    expect(pa).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- Timing Analysis
-- =========================================================================

test("timing-analysis/cmos-inverter-positive-delays", function()
    local inv = T.CMOSInverter()
    local ta, err = T.analyze_timing(inv, 1e-15)
    expect(err).to_be_nil()
    expect(ta.tphl > 0).to_be(true)
    expect(ta.tplh > 0).to_be(true)
    expect(ta.tpd > 0).to_be(true)
    expect(ta.rise_time > 0).to_be(true)
    expect(ta.fall_time > 0).to_be(true)
    expect(ta.max_frequency > 0).to_be(true)
end)

test("timing-analysis/tpd-average-of-tphl-and-tplh", function()
    local inv = T.CMOSInverter()
    local ta, _ = T.analyze_timing(inv, 1e-15)
    expect(approx((ta.tphl + ta.tplh) / 2.0, ta.tpd)).to_be(true)
end)

test("timing-analysis/max-frequency", function()
    local inv = T.CMOSInverter()
    local ta, _ = T.analyze_timing(inv, 1e-15)
    expect(approx(1.0 / (2.0 * ta.tpd), ta.max_frequency)).to_be(true)
end)

test("timing-analysis/ttl-fixed-characteristics", function()
    local gate = T.TTLNand(5.0)
    local ta, err = T.analyze_timing(gate, 1e-12)
    expect(err).to_be_nil()
    expect(approx(7e-9, ta.tphl)).to_be(true)
    expect(approx(11e-9, ta.tplh)).to_be(true)
    expect(approx(15e-9, ta.rise_time)).to_be(true)
    expect(approx(10e-9, ta.fall_time)).to_be(true)
end)

test("timing-analysis/cmos-nand", function()
    local gate = T.CMOSNand()
    local ta, err = T.analyze_timing(gate, 1e-15)
    expect(err).to_be_nil()
    expect(ta.tpd > 0).to_be(true)
end)

test("timing-analysis/cmos-nor", function()
    local gate = T.CMOSNor()
    local ta, err = T.analyze_timing(gate, 1e-15)
    expect(err).to_be_nil()
    expect(ta.tpd > 0).to_be(true)
end)

test("timing-analysis/unsupported-gate-error", function()
    local ta, err = T.analyze_timing({}, 1e-15)
    expect(ta).to_be_nil()
    expect(err).is_not.to_be_nil()
end)

-- =========================================================================
-- CMOS vs TTL Comparison
-- =========================================================================

test("compare_cmos_vs_ttl/returns-sections", function()
    local result = T.compare_cmos_vs_ttl(1e6, 1e-12)
    expect(result.cmos).is_not.to_be_nil()
    expect(result.ttl).is_not.to_be_nil()
end)

test("compare_cmos_vs_ttl/cmos-lower-static-power", function()
    local result = T.compare_cmos_vs_ttl(1e6, 1e-12)
    expect(result.cmos.static_power_w < result.ttl.static_power_w).to_be(true)
end)

test("compare_cmos_vs_ttl/transistor-counts", function()
    local result = T.compare_cmos_vs_ttl(1e6, 1e-12)
    expect(result.cmos.transistor_count).to_be(4)
    expect(result.ttl.transistor_count).to_be(3)
end)

test("compare_cmos_vs_ttl/positive-propagation-delay", function()
    local result = T.compare_cmos_vs_ttl(1e6, 1e-12)
    expect(result.cmos.propagation_delay_s > 0).to_be(true)
    expect(result.ttl.propagation_delay_s > 0).to_be(true)
end)

-- =========================================================================
-- CMOS Scaling
-- =========================================================================

test("demonstrate_cmos_scaling/6-default-nodes", function()
    local results = T.demonstrate_cmos_scaling()
    expect(#results).to_be(6)
end)

test("demonstrate_cmos_scaling/first-node-180nm", function()
    local results = T.demonstrate_cmos_scaling()
    expect(approx(180, results[1].node_nm)).to_be(true)
end)

test("demonstrate_cmos_scaling/last-node-3nm", function()
    local results = T.demonstrate_cmos_scaling()
    expect(approx(3, results[6].node_nm)).to_be(true)
end)

test("demonstrate_cmos_scaling/vdd-decreases", function()
    local results = T.demonstrate_cmos_scaling()
    expect(results[1].vdd_v > results[6].vdd_v).to_be(true)
end)

test("demonstrate_cmos_scaling/leakage-increases", function()
    local results = T.demonstrate_cmos_scaling()
    expect(results[6].leakage_current_a > results[1].leakage_current_a).to_be(true)
end)

test("demonstrate_cmos_scaling/custom-node-list", function()
    local results = T.demonstrate_cmos_scaling({ 180e-9, 45e-9 })
    expect(#results).to_be(2)
    expect(approx(180, results[1].node_nm)).to_be(true)
    expect(approx(45, results[2].node_nm)).to_be(true)
end)

test("demonstrate_cmos_scaling/positive-max-frequency", function()
    local results = T.demonstrate_cmos_scaling()
    for _, r in ipairs(results) do
        expect(r.max_frequency_hz > 0).to_be(true)
    end
end)

-- =========================================================================
-- Result type constructors
-- =========================================================================

test("result-constructors/AmplifierAnalysis-defaults", function()
    local a = T.AmplifierAnalysis({})
    expect(a.voltage_gain).to_be(0.0)
    expect(a.transconductance).to_be(0.0)
end)

test("result-constructors/NoiseMargins-defaults", function()
    local nm = T.NoiseMargins({})
    expect(nm.vol).to_be(0.0)
    expect(nm.nml).to_be(0.0)
end)

test("result-constructors/PowerAnalysis-defaults", function()
    local pa = T.PowerAnalysis({})
    expect(pa.static_power).to_be(0.0)
    expect(pa.total_power).to_be(0.0)
end)

test("result-constructors/TimingAnalysis-defaults", function()
    local ta = T.TimingAnalysis({})
    expect(ta.tpd).to_be(0.0)
    expect(ta.max_frequency).to_be(0.0)
end)

os.exit(Harness.run_main(suite), true)
