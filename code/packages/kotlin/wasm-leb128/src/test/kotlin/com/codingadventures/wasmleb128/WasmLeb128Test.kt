package com.codingadventures.wasmleb128

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerWasmLeb128Tests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerWasmLeb128Tests(suite: Suite) {
    suite.add("wasm_leb128/decodes_unsigned_values") {
        val decoding = WasmLeb128.decodeUnsigned(byteArrayOf(0xE5.toByte(), 0x8E.toByte(), 0x26))

        expect(decoding.value).toBe(624485L)
        expect(decoding.bytesConsumed).toBe(3)
        Verdict.PASS
    }

    suite.add("wasm_leb128/decodes_signed_values") {
        val decoding = WasmLeb128.decodeSigned(byteArrayOf(0x7E))

        expect(decoding.value).toBe(-2)
        expect(decoding.bytesConsumed).toBe(1)
        Verdict.PASS
    }

    suite.add("wasm_leb128/encodes_unsigned_and_signed_values") {
        expect(WasmLeb128.encodeUnsigned(624485)).toEqual(byteArrayOf(0xE5.toByte(), 0x8E.toByte(), 0x26))
        expect(WasmLeb128.encodeSigned(-2)).toEqual(byteArrayOf(0x7E))
        Verdict.PASS
    }

    suite.add("wasm_leb128/rejects_unterminated_sequence") {
        expectThrown {
            WasmLeb128.decodeUnsigned(byteArrayOf(0x80.toByte(), 0x80.toByte()))
        }.toThrow<WasmLeb128.LEB128Error>()
        Verdict.PASS
    }
}
