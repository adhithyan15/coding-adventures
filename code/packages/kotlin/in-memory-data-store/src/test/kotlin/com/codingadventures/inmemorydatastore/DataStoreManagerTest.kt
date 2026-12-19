// Test suite for in-memory-data-store.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.inmemorydatastore

import com.codingadventures.respprotocol.RespCodec
import com.codingadventures.respprotocol.RespValue
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.nio.file.Files
import kotlin.io.path.createTempDirectory
import kotlin.system.exitProcess

private fun command(vararg parts: String): ByteArray =
    RespCodec.encode(RespValue.ArrayValue(parts.map { RespValue.BulkString(it.encodeToByteArray()) }))

private fun decode(bytes: ByteArray): RespValue {
    val decoded = RespCodec.decode(bytes)
    expect(decoded).toBeNotNull()
    return decoded!!.value
}

private fun arrayStrings(value: RespValue.ArrayValue): List<String> =
    value.value!!.map { (it as RespValue.BulkString).value!!.decodeToString() }

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("in-memory-data-store/executesRespCommandsEndToEnd") {
        val manager = DataStoreManager()
        manager.executeRespBytes(
            RespCodec.encode(
                RespValue.ArrayValue(
                    listOf(
                        RespValue.BulkString("SET".encodeToByteArray()),
                        RespValue.BulkString("alpha".encodeToByteArray()),
                        RespValue.BulkString("1".encodeToByteArray()),
                    ),
                ),
            ),
        )
        val decoded = RespCodec.decode(
            manager.executeRespBytes(
                RespCodec.encode(
                    RespValue.ArrayValue(
                        listOf(
                            RespValue.BulkString("GET".encodeToByteArray()),
                            RespValue.BulkString("alpha".encodeToByteArray()),
                        ),
                    ),
                ),
            ),
        )
        val bulk = decoded?.value as RespValue.BulkString
        expect(bulk.value?.decodeToString()).toBe("1")
        Verdict.Pass
    }

    suite.add("in-memory-data-store/replaysAofAcrossRestart") {
        val tempDir = createTempDirectory("aof-replay")
        val aofPath = tempDir.resolve("appendonly.aof")
        DataStoreManager(aofPath).use { manager ->
            manager.executeRespBytes(command("SET", "persistent", "yes"))
            expect((decode(manager.executeRespBytes(command("INCR", "count"))) as RespValue.IntegerValue).value.toLong()).toBe(1L)
            expect((decode(manager.executeRespBytes(command("INCR", "count"))) as RespValue.IntegerValue).value.toLong()).toBe(2L)
            manager.executeRespBytes(command("SELECT", "1"))
            manager.executeRespBytes(command("SET", "db1", "value"))
            manager.executeRespBytes(command("SELECT", "0"))
            manager.executeRespBytes(command("SET", "ttl", "value"))
            expect((decode(manager.executeRespBytes(command("EXPIRE", "ttl", "60"))) as RespValue.IntegerValue).value.toLong()).toBe(1L)
        }

        val rawAof = Files.readAllBytes(aofPath)
        val frames = mutableListOf<List<String>>()
        var offset = 0
        while (offset < rawAof.size) {
            val decoded = RespCodec.decode(rawAof, offset)
            expect(decoded).toBeNotNull()
            frames += arrayStrings(decoded!!.value as RespValue.ArrayValue)
            offset = decoded.nextOffset
        }
        expect(frames.first()).toBe(listOf("SET", "persistent", "yes"))
        expect(frames.contains(listOf("SELECT", "1"))).toBeTrue()
        expect(frames.contains(listOf("SET", "db1", "value"))).toBeTrue()
        expect(frames.any { it.size == 3 && it[0] == "EXPIREAT" && it[1] == "ttl" }).toBeTrue()

        DataStoreManager(aofPath).use { manager ->
            val persisted = decode(manager.executeRespBytes(command("GET", "persistent"))) as RespValue.BulkString
            expect(persisted.value?.decodeToString()).toBe("yes")

            val count = decode(manager.executeRespBytes(command("GET", "count"))) as RespValue.BulkString
            expect(count.value?.decodeToString()).toBe("2")

            manager.executeRespBytes(command("SELECT", "1"))
            val db1 = decode(manager.executeRespBytes(command("GET", "db1"))) as RespValue.BulkString
            expect(db1.value?.decodeToString()).toBe("value")

            manager.executeRespBytes(command("SELECT", "0"))
            val ttl = decode(manager.executeRespBytes(command("TTL", "ttl"))) as RespValue.IntegerValue
            expect(ttl.value.toLong() in 0L..60L).toBeTrue()
        }
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
