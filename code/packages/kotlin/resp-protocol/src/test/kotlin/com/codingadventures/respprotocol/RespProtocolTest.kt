package com.codingadventures.respprotocol

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerRespProtocolTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerRespProtocolTests(suite: Suite) {
    suite.add("resp_protocol/encodes_and_decodes_array_commands") {
        val encoded = RespCodec.encode(
            RespValue.ArrayValue(
                listOf(
                    RespValue.BulkString("PING".encodeToByteArray()),
                    RespValue.BulkString("hello".encodeToByteArray()),
                ),
            ),
        )
        val decoded = RespCodec.decode(encoded)
        expect(decoded).toBeNotNull()
        expect(decoded!!.nextOffset).toBe(encoded.size)
        Verdict.PASS
    }

    suite.add("resp_protocol/returns_null_for_incomplete_frames") {
        expect(RespCodec.decode("$5\r\nhel".encodeToByteArray())).toBeNull()
        Verdict.PASS
    }
}
