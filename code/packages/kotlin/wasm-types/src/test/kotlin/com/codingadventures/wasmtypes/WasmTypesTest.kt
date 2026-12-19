// Test suite for wasm-types.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.wasmtypes

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("wasm-types/buildsFunctionTypesAndModuleContainers") {
        val signature = makeFuncType(listOf(ValueType.I32), listOf(ValueType.I64))
        val module = WasmModule()
        module.types += signature
        module.functions += 0

        expect(module.types.size).toBe(1)
        expect(signature.params.first()).toBe(ValueType.I32)
        expect(signature.results.first()).toBe(ValueType.I64)
        expect(module.start).toBeNull()
        Verdict.Pass
    }

    suite.add("wasm-types/preservesBytePayloadsInStructuralTypes") {
        val global = Global(GlobalType(ValueType.I32, false), byteArrayOf(0x41, 0x2A, 0x0B))
        val segment = DataSegment(0, byteArrayOf(0x41, 0x00, 0x0B), byteArrayOf(1, 2, 3))

        expect(global.initExpr.size).toBe(3)
        expect(segment.data.size).toBe(3)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
