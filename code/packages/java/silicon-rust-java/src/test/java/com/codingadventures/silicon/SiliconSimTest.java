// ============================================================================
// SiliconSimTest.java — test-bootstrap (L0 runner) tests for the silicon JNI bindings
// ============================================================================
//
// These tests require the Rust cdylib to be built before running:
//
//   cargo build -p silicon-rust-jni --release
//
// The library path is configured in build.gradle.kts via jvmArgs.

package com.codingadventures.silicon;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

/**
 * The suite runs on test-bootstrap's L0 runner (no JUnit). The native library
 * is required: a missing cdylib makes every case fail rather than skip.
 */
public final class SiliconSimTest {

    private SiliconSimTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "testKBoltzmann", SiliconSimTest::testKBoltzmann);
        add(suite, "testQElectron", SiliconSimTest::testQElectron);
        add(suite, "testEps0", SiliconSimTest::testEps0);
        add(suite, "testEpsSi", SiliconSimTest::testEpsSi);
        add(suite, "testEpsOx", SiliconSimTest::testEpsOx);
        add(suite, "testNiAt300K", SiliconSimTest::testNiAt300K);
        add(suite, "testEgSiAt300K", SiliconSimTest::testEgSiAt300K);
        add(suite, "testMuN300K", SiliconSimTest::testMuN300K);
        add(suite, "testMuP300K", SiliconSimTest::testMuP300K);
        add(suite, "testThermalVoltageAt300K", SiliconSimTest::testThermalVoltageAt300K);
        add(suite, "testIntrinsicConcentrationAt300K", SiliconSimTest::testIntrinsicConcentrationAt300K);
        add(suite, "testIntrinsicConcentrationInvalidTemp", SiliconSimTest::testIntrinsicConcentrationInvalidTemp);
        add(suite, "testFermiPotentialP", SiliconSimTest::testFermiPotentialP);
        add(suite, "testFermiPotentialN", SiliconSimTest::testFermiPotentialN);
        add(suite, "testFermiPotentialInvalidKind", SiliconSimTest::testFermiPotentialInvalidKind);
        add(suite, "testPnJunctionBuiltInVoltage", SiliconSimTest::testPnJunctionBuiltInVoltage);
        add(suite, "testPnJunctionDepletionWidth", SiliconSimTest::testPnJunctionDepletionWidth);
        add(suite, "testPnJunctionSaturationCurrent", SiliconSimTest::testPnJunctionSaturationCurrent);
        add(suite, "testPnJunctionCurrent", SiliconSimTest::testPnJunctionCurrent);
        add(suite, "testMosfetThresholdVoltageNmos", SiliconSimTest::testMosfetThresholdVoltageNmos);
        add(suite, "testMosfetThresholdVoltageInvalidType", SiliconSimTest::testMosfetThresholdVoltageInvalidType);
        add(suite, "testEvaluateLevel1DefaultsInSaturation", SiliconSimTest::testEvaluateLevel1DefaultsInSaturation);
        add(suite, "testEvaluateLevel1DefaultsCutoff", SiliconSimTest::testEvaluateLevel1DefaultsCutoff);
        add(suite, "testEvaluateLevel1FieldsAreNumbers", SiliconSimTest::testEvaluateLevel1FieldsAreNumbers);
        add(suite, "testDepositOnEmpty", SiliconSimTest::testDepositOnEmpty);
        add(suite, "testDepositNullCsIsEmpty", SiliconSimTest::testDepositNullCsIsEmpty);
        add(suite, "testDepositPrependsLayer", SiliconSimTest::testDepositPrependsLayer);
        add(suite, "testDepositRejectsInjectedMaterial", SiliconSimTest::testDepositRejectsInjectedMaterial);
        add(suite, "testDepositRejectsColonInMaterial", SiliconSimTest::testDepositRejectsColonInMaterial);
        add(suite, "testEtch", SiliconSimTest::testEtch);
        add(suite, "testImplant", SiliconSimTest::testImplant);
        add(suite, "testDiffuse", SiliconSimTest::testDiffuse);
        add(suite, "testDiffuseWithTemp", SiliconSimTest::testDiffuseWithTemp);
        add(suite, "testDealGroveOxidation", SiliconSimTest::testDealGroveOxidation);
        add(suite, "testDealGroveOxidationCustom", SiliconSimTest::testDealGroveOxidationCustom);
        add(suite, "testImplantRange", SiliconSimTest::testImplantRange);
        add(suite, "testImplantRangeUnknown", SiliconSimTest::testImplantRangeUnknown);
        add(suite, "testDiffusivityCm2PerS", SiliconSimTest::testDiffusivityCm2PerS);
        add(suite, "testDiffusivityUnknownSpecies", SiliconSimTest::testDiffusivityUnknownSpecies);
        add(suite, "testProcessFlowBuildsCrossSection", SiliconSimTest::testProcessFlowBuildsCrossSection);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }

    /** Asserts {@code cond}, reporting {@code message} when it does not hold. */
    private static void require(boolean cond, String message) {
        if (!cond) {
            throw new BootstrapAssertionError(message);
        }
    }

    /** Asserts |expected - actual| <= delta (NaN never passes). */
    private static void near(double expected, double actual, double delta) {
        if (!(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                "expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    // ---------------------------------------------------------------- constants

    static void testKBoltzmann() {
        double k = SiliconSim.kBoltzmann();
        // Exact CODATA 2018 value
        near(1.380649e-23, k, 1e-30);
    }

    static void testQElectron() {
        double q = SiliconSim.qElectron();
        near(1.602176634e-19, q, 1e-27);
    }

    static void testEps0() {
        double e0 = SiliconSim.eps0();
        require(e0 > 8.8e-12 && e0 < 8.9e-12, "ε₀ should be ~8.85e-12 F/m");
    }

    static void testEpsSi() {
        double eSi = SiliconSim.epsSi();
        require(eSi > 1.0e-10 && eSi < 1.1e-10, "ε_Si should be ~1.04e-10 F/m");
    }

    static void testEpsOx() {
        double eOx = SiliconSim.epsOx();
        require(eOx > 3.4e-11 && eOx < 3.5e-11, "ε_ox should be ~3.45e-11 F/m");
    }

    static void testNiAt300K() {
        double ni = SiliconSim.niAt300K();
        near(1.0e16, ni, 1.0);
    }

    static void testEgSiAt300K() {
        double eg = SiliconSim.egSiAt300K();
        near(1.12, eg, 1e-6);
    }

    static void testMuN300K() {
        double muN = SiliconSim.muN300K();
        // 1350 cm²/V·s = 0.135 m²/V·s
        near(0.135, muN, 1e-4);
    }

    static void testMuP300K() {
        double muP = SiliconSim.muP300K();
        // 480 cm²/V·s = 0.048 m²/V·s
        near(0.048, muP, 1e-4);
    }

    // --------------------------------------------------------- device-physics

    static void testThermalVoltageAt300K() {
        double vt = SiliconSim.thermalVoltage(300.0);
        // kT/q at 300 K ≈ 25.85 mV
        near(0.025852, vt, 1e-4);
    }

    static void testIntrinsicConcentrationAt300K() {
        double ni = SiliconSim.intrinsicConcentration(300.0);
        require(ni > 1e14 && ni < 1e18, "n_i(300 K) should be reasonable");
    }

    static void testIntrinsicConcentrationInvalidTemp() {
        expectThrown(() ->
                SiliconSim.intrinsicConcentration(-1.0)).toThrow(SiliconException.class);
    }

    static void testFermiPotentialP() {
        // p-type silicon, typical doping
        double phi = SiliconSim.fermiPotential(1e23, "p", 300.0);
        require(phi > 0.0 && phi < 1.0, "φ_F for p-type should be small positive");
    }

    static void testFermiPotentialN() {
        double phi = SiliconSim.fermiPotential(1e23, "n", 300.0);
        // Rust device-physics convention: φ_F for n-type = −V_T·ln(N/nᵢ) < 0
        require(phi < 0.0, "φ_F for n-type should be negative");
    }

    static void testFermiPotentialInvalidKind() {
        expectThrown(() ->
                SiliconSim.fermiPotential(1e23, "x", 300.0)).toThrow(SiliconException.class);
    }

    static void testPnJunctionBuiltInVoltage() {
        double vbi = SiliconSim.pnJunctionBuiltInVoltage(1e23, 1e22, 300.0);
        // Built-in voltage should be in the range 0.5–1.2 V for Si at room temp
        require(vbi > 0.5 && vbi < 1.2,
                "V_bi should be ~0.7 V, got " + vbi);
    }

    static void testPnJunctionDepletionWidth() {
        double w = SiliconSim.pnJunctionDepletionWidth(1e23, 1e22, 300.0, 0.0);
        require(w > 0.0, "depletion width should be positive");
    }

    static void testPnJunctionSaturationCurrent() {
        double is = SiliconSim.pnJunctionSaturationCurrent(
                1e23, 1e22, 1e-8, 300.0, 1e-6, 1e-6);
        require(is > 0.0 && is < 1.0, "I_S should be small but positive");
    }

    static void testPnJunctionCurrent() {
        // Forward-biased junction at 0.6 V
        double i = SiliconSim.pnJunctionCurrent(
                1e23, 1e22, 1e-8, 300.0, 1e-6, 1e-6, 0.6);
        require(i > 0.0, "forward-bias current should be positive");
    }

    static void testMosfetThresholdVoltageNmos() {
        double vt = SiliconSim.mosfetThresholdVoltage(
                "NMOS", 130e-9, 1e-6, 2e-9, 1e24, -0.05, 0.0, 300.0, 0.0);
        // N_body = 1e24 m⁻³ (1e18 cm⁻³) is a heavily-doped body, yielding
        // phi_f ≈ 0.476 V, gamma ≈ 0.334 V^½, and V_t ≈ 1.228 V.
        require(vt > 1.0 && vt < 1.5,
                "V_t(NMOS) should be ~1.228 V for N_body=1e24 m⁻³, got " + vt);
    }

    static void testMosfetThresholdVoltageInvalidType() {
        expectThrown(() ->
                SiliconSim.mosfetThresholdVoltage(
                        "XMOS", 130e-9, 1e-6, 2e-9, 1e24, 0.0, 0.0, 300.0, 0.0)).toThrow(SiliconException.class);
    }

    // ---------------------------------------------------------- mosfet-models

    static void testEvaluateLevel1DefaultsInSaturation() {
        // Default 130 nm NMOS, V_GS = 1.8 V (well above V_t), V_DS = 1.8 V
        MosResult r = SiliconSim.evaluateLevel1Defaults(1.8, 1.8, 0.0, 300.15);
        expect(r).toBeNotNull();
        expect(r.region).toBe("saturation");
        require(r.id > 0.0, "Id should be positive in saturation");
        require(r.gm > 0.0, "gm should be positive");
    }

    static void testEvaluateLevel1DefaultsCutoff() {
        // V_GS = 0 V (below V_t = 0.42 V), V_DS = 1.8 V
        MosResult r = SiliconSim.evaluateLevel1Defaults(0.0, 1.8, 0.0, 300.15);
        expect(r).toBeNotNull();
        // Should be cutoff or subthreshold
        require(r.region.equals("cutoff") || r.region.equals("subthreshold"),
                "expected cutoff/subthreshold, got " + r.region);
    }

    static void testEvaluateLevel1FieldsAreNumbers() {
        MosResult r = SiliconSim.evaluateLevel1(
                0.42, 220e-6, 0.05, 0.27, 0.84, 1e-6, 130e-9, 1.4,
                1.8, 1.8, 0.0, 300.15);
        expect(r).toBeNotNull();
        require(!Double.isNaN(r.id), "id should not be NaN");
        require(!Double.isNaN(r.gm), "gm should not be NaN");
        require(!Double.isNaN(r.gds), "gds should not be NaN");
        require(!Double.isNaN(r.gmb), "gmb should not be NaN");
        require(!Double.isNaN(r.cgs), "cgs should not be NaN");
        require(!Double.isNaN(r.cgd), "cgd should not be NaN");
        require(!Double.isNaN(r.cgb), "cgb should not be NaN");
        require(!Double.isNaN(r.cbs), "cbs should not be NaN");
        require(!Double.isNaN(r.cbd), "cbd should not be NaN");
        expect(r.region).toBeNotNull();
    }

    // ------------------------------------------------ fab-process-simulation

    static void testDepositOnEmpty() {
        String cs = SiliconSim.deposit("", "Si", 500.0);
        expect(cs).toBe("Si:500.0");
    }

    static void testDepositNullCsIsEmpty() {
        // null cs should be treated as "" (empty cross-section)
        String cs = SiliconSim.deposit(null, "Si", 500.0);
        expect(cs).toBe("Si:500.0");
    }

    static void testDepositPrependsLayer() {
        String cs = SiliconSim.deposit("Si:500.0", "SiO2", 4.8);
        require(cs.startsWith("SiO2:"), "new layer should be on top");
        require(cs.contains("|Si:"), "original layer should remain");
    }

    static void testDepositRejectsInjectedMaterial() {
        expectThrown(() ->
                SiliconSim.deposit("", "Si|Evil", 10.0)).toThrow(SiliconException.class);
    }

    static void testDepositRejectsColonInMaterial() {
        expectThrown(() ->
                SiliconSim.deposit("", "Si:100", 10.0)).toThrow(SiliconException.class);
    }

    static void testEtch() {
        String cs = SiliconSim.etch("SiO2:4.8|Si:500.0", "SiO2", 2.0);
        expect(cs).toBeNotNull();
        // Partial etch: SiO2 layer should be thinner or removed
    }

    static void testImplant() {
        String cs = SiliconSim.implant("Si:500.0", "B", 30.0, 1e13);
        expect(cs).toBeNotNull();
        // Implant doesn't change the stack geometry in the v0.1 model
        require(cs.contains("Si:"), "Si layer should still be there");
    }

    static void testDiffuse() {
        String cs = SiliconSim.diffuse("Si:500.0", 30.0);
        expect(cs).toBeNotNull();
    }

    static void testDiffuseWithTemp() {
        String cs = SiliconSim.diffuseWithTemp("Si:500.0", 30.0, 1000.0);
        expect(cs).toBeNotNull();
    }

    static void testDealGroveOxidation() {
        // Start with a Si substrate and grow oxide for 5 minutes
        String cs = SiliconSim.dealGroveOxidation("Si:500.0", 5.0);
        expect(cs).toBeNotNull();
        require(cs.startsWith("SiO2:"), "oxide should be on top");
        require(cs.contains("|Si:"), "Si substrate should remain");
    }

    static void testDealGroveOxidationCustom() {
        double a = 0.165;   // µm (dry O₂, 1000 °C)
        double b = 0.0117;  // µm²/hr
        String cs = SiliconSim.dealGroveOxidationCustom("Si:500.0", 5.0, a, b);
        expect(cs).toBeNotNull();
        require(cs.startsWith("SiO2:"), "oxide should be on top");
    }

    static void testImplantRange() {
        double[] rng = SiliconSim.implantRange("B", 30.0);
        expect(rng).toBeNotNull();
        expect(rng.length).toBe(2);
        // Boron at 30 keV: Rp ≈ 92 nm, straggle ≈ 38 nm
        require(rng[0] > 0, "Rp should be positive");
        require(rng[1] > 0, "straggle should be positive");
        near(92.0, rng[0], 1.0);
        near(38.0, rng[1], 1.0);
    }

    static void testImplantRangeUnknown() {
        expectThrown(() ->
                SiliconSim.implantRange("Xe", 30.0)).toThrow(SiliconException.class);
    }

    static void testDiffusivityCm2PerS() {
        // Boron diffusivity at 1000 °C should be ~1e-14 cm²/s
        double d = SiliconSim.diffusivityCm2PerS("B", 1000.0);
        require(d > 0.0, "diffusivity should be positive for known species");
        near(1e-14, d, 1e-16);
    }

    static void testDiffusivityUnknownSpecies() {
        // Unknown species → conservative fallback of 1e-14 cm²/s (same as Boron at 1000 °C).
        // The function is infallible; it never throws even for unknown species.
        double d = SiliconSim.diffusivityCm2PerS("Xe", 1000.0);
        near(1e-14, d, 1e-16);
    }

    // ------------------------------------------------------- full process flow

    static void testProcessFlowBuildsCrossSection() {
        // Simulate a minimal NMOS gate stack
        String cs = SiliconSim.deposit("", "Si", 500.0);            // Si substrate
        cs = SiliconSim.dealGroveOxidation(cs, 5.0);                // grow gate oxide
        cs = SiliconSim.deposit(cs, "Poly", 50.0);                  // poly gate

        require(cs.startsWith("Poly:"), "poly should be on top");
        require(cs.contains("|SiO2:"), "oxide should be in middle");
        require(cs.contains("|Si:"), "substrate should be at bottom");
    }
}
