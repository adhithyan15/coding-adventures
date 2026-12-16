package com.codingadventures.testbootstrapkt.tfv

import com.codingadventures.testbootstrap.tfv.TfvValue as JTfvValue
import java.math.BigInteger
import com.codingadventures.testbootstrapkt.testkit.assertContentEquals
import com.codingadventures.testbootstrapkt.testkit.assertEquals
import com.codingadventures.testbootstrapkt.testkit.assertFailsWith
import com.codingadventures.testbootstrapkt.testkit.assertFalse
import com.codingadventures.testbootstrapkt.testkit.assertNotEquals
import com.codingadventures.testbootstrapkt.testkit.assertNull
import com.codingadventures.testbootstrapkt.testkit.assertTrue

class TfvTest {
    fun typedAstAccessorsRoundTripAndBounds() {
        val rawBytes = byteArrayOf(1, 2, 3)
        val bVal = TfvValue.bytes(rawBytes)
        rawBytes[0] = 99 // defensive copy on construction
        assertContentEquals(byteArrayOf(1, 2, 3), bVal.asBytes())
        val outCopy = bVal.bytes()
        outCopy[1] = 88 // defensive copy on read
        assertContentEquals(byteArrayOf(1, 2, 3), bVal.bytes())
        assertEquals(TfvValue.bytes(byteArrayOf(1, 2, 3)), bVal)
        assertEquals(TfvValue.bytes(byteArrayOf(1, 2, 3)).hashCode(), bVal.hashCode())
        assertTrue(bVal.toString().contains("Bytes"))

        assertTrue(TfvValue.ofNull().isNull)
        assertFalse(TfvValue.TRUE.isNull)
        assertEquals(true, TfvValue.of(true).asBool())
        assertEquals(false, TfvValue.of(false).asBool())
        assertNull(TfvValue.NULL.asBool())

        val iVal = TfvValue.of(42L)
        assertEquals(BigInteger.valueOf(42), iVal.asBigInteger())
        assertEquals(42uL, iVal.asU64())
        assertEquals(iVal, TfvValue.of(BigInteger.valueOf(42)))
        assertEquals(iVal.hashCode(), TfvValue.of(BigInteger.valueOf(42)).hashCode())
        assertTrue(iVal.toString().contains("42"))
        assertNull(TfvValue.of(-1L).asU64())
        assertNull(TfvValue.of(BigInteger.ONE.shiftLeft(64)).asU64())
        assertEquals(ULong.MAX_VALUE, TfvValue.of(BigInteger.ONE.shiftLeft(64).subtract(BigInteger.ONE)).asU64())
        assertNull(TfvValue.NULL.asU64())
        assertNull(TfvValue.NULL.asBigInteger())

        val negZero = TfvValue.f64(-0.0)
        assertEquals(java.lang.Long.MIN_VALUE, negZero.asF64Bits())
        assertNull(TfvValue.NULL.asF64Bits())
        assertEquals("hello", TfvValue.text("hello").asText())
        assertNull(TfvValue.NULL.asText())
        assertNull(TfvValue.NULL.asBytes())

        val listVal = TfvValue.list(TfvValue.of(1L), TfvValue.text("a"))
        assertEquals(2, listVal.asList()?.size)
        assertEquals(TfvValue.list(listOf(TfvValue.of(1L), TfvValue.text("a"))), listVal)
        assertEquals(listVal.hashCode(), TfvValue.list(listOf(TfvValue.of(1L), TfvValue.text("a"))).hashCode())
        assertTrue(listVal.toString().contains("ListVal"))
        assertNull(TfvValue.NULL.asList())

        val mapVal = TfvValue.map(listOf(TfvValue.entry(TfvValue.text("k"), TfvValue.of(7L))))
        assertEquals(1, mapVal.asMap()?.size)
        assertEquals(mapVal, TfvValue.map(listOf(TfvValue.entry(TfvValue.text("k"), TfvValue.of(7L)))))
        assertEquals(mapVal.hashCode(), TfvValue.map(listOf(TfvValue.entry(TfvValue.text("k"), TfvValue.of(7L)))).hashCode())
        assertTrue(mapVal.toString().contains("MapVal"))
        assertNull(TfvValue.NULL.asMap())

        // 1000-digit integer allowed; 1001-digit rejected
        val thousandDigits = BigInteger("9".repeat(1000))
        assertEquals(thousandDigits, TfvValue.of(thousandDigits).asBigInteger())
        assertFailsWith<IllegalArgumentException> {
            TfvValue.of(BigInteger("9".repeat(1001)))
        }

        // Duplicate NaN map keys rejected
        val nanA = TfvValue.f64Bits(0x7ff8_0000_0000_0000L)
        val nanB = TfvValue.f64Bits(0x7ff0_0000_0000_0001L)
        assertFailsWith<IllegalArgumentException> {
            TfvValue.map(listOf(TfvValue.entry(nanA, TfvValue.of(1)), TfvValue.entry(nanB, TfvValue.of(2))))
        }

        // toJava / fromJava round-trip on all variants
        val allVariants = TfvValue.list(
            TfvValue.NULL,
            TfvValue.TRUE,
            TfvValue.FALSE,
            iVal,
            negZero,
            bVal,
            TfvValue.text("hi"),
            mapVal,
        )
        assertEquals(allVariants, TfvValue.fromJava(allVariants.toJava()))
    }

