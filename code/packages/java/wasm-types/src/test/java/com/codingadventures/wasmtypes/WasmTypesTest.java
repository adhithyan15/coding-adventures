package com.codingadventures.wasmtypes;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class WasmTypesTest {

    private WasmTypesTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "buildsFunctionTypesAndModuleContainers", WasmTypesTest::buildsFunctionTypesAndModuleContainers);
        add(suite, "preservesBytePayloadsInStructuralTypes", WasmTypesTest::preservesBytePayloadsInStructuralTypes);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    static void buildsFunctionTypesAndModuleContainers() throws Exception {
        WasmTypes.FuncType signature = WasmTypes.makeFuncType(
                List.of(WasmTypes.ValueType.I32),
                List.of(WasmTypes.ValueType.I64)
        );

        WasmModule module = new WasmModule();
        module.types.add(signature);
        module.functions.add(0);

        expect(module.types.size()).toBe(1);
        expect(signature.params().get(0)).toBe(WasmTypes.ValueType.I32);
        expect(signature.results().get(0)).toBe(WasmTypes.ValueType.I64);
        expect(module.start).toBeNull();
    }

    static void preservesBytePayloadsInStructuralTypes() throws Exception {
        WasmTypes.Global global = new WasmTypes.Global(
                new WasmTypes.GlobalType(WasmTypes.ValueType.I32, false),
                new byte[]{0x41, 0x2A, 0x0B}
        );
        WasmTypes.DataSegment segment = new WasmTypes.DataSegment(0, new byte[]{0x41, 0x00, 0x0B}, new byte[]{1, 2, 3});

        expect(global.initExpr().length).toBe(3);
        expect(segment.data().length).toBe(3);
    }
}
