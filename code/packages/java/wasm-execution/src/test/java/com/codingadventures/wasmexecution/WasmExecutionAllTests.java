package com.codingadventures.wasmexecution;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;

/**
 * Single entry point for this package's test-bootstrap suite: every test
 * class registers its cases into one L0 Suite, so one TAP run covers them all.
 */
public final class WasmExecutionAllTests {
    private WasmExecutionAllTests() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        WasmExecutionHelpersTest.register(suite);
        WasmExecutionTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
