package com.codingadventures.wasmvalidator;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.wasmtypes.WasmModule;
import com.codingadventures.wasmtypes.WasmTypes;
import com.codingadventures.wasmtypes.WasmTypes.ExternalKind;
import com.codingadventures.wasmtypes.WasmTypes.ValueType;

public final class WasmValidatorTest {

    private WasmValidatorTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "exposesVersion", WasmValidatorTest::exposesVersion);
        add(suite, "returnsValidatedModuleWrapper", WasmValidatorTest::returnsValidatedModuleWrapper);
        add(suite, "rejectsMultipleMemories", WasmValidatorTest::rejectsMultipleMemories);
        add(suite, "allowsImportedGlobalInConstExpr", WasmValidatorTest::allowsImportedGlobalInConstExpr);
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

    static void exposesVersion() throws Exception {
        expect(WasmValidator.VERSION).toBe("0.1.0");
    }

    static void returnsValidatedModuleWrapper() throws Exception {
        WasmModule module = new WasmModule();
        WasmValidator.ValidatedModule validated = WasmValidator.validate(module);

        expect(validated.module()).toBeSameAs(module);
        expect(validated.funcTypes().size()).toBe(0);
    }

    static void rejectsMultipleMemories() throws Exception {
        WasmModule module = new WasmModule();
        module.memories.add(new WasmTypes.MemoryType(new WasmTypes.Limits(1, null)));
        module.memories.add(new WasmTypes.MemoryType(new WasmTypes.Limits(1, null)));

        WasmValidator.ValidationError error = null;
        try {
            WasmValidator.validateStructure(module);
        } catch (WasmValidator.ValidationError e) {
            error = e;
        }

        expect(error).toBeNotNull();
        expect(error.kind()).toBe(WasmValidator.ValidationErrorKind.MULTIPLE_MEMORIES);
    }

    static void allowsImportedGlobalInConstExpr() throws Exception {
        WasmModule module = new WasmModule();
        module.imports.add(new WasmTypes.Import(
                "env",
                "seed",
                ExternalKind.GLOBAL,
                new WasmTypes.GlobalType(ValueType.I32, false)
        ));
        module.globals.add(new WasmTypes.Global(
                new WasmTypes.GlobalType(ValueType.I32, false),
                new byte[]{0x23, 0x00, 0x0B}
        ));

        WasmValidator.IndexSpaces indexSpaces = WasmValidator.validateStructure(module);

        expect(indexSpaces.globalTypes().size()).toBe(2);
    }
}
