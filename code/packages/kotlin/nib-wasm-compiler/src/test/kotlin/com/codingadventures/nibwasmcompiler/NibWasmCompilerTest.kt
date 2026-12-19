// Test suite for nib-wasm-compiler.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.nibwasmcompiler

import com.codingadventures.wasmruntime.WasmRuntime
import java.nio.file.Files
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("nib-wasm-compiler/compilesSimpleFunction") {
        val result = NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }")
        expect(result.wasmBytes.size > 8).toBeTrue()
        expect(result.functions.first().name).toBe("answer")
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/aliasesPackSource") {
        expect(NibWasmCompiler.packSource("fn answer() -> u4 { return 7; }").wasmBytes.size)
            .toBe(NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }").wasmBytes.size)
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/runsAnswerThroughRuntime") {
        val result = NibWasmCompiler.compileSource("fn answer() -> u4 { return 7; }")
        expect(WasmRuntime().loadAndRun(result.wasmBytes, "answer", emptyList())).toBe(listOf(7))
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/runsWrappingAdditionThroughRuntime") {
        val source = "fn add(a: u4, b: u4) -> u4 { return a +% b; }"
        val result = NibWasmCompiler.compileSource(source)
        expect(WasmRuntime().loadAndRun(result.wasmBytes, "add", listOf(14, 5))).toBe(listOf(3))
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/writesWasmBytes") {
        val path = Files.createTempFile("kotlin-nib", ".wasm")
        val result = NibWasmCompiler.writeWasmFile("fn answer() -> u4 { return 7; }", path)
        expect(result.wasmPath).toBe(path)
        expect(Files.size(path) > 8).toBeTrue()
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/reportsInvalidNib") {
        var error: PackageError? = null
        try {
            NibWasmCompiler.compileSource("fn bad() -> u4 { return 99; }")
            throw AssertionError("expected PackageError to be thrown")
        } catch (e: PackageError) {
            error = e
        }
        expect(error!!.stage).toBe("validate")
        Verdict.Pass
    }

    suite.add("nib-wasm-compiler/rejectsExcessiveExpressionNesting") {
        var expression = "0"
        repeat(258) {
            expression = "id($expression)"
        }
        val source = "fn id(x: u4) -> u4 { return x; }\nfn main() -> u4 { return $expression; }"
        var error: PackageError? = null
        try {
            NibWasmCompiler.compileSource(source)
            throw AssertionError("expected PackageError to be thrown")
        } catch (e: PackageError) {
            error = e
        }
        expect(error!!.stage).toBe("validate")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
