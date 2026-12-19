// Test suite for in-memory-data-store-protocol.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.inmemorydatastoreprotocol

import com.codingadventures.respprotocol.RespValue
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("in-memory-data-store-protocol/buildsCommandFramesFromRespArrays") {
        val frame = CommandFrame.fromRespValue(
            RespValue.ArrayValue(
                listOf(
                    RespValue.BulkString("SET".encodeToByteArray()),
                    RespValue.BulkString("alpha".encodeToByteArray()),
                    RespValue.BulkString("1".encodeToByteArray()),
                ),
            ),
        )

        expect(frame).toBeNotNull()
        expect(frame!!.command).toBe("SET")
        expect(frame.args.size).toBe(2)
        Verdict.Pass
    }

    suite.add("in-memory-data-store-protocol/convertsResponsesBackToRespValues") {
        expect(integer(42).toRespValue() is RespValue.IntegerValue).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
