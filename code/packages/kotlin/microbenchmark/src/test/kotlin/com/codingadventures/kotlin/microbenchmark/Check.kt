package com.codingadventures.kotlin.microbenchmark

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect

/*
 * Assertion helpers with the familiar assert* vocabulary, implemented on the
 * in-repo test-bootstrap `expect(...)` API. Every failure surfaces as a
 * BootstrapAssertionError, which `test` reports as a TAP `not ok` carrying the
 * assertion message.
 */

/** Registers [body] as one TAP case; a failed assertion becomes a `not ok` with its message. */
internal fun Suite.test(id: String, body: () -> Unit) {
    add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

private fun prefix(message: String?): String = if (message == null) "" else "$message: "

private inline fun guard(message: String?, assertion: () -> Unit) {
    try {
        assertion()
    } catch (e: BootstrapAssertionError) {
        throw if (message == null) e else BootstrapAssertionError(prefix(message) + e.message)
    }
}

internal fun fail(message: String? = null): Nothing = throw BootstrapAssertionError(message ?: "failed")

internal fun assertTrue(condition: Boolean, message: String? = null) =
    guard(message) { expect(condition).toBeTrue() }

internal fun assertFalse(condition: Boolean, message: String? = null) =
    guard(message) { expect(condition).toBeFalse() }

internal fun assertNull(actual: Any?, message: String? = null) =
    guard(message) { expect(actual).toBeNull() }

internal fun <T : Any> assertNotNull(actual: T?, message: String? = null): T {
    guard(message) { expect(actual).toBeNotNull() }
    return actual!!
}

internal fun assertSame(expected: Any?, actual: Any?, message: String? = null) =
    guard(message) { expect(actual).toBeSameAs(expected) }

internal fun assertNotEquals(unexpected: Any?, actual: Any?, message: String? = null) =
    guard(message) { expect(actual).not().toBe(unexpected) }

internal fun <T> assertEquals(expected: T, actual: T, message: String? = null) =
    guard(message) { expect(actual).toBe(expected) }

/** Equal when bit-identical, within [absoluteTolerance], or both NaN. */
internal fun assertEquals(expected: Double, actual: Double, absoluteTolerance: Double, message: String? = null) {
    val same = expected.compareTo(actual) == 0 ||
        Math.abs(expected - actual) <= absoluteTolerance ||
        (expected.isNaN() && actual.isNaN())
    if (!same) {
        throw BootstrapAssertionError(
            prefix(message) + "expected $expected but was $actual (tolerance $absoluteTolerance)",
        )
    }
}

private fun verify(condition: Boolean, message: String) {
    if (!condition) throw BootstrapAssertionError(message)
}

internal fun assertContentEquals(expected: ByteArray?, actual: ByteArray?, message: String? = null) =
    verify(expected.contentEquals(actual), prefix(message) + "expected ${expected?.contentToString()} but was ${actual?.contentToString()}")

internal fun assertContentEquals(expected: IntArray?, actual: IntArray?, message: String? = null) =
    verify(expected.contentEquals(actual), prefix(message) + "expected ${expected?.contentToString()} but was ${actual?.contentToString()}")

internal fun assertContentEquals(expected: LongArray?, actual: LongArray?, message: String? = null) =
    verify(expected.contentEquals(actual), prefix(message) + "expected ${expected?.contentToString()} but was ${actual?.contentToString()}")

internal fun assertContentEquals(expected: DoubleArray?, actual: DoubleArray?, message: String? = null) =
    verify(expected.contentEquals(actual), prefix(message) + "expected ${expected?.contentToString()} but was ${actual?.contentToString()}")

internal fun <T> assertContentEquals(expected: Array<out T>?, actual: Array<out T>?, message: String? = null) =
    verify(expected.contentDeepEquals(actual), prefix(message) + "expected ${expected?.contentDeepToString()} but was ${actual?.contentDeepToString()}")

internal fun <T> assertContentEquals(expected: Iterable<T>?, actual: Iterable<T>?, message: String? = null) =
    verify(expected?.toList() == actual?.toList(), prefix(message) + "expected $expected but was $actual")

internal fun assertArrayEquals(expected: ByteArray?, actual: ByteArray?, message: String? = null) =
    assertContentEquals(expected, actual, message)

internal fun assertArrayEquals(expected: IntArray?, actual: IntArray?, message: String? = null) =
    assertContentEquals(expected, actual, message)

/** Runs [action], requiring it to throw [type] (or a subtype). */
internal fun <T : Throwable> assertThrows(type: Class<T>, message: String? = null, action: () -> Unit): T {
    val caught = try {
        action()
        null
    } catch (t: Throwable) {
        t
    }
    if (caught == null) {
        throw BootstrapAssertionError(prefix(message) + "expected ${type.name} but nothing was thrown")
    }
    if (!type.isInstance(caught)) {
        throw BootstrapAssertionError(prefix(message) + "expected ${type.name} but got ${caught.javaClass.name}")
    }
    return type.cast(caught)
}

internal inline fun <reified T : Throwable> assertThrows(noinline action: () -> Unit): T =
    assertThrows(T::class.java, null, action)

internal inline fun <reified T : Throwable> assertFailsWith(message: String? = null, noinline action: () -> Unit): T =
    assertThrows(T::class.java, message, action)
