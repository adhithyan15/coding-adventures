// Test suite for brainfuck-wasm-compiler.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.brainfuckwasmcompiler

import com.codingadventures.wasmruntime.WasmRuntime
import java.nio.file.Files
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("brainfuck-wasm-compiler/compilesSourceIntoWasmBytes") {
        val result = BrainfuckWasmCompiler.compileSource("++>+")
        expect(result.wasmBytes.size > 8).toBeTrue()
        expect(result.operations).toBe(listOf('+', '+', '>', '+'))
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/lowersLoopsIntoAValidModule") {
        val result = BrainfuckWasmCompiler.compileSource("++[>+<-]")
        expect(WasmRuntime().load(result.wasmBytes)).toBeNotNull()
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/packSourceAliasesCompileSource") {
        expect(BrainfuckWasmCompiler.packSource("+").wasmBytes.size)
            .toBe(BrainfuckWasmCompiler.compileSource("+").wasmBytes.size)
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/writesWasmBytes") {
        val path = Files.createTempFile("kotlin-brainfuck", ".wasm")
        val result = BrainfuckWasmCompiler.writeWasmFile("+", path)
        expect(result.wasmPath).toBe(path)
        expect(Files.size(path) > 8).toBeTrue()
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/reportsMalformedLoops") {
        var error: PackageError? = null
        try {
            BrainfuckWasmCompiler.compileSource("[")
            throw AssertionError("expected PackageError to be thrown")
        } catch (e: PackageError) {
            error = e
        }
        expect(error!!.stage).toBe("parse")
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/rejectsExcessiveLoopNesting") {
        val source = "[".repeat(513) + "]".repeat(513)
        var error: PackageError? = null
        try {
            BrainfuckWasmCompiler.compileSource(source)
            throw AssertionError("expected PackageError to be thrown")
        } catch (e: PackageError) {
            error = e
        }
        expect(error!!.stage).toBe("parse")
        Verdict.Pass
    }

    suite.add("brainfuck-wasm-compiler/runsTapeMutationThroughRuntime") {
        val result = BrainfuckWasmCompiler.compileSource("+")
        expect(WasmRuntime().loadAndRun(result.wasmBytes, "_start", emptyList())).toBe(emptyList<Any?>())
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
