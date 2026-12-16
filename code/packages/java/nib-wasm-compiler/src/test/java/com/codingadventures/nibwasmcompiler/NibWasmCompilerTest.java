package com.codingadventures.nibwasmcompiler;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.wasmruntime.WasmRuntime;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public final class NibWasmCompilerTest {

    private NibWasmCompilerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "compilesSimpleFunction", NibWasmCompilerTest::compilesSimpleFunction);
        add(suite, "aliasesPackSource", NibWasmCompilerTest::aliasesPackSource);
        add(suite, "runsAnswerThroughRuntime", NibWasmCompilerTest::runsAnswerThroughRuntime);
        add(suite, "runsWrappingAdditionThroughRuntime", NibWasmCompilerTest::runsWrappingAdditionThroughRuntime);
        add(suite, "writesWasmBytes", NibWasmCompilerTest::writesWasmBytes);
        add(suite, "reportsInvalidNib", NibWasmCompilerTest::reportsInvalidNib);
        add(suite, "rejectsExcessiveExpressionNesting", NibWasmCompilerTest::rejectsExcessiveExpressionNesting);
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

    /** Mirrors assertThrows(PackageError.class, ...): fails unless compileSource throws PackageError. */
    private static NibWasmCompiler.PackageError packageError(String source) {
        try {
            NibWasmCompiler.compileSource(source);
        } catch (NibWasmCompiler.PackageError e) {
            return e;
        }
        expect(false).toBeTrue();
        return null;
    }

    static void compilesSimpleFunction() throws Exception {
        NibWasmCompiler.PackageResult result = NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }");
        expect(result.wasmBytes().length > 8).toBeTrue();
        expect(result.functions().get(0).name()).toBe("answer");
    }

    static void aliasesPackSource() throws Exception {
        expect(NibWasmCompiler.packSource("fn answer() -> u4 { return 7; }").wasmBytes().length)
                .toBe(NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }").wasmBytes().length);
    }

    static void runsAnswerThroughRuntime() throws Exception {
        NibWasmCompiler.PackageResult result = NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }");
        expect(new WasmRuntime().loadAndRun(result.wasmBytes(), "answer", List.of())).toBe(List.of(7));
    }

    static void runsWrappingAdditionThroughRuntime() throws Exception {
        String source = "fn add(a: u4, b: u4) -> u4 { return a +% b; }";
        NibWasmCompiler.PackageResult result = NibWasmCompiler.compileSource(source);
        expect(new WasmRuntime().loadAndRun(result.wasmBytes(), "add", List.of(14, 5))).toBe(List.of(3));
    }

    static void writesWasmBytes() throws Exception {
        Path path = Files.createTempFile("java-nib", ".wasm");
        NibWasmCompiler.PackageResult result = NibWasmCompiler.writeWasmFile("fn answer() -> u4 { return 7; }", path);
        expect(result.wasmPath()).toBe(path);
        expect(Files.size(path) > 8).toBeTrue();
    }

    static void reportsInvalidNib() throws Exception {
        NibWasmCompiler.PackageError error = packageError("fn bad() -> u4 { return 99; }");
        expect(error.stage()).toBe("validate");
    }

    static void rejectsExcessiveExpressionNesting() throws Exception {
        String expression = "0";
        for (int index = 0; index < 258; index++) {
            expression = "id(" + expression + ")";
        }
        String source = "fn id(x: u4) -> u4 { return x; }\nfn main() -> u4 { return " + expression + "; }";
        NibWasmCompiler.PackageError error = packageError(source);
        expect(error.stage()).toBe("validate");
    }
}
