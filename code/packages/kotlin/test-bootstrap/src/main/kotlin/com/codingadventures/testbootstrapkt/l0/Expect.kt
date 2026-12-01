package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError as JBootstrapAssertionError
import com.codingadventures.testbootstrapkt.tfv.Tfv
import java.lang.reflect.Array as JArray
import java.math.BigDecimal
import java.math.BigInteger
import kotlin.math.abs
import kotlin.math.pow

/**
 * Assertion error thrown by Level 1 [expect] matchers on failure.
 *
 * Type-aliased to [JBootstrapAssertionError] so callers and test suites in
 * both Java and Kotlin catch the exact same exception class.
 */
typealias BootstrapAssertionError = JBootstrapAssertionError

/** Wraps [actual] in a fluent Level 1 [Expectation]. */
fun <T> expect(actual: T): Expectation<T> = Expectation(actual, isNot = false)

/** Wraps a throwing action in an [Expectation] for `toThrow` checks. */
fun expectThrown(action: () -> Unit): Expectation<() -> Unit> =
    Expectation(action, isNot = false)

/**
 * Fluent Level 1 assertions built on TF01 canonical equality and deep equality
 * (TF01g section 7).
 */
class Expectation<T> internal constructor(
    private val actual: T,
    private val isNot: Boolean,
) {
    /** Returns an inverted expectation whose next assertion requires the opposite outcome. */
    fun not(): Expectation<T> = Expectation(actual, !isNot)

    private fun check(pass: Boolean, message: String) {
        val effective = if (isNot) !pass else pass
        if (!effective) {
            throw BootstrapAssertionError(if (isNot) "not $message" else message)
        }
    }

    /**
     * Value identity: compares [Double]/[Float] with canonical IEEE-754 bit
     * equality (`-0.0 != +0.0`, `NaN == NaN`) and other values with structural `==`.
     */
    fun toBe(expected: Any?): Expectation<T> {
        val pass =
            when {
                actual is Double && expected is Double -> Tfv.f64Equals(actual, expected)
                actual is Float && expected is Float -> Tfv.f64Equals(actual.toDouble(), expected.toDouble())
                else -> actual == expected
            }
        check(pass, "expected $actual to be $expected")
        return this
    }

    /** Reference identity (`actual === expected`). */
    fun toBeSameAs(expected: Any?): Expectation<T> {
        check(actual === expected, "expected $actual to be same reference as $expected")
        return this
    }

    /** Pure TF01 deep equality via [Tfv.fromKotlin] and [Tfv.valuesEqual]. */
    fun toEqual(expected: Any?): Expectation<T> {
        val actualVal = Tfv.fromKotlin(actual)
        val expectedVal = Tfv.fromKotlin(expected)
        check(
            Tfv.valuesEqual(actualVal, expectedVal),
            "expected ${Tfv.encode(actualVal)} to equal ${Tfv.encode(expectedVal)}",
        )
        return this
    }

    fun toBeNull(): Expectation<T> {
        check(actual == null, "expected $actual to be null")
        return this
    }

    fun toBeNotNull(): Expectation<T> {
        check(actual != null, "expected value not to be null")
        return this
    }

    fun toBeTrue(): Expectation<T> {
        check(actual == true, "expected $actual to be true")
        return this
    }

    fun toBeFalse(): Expectation<T> {
        check(actual == false, "expected $actual to be false")
        return this
    }

    fun toBeTruthy(): Expectation<T> {
        check(isTruthy(actual), "expected $actual to be truthy")
        return this
    }

    fun toBeFalsy(): Expectation<T> {
        check(!isTruthy(actual), "expected $actual to be falsy")
        return this
    }

    fun toBeNaN(): Expectation<T> {
        val pass = (actual is Double && actual.isNaN()) || (actual is Float && actual.isNaN())
        check(pass, "expected $actual to be NaN")
        return this
    }

    fun toBeGreaterThan(expected: Number): Expectation<T> = compareAndCheck(expected, ">") { it > 0 }

    fun toBeGreaterThan(expected: ULong): Expectation<T> = compareAndCheck(expected, ">") { it > 0 }

    fun toBeGreaterThan(expected: UInt): Expectation<T> = compareAndCheck(expected, ">") { it > 0 }

    fun toBeGreaterThan(expected: UShort): Expectation<T> = compareAndCheck(expected, ">") { it > 0 }

    fun toBeGreaterThan(expected: UByte): Expectation<T> = compareAndCheck(expected, ">") { it > 0 }

    fun toBeGreaterThanOrEqual(expected: Number): Expectation<T> = compareAndCheck(expected, ">=") { it >= 0 }

    fun toBeGreaterThanOrEqual(expected: ULong): Expectation<T> = compareAndCheck(expected, ">=") { it >= 0 }

    fun toBeGreaterThanOrEqual(expected: UInt): Expectation<T> = compareAndCheck(expected, ">=") { it >= 0 }

    fun toBeGreaterThanOrEqual(expected: UShort): Expectation<T> = compareAndCheck(expected, ">=") { it >= 0 }

    fun toBeGreaterThanOrEqual(expected: UByte): Expectation<T> = compareAndCheck(expected, ">=") { it >= 0 }

    fun toBeLessThan(expected: Number): Expectation<T> = compareAndCheck(expected, "<") { it < 0 }

    fun toBeLessThan(expected: ULong): Expectation<T> = compareAndCheck(expected, "<") { it < 0 }

    fun toBeLessThan(expected: UInt): Expectation<T> = compareAndCheck(expected, "<") { it < 0 }

    fun toBeLessThan(expected: UShort): Expectation<T> = compareAndCheck(expected, "<") { it < 0 }

    fun toBeLessThan(expected: UByte): Expectation<T> = compareAndCheck(expected, "<") { it < 0 }

    fun toBeLessThanOrEqual(expected: Number): Expectation<T> = compareAndCheck(expected, "<=") { it <= 0 }

    fun toBeLessThanOrEqual(expected: ULong): Expectation<T> = compareAndCheck(expected, "<=") { it <= 0 }

    fun toBeLessThanOrEqual(expected: UInt): Expectation<T> = compareAndCheck(expected, "<=") { it <= 0 }

    fun toBeLessThanOrEqual(expected: UShort): Expectation<T> = compareAndCheck(expected, "<=") { it <= 0 }

    fun toBeLessThanOrEqual(expected: UByte): Expectation<T> = compareAndCheck(expected, "<=") { it <= 0 }

    @JvmOverloads
    fun toBeCloseTo(expected: Double, precision: Int = 2): Expectation<T> {
        if (actual !is Number) {
            throw BootstrapAssertionError("toBeCloseTo requires a Number, got $actual")
        }
        val tolerance = 10.0.pow(-precision) / 2.0
        val diff = abs(actual.toDouble() - expected)
        check(diff < tolerance, "expected $actual to be close to $expected within tolerance $tolerance")
        return this
    }

    fun toContain(item: Any?): Expectation<T> {
        val pass =
            when {
                actual is String && item is String -> actual.contains(item)
                actual is Collection<*> -> {
                    val itemVal = Tfv.fromKotlin(item)
                    actual.any { Tfv.valuesEqual(Tfv.fromKotlin(it), itemVal) }
                }
                actual is Map<*, *> -> {
                    val itemVal = Tfv.fromKotlin(item)
                    actual.keys.any { Tfv.valuesEqual(Tfv.fromKotlin(it), itemVal) }
                }
                actual is ByteArray && item is Byte -> actual.any { it == item }
                actual is ByteArray && item is UByte -> actual.any { it == item.toByte() }
                actual is ByteArray && item is Number -> actual.any { it == item.toByte() }
                else -> false
            }
        check(pass, "expected $actual to contain $item")
        return this
    }

    fun toHaveLength(expectedLength: Int): Expectation<T> {
        val actualLength = lengthOf(actual)
        check(actualLength == expectedLength, "expected length $expectedLength, got $actualLength")
        return this
    }

    fun toBeInstanceOf(expectedType: Class<*>): Expectation<T> {
        check(expectedType.isInstance(actual), "expected value to be instance of ${expectedType.name}")
        return this
    }

    inline fun <reified E : Any> toBeInstanceOf(): Expectation<T> = toBeInstanceOf(E::class.java)

    fun toThrow(): Expectation<T> = toThrowInternal(null, null)

    fun toThrow(expectedType: Class<out Throwable>): Expectation<T> = toThrowInternal(expectedType, null)

    fun toThrow(expectedSubstring: String): Expectation<T> = toThrowInternal(null, expectedSubstring)

    @JvmName("toThrowType")
    inline fun <reified E : Throwable> toThrow(): Expectation<T> = toThrow(E::class.java)

    private inline fun compareAndCheck(
        expected: Any,
        op: String,
        predicate: (Int) -> Boolean,
    ): Expectation<T> {
        val cmp = toBigDecimal(actual).compareTo(toBigDecimal(expected))
        check(predicate(cmp), "expected $actual $op $expected")
        return this
    }

    private fun toThrowInternal(
        expectedType: Class<out Throwable>?,
        expectedSubstring: String?,
    ): Expectation<T> {
        @Suppress("UNCHECKED_CAST")
        val fn = (actual as? Function0<*>)
            ?: throw BootstrapAssertionError("toThrow requires a throwing action")
        var caught: Throwable? = null
        try {
            fn()
        } catch (t: Throwable) {
            caught = t
        }
        if (caught == null) {
            check(false, "expected action to throw, but it returned normally")
            return this
        }
        if (expectedType != null) {
            check(
                expectedType.isInstance(caught),
                "expected exception of type ${expectedType.name}, got ${caught::class.java.name}",
            )
            return this
        }
        if (expectedSubstring != null) {
            val msg = caught.message ?: ""
            check(
                msg.contains(expectedSubstring),
                "expected error message to contain \"$expectedSubstring\", got \"$msg\"",
            )
            return this
        }
        check(true, "action threw ${caught::class.java.name}")
        return this
    }

    private companion object {
        fun isTruthy(value: Any?): Boolean =
            when (value) {
                null -> false
                is Boolean -> value
                is Number -> {
                    val d = value.toDouble()
                    d != 0.0 && !d.isNaN()
                }
                is UByte -> value != 0.toUByte()
                is UShort -> value != 0.toUShort()
                is UInt -> value != 0u
                is ULong -> value != 0uL
                is String -> value.isNotEmpty()
                is Collection<*> -> value.isNotEmpty()
                is Map<*, *> -> value.isNotEmpty()
                else -> if (value::class.java.isArray) JArray.getLength(value) > 0 else true
            }

        fun toBigDecimal(value: Any?): BigDecimal =
            when (value) {
                is BigDecimal -> value
                is BigInteger -> BigDecimal(value)
                is Byte, is Short, is Int, is Long -> BigDecimal.valueOf((value as Number).toLong())
                is UByte -> BigDecimal.valueOf(value.toLong())
                is UShort -> BigDecimal.valueOf(value.toLong())
                is UInt -> BigDecimal.valueOf(value.toLong())
                is ULong -> BigDecimal(BigInteger(java.lang.Long.toUnsignedString(value.toLong())))
                is Number -> {
                    val d = value.toDouble()
                    if (!d.isFinite()) {
                        throw BootstrapAssertionError("numeric ordering does not support non-finite float: $value")
                    }
                    BigDecimal.valueOf(d)
                }
                else -> throw BootstrapAssertionError("numeric comparison requires a Number, got $value")
            }

        fun lengthOf(value: Any?): Int =
            when {
                value is String -> value.length
                value is Collection<*> -> value.size
                value is Map<*, *> -> value.size
                value != null && value::class.java.isArray -> JArray.getLength(value)
                else -> throw BootstrapAssertionError("toHaveLength requires a String, Collection, Map, or array")
            }
    }
}
