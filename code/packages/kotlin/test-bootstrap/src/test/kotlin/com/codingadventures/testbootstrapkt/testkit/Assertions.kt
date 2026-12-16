package com.codingadventures.testbootstrapkt.testkit

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError

/*
 * Plain-assertion helpers for the package's own self-hosted tests.
 *
 * This package used to test itself with JUnit 5 and kotlin.test.  Both are
 * external, Maven-resolved libraries, and the point of test-bootstrap is that
 * the repository's tests no longer depend on such libraries (B06a wave (c)).
 * These helpers keep the ~116 existing test bodies readable and unchanged in
 * meaning: every function has the same contract as its kotlin.test namesake
 * (structural `==` for equality, element-wise comparison for arrays), but it
 * fails by throwing the bootstrap's own BootstrapAssertionError.
 *
 * Analogy: a ruler is allowed to be home-made as long as someone else
 * calibrates it.  Here the "someone else" is SelfTest's canary plus the
 * external warrant_negctl.py check run by BUILD; see SelfTest.kt.
 */

private fun fail(message: String): Nothing = throw BootstrapAssertionError(message)

private fun prefix(message: String?): String = if (message == null) "" else "$message. "

fun <T> assertEquals(expected: T, actual: T, message: String? = null) {
    if (expected != actual) fail("${prefix(message)}expected <$expected> but was <$actual>")
}

fun <T> assertNotEquals(illegal: T, actual: T, message: String? = null) {
    if (illegal == actual) fail("${prefix(message)}illegal value: <$actual>")
}

fun assertTrue(actual: Boolean, message: String? = null) {
    if (!actual) fail("${prefix(message)}expected the value to be true")
}

fun assertFalse(actual: Boolean, message: String? = null) {
    if (actual) fail("${prefix(message)}expected the value to be false")
}

fun assertNull(actual: Any?, message: String? = null) {
    if (actual != null) fail("${prefix(message)}expected null but was <$actual>")
}

fun <T : Any> assertNotNull(actual: T?, message: String? = null): T =
    actual ?: fail("${prefix(message)}expected a non-null value")

inline fun <reified T : Any> assertIs(value: Any?, message: String? = null): T {
    if (value !is T) {
        throw BootstrapAssertionError(
            "${if (message == null) "" else "$message. "}expected value of type <${T::class}> but was <${value?.javaClass}>",
        )
    }
    return value
}

fun assertContains(actual: CharSequence, expected: CharSequence, message: String? = null) {
    if (!actual.contains(expected)) fail("${prefix(message)}expected <$actual> to contain <$expected>")
}

fun <T> assertContains(actual: Iterable<T>, element: T, message: String? = null) {
    if (element !in actual) fail("${prefix(message)}expected <$actual> to contain <$element>")
}

fun assertContentEquals(expected: ByteArray?, actual: ByteArray?, message: String? = null) {
    if (!(expected == null && actual == null) && (expected == null || actual == null || !expected.contentEquals(actual))) {
        fail("${prefix(message)}expected <${expected?.toList()}> but was <${actual?.toList()}>")
    }
}

fun <T> assertContentEquals(expected: Iterable<T>?, actual: Iterable<T>?, message: String? = null) {
    if (expected?.toList() != actual?.toList()) {
        fail("${prefix(message)}expected <$expected> but was <$actual>")
    }
}

/**
 * Passes only if [block] throws an instance of [T]; returns that exception so
 * the caller can inspect its message or fields.  A block that returns normally,
 * or throws a different type, fails the assertion.
 */
inline fun <reified T : Throwable> assertFailsWith(message: String? = null, block: () -> Unit): T {
    val thrown: Throwable? =
        try {
            block()
            null
        } catch (t: Throwable) {
            t
        }
    val prefix = if (message == null) "" else "$message. "
    if (thrown == null) throw BootstrapAssertionError("${prefix}expected <${T::class}> to be thrown, but nothing was thrown")
    if (thrown !is T) {
        throw BootstrapAssertionError("${prefix}expected <${T::class}> to be thrown, but was <${thrown.javaClass}>: $thrown")
    }
    return thrown
}
