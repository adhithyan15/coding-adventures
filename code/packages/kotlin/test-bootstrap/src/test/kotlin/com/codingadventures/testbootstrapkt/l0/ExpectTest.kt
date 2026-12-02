package com.codingadventures.testbootstrapkt.l0

import java.math.BigDecimal
import java.math.BigInteger
import kotlin.test.Test
import kotlin.test.assertFailsWith

class ExpectTest {
    @Test
    fun identityAndDeepEqualityMatchers() {
        expect(42).toBe(42)
        expect("abc").not().toBe("xyz")
        expect(-0.0).not().toBe(0.0)
        expect(Double.NaN).toBe(java.lang.Double.longBitsToDouble(0x7ff0_0000_0000_0001L))
        expect(-0.0f).not().toBe(0.0f)
        expect(Float.NaN).toBe(Float.NaN)
        expect(1.0).not().toBe(1) // different types

        val s = String(charArrayOf('h', 'i'))
        expect(s).toBeSameAs(s)
        expect(s).not().toBeSameAs(String(charArrayOf('h', 'i')))

        expect(listOf(1, 2, 3)).toEqual(listOf(1, 2, 3))
        expect(mapOf("a" to 1, "b" to 2)).toEqual(mapOf("b" to 2, "a" to 1))
        expect(byteArrayOf(1, 2)).toEqual(byteArrayOf(1, 2))
        expect(42uL).toEqual(BigInteger.valueOf(42))
        expect(1 to 2).toEqual(listOf(1, 2))
        expect(-0.0).not().toEqual(0.0)

        assertFailsWith<BootstrapAssertionError> { expect(1).toBe(2) }
        assertFailsWith<BootstrapAssertionError> { expect(1).not().toBe(1) }
        assertFailsWith<BootstrapAssertionError> { expect(listOf(1)).toEqual(listOf(2)) }
    }

    @Test
    fun booleanNullAndTruthinessMatchers() {
        expect<Any?>(null).toBeNull()
        expect("x").toBeNotNull()
        expect(true).toBeTrue()
        expect(false).toBeFalse()

        expect(true).toBeTruthy()
        expect(1).toBeTruthy()
        expect(1.toUByte()).toBeTruthy()
        expect(1.toUShort()).toBeTruthy()
        expect(1u).toBeTruthy()
        expect(1uL).toBeTruthy()
        expect("hi").toBeTruthy()
        expect(listOf(1)).toBeTruthy()
        expect(mapOf("k" to 1)).toBeTruthy()
        expect(byteArrayOf(1)).toBeTruthy()
        expect(Any()).toBeTruthy()

        expect<Any?>(null).toBeFalsy()
        expect(false).toBeFalsy()
        expect(0).toBeFalsy()
        expect(0.toUByte()).toBeFalsy()
        expect(0.toUShort()).toBeFalsy()
        expect(0u).toBeFalsy()
        expect(0uL).toBeFalsy()
        expect(Double.NaN).toBeFalsy()
        expect("").toBeFalsy()
        expect(emptyList<Int>()).toBeFalsy()
        expect(emptyMap<String, Int>()).toBeFalsy()
        expect(ByteArray(0)).toBeFalsy()

        expect(Double.NaN).toBeNaN()
        expect(Float.NaN).toBeNaN()
        expect(1.0).not().toBeNaN()
        expect("x").not().toBeNaN()

        assertFailsWith<BootstrapAssertionError> { expect("x").toBeNull() }
        assertFailsWith<BootstrapAssertionError> { expect<Any?>(null).toBeNotNull() }
        assertFailsWith<BootstrapAssertionError> { expect(false).toBeTrue() }
        assertFailsWith<BootstrapAssertionError> { expect(true).toBeFalse() }
    }

    @Test
    fun numericOrderingAndCloseToMatchers() {
        expect(10).toBeGreaterThan(5)
        expect(10L).toBeGreaterThanOrEqual(10)
        expect(BigInteger("100")).toBeGreaterThan(99)
        expect(BigDecimal("1.5")).toBeLessThan(2.0)
        expect(5.0).toBeLessThanOrEqual(5)
        expect(10uL).toBeGreaterThan(9uL)
        expect(10uL).toBeGreaterThanOrEqual(10uL)
        expect(5uL).toBeLessThan(6uL)
        expect(5uL).toBeLessThanOrEqual(5uL)
        expect(10u).toBeGreaterThan(9u)
        expect(10u).toBeGreaterThanOrEqual(10u)
        expect(5u).toBeLessThan(6u)
        expect(5u).toBeLessThanOrEqual(5u)
        expect(5.toUByte()).toBeGreaterThan(4.toUShort())

        expect(1.001).toBeCloseTo(1.0)
        expect(1.0001).toBeCloseTo(1.0, 3)
        expect(2.0).not().toBeCloseTo(1.0)

        assertFailsWith<BootstrapAssertionError> { expect("x").toBeGreaterThan(1) }
        assertFailsWith<BootstrapAssertionError> { expect(Double.NaN).toBeGreaterThan(1) }
        assertFailsWith<BootstrapAssertionError> { expect("x").toBeCloseTo(1.0) }
        assertFailsWith<BootstrapAssertionError> { expect(2.0).toBeCloseTo(1.0) }
    }

    @Test
    fun collectionLengthInstanceAndThrowMatchers() {
        expect("hello world").toContain("world")
        expect(listOf(1, 2, 3)).toContain(2)
        expect(mapOf("alpha" to 1)).toContain("alpha")
        expect(byteArrayOf(10, 20, 30)).toContain(20.toByte())
        expect(byteArrayOf(10, 20, 30)).toContain(20.toUByte())
        expect(byteArrayOf(10, 20, 30)).toContain(20)
        expect(listOf(1, 2)).not().toContain(9)
        expect(123).not().toContain(1)

        expect("abc").toHaveLength(3)
        expect(listOf(1, 2)).toHaveLength(2)
        expect(mapOf("a" to 1)).toHaveLength(1)
        expect(intArrayOf(1, 2, 3, 4)).toHaveLength(4)
        assertFailsWith<BootstrapAssertionError> { expect(123).toHaveLength(1) }
        assertFailsWith<BootstrapAssertionError> { expect<Any?>(null).toHaveLength(0) }

        expect("abc").toBeInstanceOf(String::class.java)
        expect("abc").toBeInstanceOf<String>()

        expectThrown { throw IllegalArgumentException("bad input") }.toThrow()
        expectThrown { throw IllegalArgumentException("bad input") }.toThrow(IllegalArgumentException::class.java)
        expectThrown { throw IllegalArgumentException("bad input") }.toThrow<IllegalArgumentException>()
        expectThrown { throw IllegalArgumentException("bad input") }.toThrow("bad")
        expectThrown {}.not().toThrow()

        assertFailsWith<BootstrapAssertionError> { expectThrown {}.toThrow() }
        assertFailsWith<BootstrapAssertionError> {
            expectThrown { throw IllegalStateException() }.toThrow(IllegalArgumentException::class.java)
        }
        assertFailsWith<BootstrapAssertionError> {
            expectThrown { throw IllegalStateException() }.toThrow("missing")
        }
        assertFailsWith<BootstrapAssertionError> { expect("not a lambda").toThrow() }
    }
}
