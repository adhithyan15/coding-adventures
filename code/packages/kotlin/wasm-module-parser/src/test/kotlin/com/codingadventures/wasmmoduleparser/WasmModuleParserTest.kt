// Test suite for wasm-module-parser.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.wasmmoduleparser

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.wasmleb128.WasmLeb128
import com.codingadventures.wasmtypes.ExternalKind
import com.codingadventures.wasmtypes.FUNCREF
import com.codingadventures.wasmtypes.ValueType
import kotlin.system.exitProcess

private val parser = WasmModuleParser()
private val WASM_HEADER = byteArrayOf(0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00)
private const val I32 = 0x7F

private fun makeWasm(vararg sections: ByteArray): ByteArray = concat(WASM_HEADER, *sections)

private fun makeSection(id: Int, payload: ByteArray): ByteArray = concat(byteArrayOf(id.toByte()), encodeUnsigned(payload.size), payload)

private fun makeString(value: String): ByteArray = concat(encodeUnsigned(value.encodeToByteArray().size), value.encodeToByteArray())

private fun encodeUnsigned(value: Int): ByteArray = WasmLeb128.encodeUnsigned(value.toLong())

private fun concat(vararg parts: ByteArray): ByteArray {
    val output = ArrayList<Byte>(parts.sumOf { it.size })
    parts.forEach { output.addAll(it.toList()) }
    return output.toByteArray()
}

/** Parses [bytes], requiring a [WasmParseError], and returns it. */
private fun parseExpectingError(bytes: ByteArray): WasmParseError {
    try {
        parser.parse(bytes)
        throw AssertionError("expected WasmParseError to be thrown")
    } catch (e: WasmParseError) {
        return e
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("wasm-module-parser/exposesVersion") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    suite.add("wasm-module-parser/parsesMinimalModule") {
        val module = parser.parse(WASM_HEADER)

        expect(module.types.size).toBe(0)
        expect(module.imports.size).toBe(0)
        expect(module.functions.size).toBe(0)
        expect(module.tables.size).toBe(0)
        expect(module.memories.size).toBe(0)
        expect(module.globals.size).toBe(0)
        expect(module.exports.size).toBe(0)
        expect(module.start).toBeNull()
        expect(module.elements.size).toBe(0)
        expect(module.code.size).toBe(0)
        expect(module.data.size).toBe(0)
        expect(module.customs.size).toBe(0)
        Verdict.Pass
    }

    suite.add("wasm-module-parser/parsesTypeFunctionExportAndCodeSections") {
        val typeSection = makeSection(1, byteArrayOf(1, 0x60, 2, I32.toByte(), I32.toByte(), 1, I32.toByte()))
        val functionSection = makeSection(3, byteArrayOf(1, 0))
        val exportSection = makeSection(7, concat(byteArrayOf(1), makeString("main"), byteArrayOf(0x00, 0x00)))
        val codeBody = byteArrayOf(1, 1, I32.toByte(), 0x20, 0x00, 0x21, 0x02, 0x20, 0x02, 0x0B)
        val codeSection = makeSection(10, concat(byteArrayOf(1), encodeUnsigned(codeBody.size), codeBody))

        val module = parser.parse(makeWasm(typeSection, functionSection, exportSection, codeSection))

        expect(module.types[0].params).toBe(listOf(ValueType.I32, ValueType.I32))
        expect(module.types[0].results).toBe(listOf(ValueType.I32))
        expect(module.functions).toBe(listOf(0))
        expect(module.exports[0].name).toBe("main")
        expect(module.exports[0].kind).toBe(ExternalKind.FUNCTION)
        expect(module.code[0].locals).toBe(listOf(ValueType.I32))
        expect(byteArrayOf(0x20, 0x00, 0x21, 0x02, 0x20, 0x02, 0x0B).contentEquals(module.code[0].code)).toBeTrue()
        Verdict.Pass
    }

    suite.add("wasm-module-parser/parsesImportsMemoryGlobalsDataElementsStartAndCustomSection") {
        val typeSection = makeSection(1, byteArrayOf(1, 0x60, 0, 0))
        val importSection =
            makeSection(
                2,
                concat(byteArrayOf(1), makeString("env"), makeString("host_add"), byteArrayOf(0x00, 0x00)),
            )
        val tableSection = makeSection(4, byteArrayOf(1, FUNCREF.toByte(), 0x00, 0x05))
        val memorySection = makeSection(5, byteArrayOf(1, 0x01, 0x01, 0x04))
        val globalSection = makeSection(6, byteArrayOf(1, I32.toByte(), 0x00, 0x41, 0x2A, 0x0B))
        val startSection = makeSection(8, byteArrayOf(0x01))
        val elementSection = makeSection(9, byteArrayOf(1, 0x00, 0x41, 0x02, 0x0B, 0x02, 0x05, 0x06))
        val dataSection = makeSection(11, concat(byteArrayOf(1, 0x00, 0x41, 0x03, 0x0B, 0x03), "abc".encodeToByteArray()))
        val customSection = makeSection(0, concat(makeString("name"), byteArrayOf(0x41, 0x42)))

        val module = parser.parse(makeWasm(typeSection, importSection, tableSection, memorySection, globalSection, startSection, elementSection, dataSection, customSection))

        expect(module.imports[0].moduleName).toBe("env")
        expect(module.imports[0].name).toBe("host_add")
        expect(module.imports[0].kind).toBe(ExternalKind.FUNCTION)
        expect(module.tables[0].elementType).toBe(FUNCREF)
        expect(module.memories[0].limits.min).toBe(1)
        expect(module.memories[0].limits.max).toBe(4)
        expect(module.globals[0].globalType.valueType).toBe(ValueType.I32)
        expect(module.start).toBe(1)
        expect(module.elements[0].functionIndices).toBe(listOf(5, 6))
        expect("abc".encodeToByteArray().contentEquals(module.data[0].data)).toBeTrue()
        expect(module.customs[0].name).toBe("name")
        Verdict.Pass
    }

    suite.add("wasm-module-parser/rejectsInvalidMagic") {
        val error = parseExpectingError(byteArrayOf(0x01, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00))

        expect(error.offset).toBe(0)
        Verdict.Pass
    }

    suite.add("wasm-module-parser/rejectsTruncatedSectionPayload") {
        val broken = concat(WASM_HEADER, byteArrayOf(0x01, 0x05, 0x01, 0x60))
        val error = parseExpectingError(broken)
        expect(error.offset).toBe(10)
        Verdict.Pass
    }

    suite.add("wasm-module-parser/rejectsOutOfOrderSections") {
        val exportSection = makeSection(7, concat(byteArrayOf(1), makeString("main"), byteArrayOf(0x00, 0x00)))
        val typeSection = makeSection(1, byteArrayOf(1, 0x60, 0, 0))

        val error = parseExpectingError(makeWasm(exportSection, typeSection))

        expect(error.offset).toBe(18)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