    fun parseValidateEncodeAndRejections() {
        val doc = """
            tfv 1
            # comment line
            rec.1 R3 Ka N Kb T Kc F
            rec/2 R4 Ka I-42 Kb D8000000000000000 Kc X00ff Kd S6869
            rec_3 R2 Ka L2 I1 I2 Kb M1 S6b I9
        """.trimIndent() + "\n"

        assertTrue(Tfv.isValid(doc))
        Tfv.validate(doc)
        val records = Tfv.parseFile(doc)
        assertEquals(3, records.size)
        assertEquals("rec.1", records[0].id)
        assertEquals(TfvValue.NULL, records[0].field("a"))
        assertNull(records[0].field("missing"))
        assertEquals(records[0], TfvRecord("rec.1", records[0].fields))
        assertEquals(records[0].hashCode(), TfvRecord("rec.1", records[0].fields).hashCode())
        assertTrue(records[0].toString().contains("rec.1"))

        assertEquals("rec.1 R3 Ka N Kb T Kc F", Tfv.encodeRecord(records[0]))
        assertEquals("rec/2 R4 Ka I-42 Kb D8000000000000000 Kc X00ff Kd S6869", Tfv.encodeRecord(records[1]))
        assertEquals("rec_3 R2 Ka L2 I1 I2 Kb M1 S6b I9", Tfv.encodeRecord(records[2]))

        val badInputs = listOf(
            null,
            "",
            "\n",
            "\uFEFFtfv 1\n",
            "tfv 1\r\n",
            "tfv 1\nr R1 Ka XFF\n",
            "tfv 1\nr R1 Ka Xf\n",
            "tfv 1\nr R1 Ka I-0\n",
            "tfv 1\nr R1 Ka I007\n",
            "tfv 1\nr R1 Ka S80\n",
            "tfv 1\nr R1 Ka N\nr R1 Ka N\n",
            "tfv 1\nr R2 Ka N Ka T\n",
            "tfv 1\nr R1 Ka N extra\n",
            "tfv 1\nr  R1 Ka N\n",
            "tfv 1\nr R1 Ka N\r\n",
            "tfv 1\nr R1 Ka " + "L1 ".repeat(65) + "N\n",
            "tfv 1\nr R1 Ka I" + "9".repeat(1001) + "\n",
        )
        for (bad in badInputs) {
            assertFalse(Tfv.isValid(bad), "expected reject for $bad")
            assertFailsWith<Tfv.InvalidTfvException> { Tfv.validate(bad) }
            assertFailsWith<Tfv.InvalidTfvException> { Tfv.parseFile(bad) }
        }
        val err = assertFailsWith<Tfv.InvalidTfvException> { Tfv.parseFile("tfv 1\n# ok\nbad R1 Ka I-0\n") }
        assertEquals(3, err.line)
    }

    fun canonicalF64BitsAndDeepEquality() {
        val qNan = Tfv.CANONICAL_NAN_BITS
        val payloadNan = 0x7ff0_0000_0000_0001L
        val negNan = -0x0000_0000_0000_0001L
        assertEquals(qNan, Tfv.canonicalF64Bits(payloadNan))
        assertEquals(qNan, Tfv.canonicalF64Bits(negNan))
        assertEquals(java.lang.Long.MIN_VALUE, Tfv.canonicalF64Bits(java.lang.Double.doubleToRawLongBits(-0.0)))
        assertEquals(0L, Tfv.canonicalF64Bits(java.lang.Double.doubleToRawLongBits(0.0)))

        assertTrue(Tfv.f64Equals(Double.NaN, Double.fromBits(payloadNan)))
        assertFalse(Tfv.f64Equals(-0.0, 0.0))

        assertTrue(Tfv.valuesEqual(TfvValue.f64Bits(payloadNan), TfvValue.f64Bits(negNan)))
        assertFalse(Tfv.valuesEqual(TfvValue.f64(-0.0), TfvValue.f64(0.0)))
        assertFalse(Tfv.valuesEqual(TfvValue.of(1), TfvValue.f64(1.0)))
        assertFalse(Tfv.valuesEqual(TfvValue.bytes(byteArrayOf(0x61)), TfvValue.text("a")))

        // Unordered map equality with NaN keys
        val m1 = TfvValue.map(
            listOf(
                TfvValue.entry(TfvValue.f64Bits(payloadNan), TfvValue.of(1)),
                TfvValue.entry(TfvValue.text("x"), TfvValue.of(2)),
            ),
        )
        val m2 = TfvValue.map(
            listOf(
                TfvValue.entry(TfvValue.text("x"), TfvValue.of(2)),
                TfvValue.entry(TfvValue.f64Bits(negNan), TfvValue.of(1)),
            ),
        )
        assertTrue(Tfv.valuesEqual(m1, m2))
        assertNotEquals(m1, m2) // raw structural equals differs on order & NaN payload, deep equality succeeds
    }

