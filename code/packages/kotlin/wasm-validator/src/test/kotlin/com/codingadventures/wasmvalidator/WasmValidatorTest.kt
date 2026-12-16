// Test suite for wasm-validator.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.wasmvalidator

import com.codingadventures.wasmtypes.WasmModule
import com.codingadventures.wasmtypes.ExternalKind
import com.codingadventures.wasmtypes.Global
import com.codingadventures.wasmtypes.GlobalType
import com.codingadventures.wasmtypes.Import
import com.codingadventures.wasmtypes.Limits
import com.codingadventures.wasmtypes.MemoryType
import com.codingadventures.wasmtypes.ValueType
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("wasm-validator/exposesVersion") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    suite.add("wasm-validator/returnsValidatedModuleWrapper") {
        val module = WasmModule()
        val validated = validate(module)

        expect(validated.module).toBeSameAs(module)
        expect(validated.funcTypes.size).toBe(0)
        Verdict.Pass
    }

    suite.add("wasm-validator/rejectsMultipleMemories") {
        val module =
            WasmModule().apply {
                memories += MemoryType(Limits(1, null))
                memories += MemoryType(Limits(1, null))
            }

        var error: ValidationError? = null
        try {
            validateStructure(module)
            throw AssertionError("expected ValidationError to be thrown")
        } catch (e: ValidationError) {
            error = e
        }
        expect(error!!.kind).toBe(ValidationErrorKind.MULTIPLE_MEMORIES)
        Verdict.Pass
    }

    suite.add("wasm-validator/allowsImportedGlobalInConstExpr") {
        val module =
            WasmModule().apply {
                imports += Import("env", "seed", ExternalKind.GLOBAL, GlobalType(ValueType.I32, false))
                globals += Global(GlobalType(ValueType.I32, false), byteArrayOf(0x23, 0x00, 0x0B))
            }

        val indexSpaces = validateStructure(module)
        expect(indexSpaces.globalTypes.size).toBe(2)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
