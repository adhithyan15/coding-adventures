// Test suite for in-memory-data-store-engine.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.inmemorydatastoreengine

import com.codingadventures.inmemorydatastoreprotocol.CommandFrame
import com.codingadventures.inmemorydatastoreprotocol.EngineResponse
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

private fun bytes(value: String) = value.encodeToByteArray()

private fun arrayStrings(value: EngineResponse.ArrayValue): List<String> = value.value!!.map {
    (it as EngineResponse.BulkString).value!!.decodeToString()
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("in-memory-data-store-engine/handlesStringRoundTripsAndIntegers") {
        val engine = DataStoreEngine()
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SET"), bytes("alpha"), bytes("1"))))
        val get = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("GET"), bytes("alpha")))) as EngineResponse.BulkString
        expect(get.value?.decodeToString()).toBe("1")
        val incr = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("INCR"), bytes("alpha")))) as EngineResponse.IntegerValue
        expect(incr.value).toBe(2L)
        Verdict.Pass
    }

    suite.add("in-memory-data-store-engine/handlesHashListAndSetCommands") {
        val engine = DataStoreEngine()
        val hset = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("HSET"), bytes("user:1"), bytes("name"), bytes("Ada")))) as EngineResponse.IntegerValue
        expect(hset.value).toBe(1L)
        val hget = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("HGET"), bytes("user:1"), bytes("name")))) as EngineResponse.BulkString
        expect(hget.value?.decodeToString()).toBe("Ada")

        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("LPUSH"), bytes("queue"), bytes("b"), bytes("a"))))
        val range = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("LRANGE"), bytes("queue"), bytes("0"), bytes("-1")))) as EngineResponse.ArrayValue
        expect(range.value?.size).toBe(2)

        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SADD"), bytes("tags"), bytes("red"), bytes("blue"))))
        val scard = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SCARD"), bytes("tags")))) as EngineResponse.IntegerValue
        expect(scard.value).toBe(2L)

        val zadd = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("ZADD"), bytes("scores"), bytes("1"), bytes("alice"), bytes("2"), bytes("bob"), bytes("1.5"), bytes("cara"))),
        ) as EngineResponse.IntegerValue
        expect(zadd.value).toBe(3L)
        val zrange = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("ZRANGE"), bytes("scores"), bytes("0"), bytes("-1"), bytes("WITHSCORES"))),
        ) as EngineResponse.ArrayValue
        expect(zrange.value?.size).toBe(6)
        val zrank = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("ZRANK"), bytes("scores"), bytes("cara"))),
        ) as EngineResponse.IntegerValue
        expect(zrank.value).toBe(1L)

        val pfadd = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("PFADD"), bytes("visitors"), bytes("alice"), bytes("bob"))),
        ) as EngineResponse.IntegerValue
        expect(pfadd.value).toBe(1L)
        val pfcount = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("PFCOUNT"), bytes("visitors"))),
        ) as EngineResponse.IntegerValue
        expect(pfcount.value >= 2L).toBeTrue()
        Verdict.Pass
    }

    suite.add("in-memory-data-store-engine/handlesExpiryAndDatabaseSelection") {
        val engine = DataStoreEngine()
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SET"), bytes("ttl"), bytes("value"))))
        val expired = (DataStoreEngine.currentTimeMs() / 1000L) - 1L
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("EXPIREAT"), bytes("ttl"), bytes(expired.toString()))))
        val value = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("GET"), bytes("ttl")))) as EngineResponse.BulkString
        expect(value.value).toBeNull()

        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SELECT"), bytes("1"))))
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SET"), bytes("alpha"), bytes("db1"))))
        val dbsize = engine.executeFrame(CommandFrame.fromParts(listOf(bytes("DBSIZE")))) as EngineResponse.IntegerValue
        expect(dbsize.value).toBe(1L)
        Verdict.Pass
    }

    suite.add("in-memory-data-store-engine/handlesIndexedKeysRenameAndTtl") {
        val engine = DataStoreEngine()
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SET"), bytes("user:1"), bytes("Ada"))))
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SET"), bytes("user:2"), bytes("Lin"))))
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("RENAME"), bytes("user:1"), bytes("user:one"))))

        val userKeys = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("KEYS"), bytes("user:*"))),
        ) as EngineResponse.ArrayValue
        expect(arrayStrings(userKeys)).toBe(listOf("user:2", "user:one"))

        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("EXPIRE"), bytes("user:one"), bytes("10"))))
        val ttl = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("TTL"), bytes("user:one"))),
        ) as EngineResponse.IntegerValue
        expect(ttl.value in 0L..10L).toBeTrue()
        Verdict.Pass
    }

    suite.add("in-memory-data-store-engine/handlesSetAlgebraCommands") {
        val engine = DataStoreEngine()
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SADD"), bytes("left"), bytes("a"), bytes("b"), bytes("c"))))
        engine.executeFrame(CommandFrame.fromParts(listOf(bytes("SADD"), bytes("right"), bytes("b"), bytes("c"), bytes("d"))))

        val union = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("SUNION"), bytes("left"), bytes("right"))),
        ) as EngineResponse.ArrayValue
        expect(arrayStrings(union)).toBe(listOf("a", "b", "c", "d"))

        val intersection = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("SINTER"), bytes("left"), bytes("right"))),
        ) as EngineResponse.ArrayValue
        expect(arrayStrings(intersection)).toBe(listOf("b", "c"))

        val difference = engine.executeFrame(
            CommandFrame.fromParts(listOf(bytes("SDIFF"), bytes("left"), bytes("right"))),
        ) as EngineResponse.ArrayValue
        expect(arrayStrings(difference)).toBe(listOf("a"))
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