    fun fromKotlinConvertsKotlinTypesAndEnforcesDepth() {
        assertEquals(TfvValue.NULL, Tfv.fromKotlin(null))
        assertEquals(TfvValue.TRUE, Tfv.fromKotlin(TfvValue.TRUE))
        assertEquals(TfvValue.FALSE, Tfv.fromKotlin(JTfvValue.FALSE))
        assertEquals(TfvValue.TRUE, Tfv.fromKotlin(true))
        assertEquals(TfvValue.of(5), Tfv.fromKotlin(5.toByte()))
        assertEquals(TfvValue.of(6), Tfv.fromKotlin(6.toShort()))
        assertEquals(TfvValue.of(7), Tfv.fromKotlin(7))
        assertEquals(TfvValue.of(8), Tfv.fromKotlin(8L))
        assertEquals(TfvValue.of(255), Tfv.fromKotlin(UByte.MAX_VALUE))
        assertEquals(TfvValue.of(65535), Tfv.fromKotlin(UShort.MAX_VALUE))
        assertEquals(TfvValue.of(4294967295L), Tfv.fromKotlin(UInt.MAX_VALUE))
        assertEquals(TfvValue.of(BigInteger("18446744073709551615")), Tfv.fromKotlin(ULong.MAX_VALUE))
        assertEquals(TfvValue.of(BigInteger("12345")), Tfv.fromKotlin(BigInteger("12345")))
        assertEquals(TfvValue.f64(1.5), Tfv.fromKotlin(1.5f))
        assertEquals(TfvValue.f64(-0.0), Tfv.fromKotlin(-0.0))
        assertEquals(TfvValue.bytes(byteArrayOf(1, 2)), Tfv.fromKotlin(byteArrayOf(1, 2)))
        assertEquals(TfvValue.text("abc"), Tfv.fromKotlin("abc"))
        assertEquals(TfvValue.list(TfvValue.of(1), TfvValue.text("b")), Tfv.fromKotlin(1 to "b"))
        assertEquals(TfvValue.list(TfvValue.of(1), TfvValue.of(2), TfvValue.of(3)), Tfv.fromKotlin(Triple(1, 2, 3)))
        assertEquals(TfvValue.list(TfvValue.of(1), TfvValue.of(2)), Tfv.fromKotlin(arrayOf(1, 2)))
        assertEquals(TfvValue.list(TfvValue.of(1), TfvValue.of(2)), Tfv.fromKotlin(intArrayOf(1, 2)))
        assertEquals(TfvValue.list(TfvValue.of(1), TfvValue.of(2)), Tfv.fromKotlin(longArrayOf(1L, 2L)))
        assertEquals(TfvValue.list(TfvValue.f64(1.0)), Tfv.fromKotlin(doubleArrayOf(1.0)))
        assertEquals(TfvValue.list(TfvValue.f64(2.0)), Tfv.fromKotlin(floatArrayOf(2.0f)))
        assertEquals(TfvValue.list(TfvValue.TRUE, TfvValue.FALSE), Tfv.fromKotlin(booleanArrayOf(true, false)))
        assertEquals(TfvValue.list(TfvValue.of(9)), Tfv.fromKotlin(shortArrayOf(9)))
        assertEquals(
            TfvValue.map(listOf(TfvValue.entry(TfvValue.text("k"), TfvValue.of(1)))),
            Tfv.fromKotlin(mapOf("k" to 1)),
        )

        var deep: Any = 1
        repeat(64) { deep = listOf(deep) }
        assertEquals(TfvValue.of(1), Tfv.fromKotlin(1))
        assertEquals(64, Tfv.MAX_DEPTH)
        assertEquals(1000, Tfv.MAX_INT_DIGITS)
        assertEquals(1 shl 20, Tfv.MAX_INPUT)
        assertEquals("tfv 1", Tfv.HEADER)
        assertTrue(Tfv.fromKotlin(List(1) { 1 }).asList()!!.size == 1)
        // 64 containers fits, 65 throws
        var at64: Any = 1
        repeat(64) { at64 = listOf(at64) }
        assertTrue(Tfv.fromKotlin(at64) is TfvValue.ListVal)
        val at65 = listOf(at64)
        assertFailsWith<IllegalArgumentException> { Tfv.fromKotlin(at65) }
        assertFailsWith<IllegalArgumentException> { Tfv.fromKotlin(Any()) }
    }
}
