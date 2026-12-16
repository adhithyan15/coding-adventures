package com.codingadventures.brainfuckwasmcompiler;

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

public final class BrainfuckWasmCompilerTest {

    private BrainfuckWasmCompilerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "compilesSourceIntoWasmBytes", BrainfuckWasmCompilerTest::compilesSourceIntoWasmBytes);
        add(suite, "lowersLoopsIntoAValidModule", BrainfuckWasmCompilerTest::lowersLoopsIntoAValidModule);
        add(suite, "packSourceAliasesCompileSource", BrainfuckWasmCompilerTest::packSourceAliasesCompileSource);
        add(suite, "writesWasmBytes", BrainfuckWasmCompilerTest::writesWasmBytes);
        add(suite, "reportsMalformedLoops", BrainfuckWasmCompilerTest::reportsMalformedLoops);
        add(suite, "rejectsExcessiveLoopNesting", BrainfuckWasmCompilerTest::rejectsExcessiveLoopNesting);
        add(suite, "runsTapeMutationThroughRuntime", BrainfuckWasmCompilerTest::runsTapeMutationThroughRuntime);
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
    private static BrainfuckWasmCompiler.PackageError packageError(String source) {
        try {
            BrainfuckWasmCompiler.compileSource(source);
        } catch (BrainfuckWasmCompiler.PackageError e) {
            return e;
        }
        expect(false).toBeTrue();
        return null;
    }

    static void compilesSourceIntoWasmBytes() throws Exception {
        BrainfuckWasmCompiler.PackageResult result = BrainfuckWasmCompiler.compileSource("++>+");
        expect(result.wasmBytes().length > 8).toBeTrue();
        expect(result.operations()).toBe(List.of('+', '+', '>', '+'));
    }

    static void lowersLoopsIntoAValidModule() throws Exception {
        BrainfuckWasmCompiler.PackageResult result = BrainfuckWasmCompiler.compileSource("++[>+<-]");
        expect(new WasmRuntime().load(result.wasmBytes())).toBeNotNull();
    }

    static void packSourceAliasesCompileSource() throws Exception {
        expect(BrainfuckWasmCompiler.packSource("+").wasmBytes().length)
                .toBe(BrainfuckWasmCompiler.compileSource("+").wasmBytes().length);
    }

    static void writesWasmBytes() throws Exception {
        Path path = Files.createTempFile("java-brainfuck", ".wasm");
        BrainfuckWasmCompiler.PackageResult result = BrainfuckWasmCompiler.writeWasmFile("+", path);
        expect(result.wasmPath()).toBe(path);
        expect(Files.size(path) > 8).toBeTrue();
    }

    static void reportsMalformedLoops() throws Exception {
        BrainfuckWasmCompiler.PackageError error = packageError("[");
        expect(error.stage()).toBe("parse");
    }

    static void rejectsExcessiveLoopNesting() throws Exception {
        String source = "[".repeat(513) + "]".repeat(513);
        BrainfuckWasmCompiler.PackageError error = packageError(source);
        expect(error.stage()).toBe("parse");
    }

    static void runsTapeMutationThroughRuntime() throws Exception {
        BrainfuckWasmCompiler.PackageResult result = BrainfuckWasmCompiler.compileSource("+");
        expect(new WasmRuntime().loadAndRun(result.wasmBytes(), "_start", List.of())).toBe(List.of());
    }
}
