package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.support.Cases;
import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;
import static com.codingadventures.testbootstrap.support.Assertions.assertThrows;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.List;
import java.util.Map;

public class ExpectTest {

  void identityAndDeepEqualityMatchers() {
    expect(42).toBe(42);
    expect("abc").not().toBe("xyz");
    expect(-0.0d).not().toBe(0.0d);
    expect(Double.NaN).toBe(Double.longBitsToDouble(0x7ff0_0000_0000_0001L));
    expect(-0.0f).not().toBe(0.0f);
    expect(Float.NaN).toBe(Float.NaN);

    String s = new String("hello");
    expect(s).toBeSameAs(s);
    expect(s).not().toBeSameAs(new String("hello"));

    expect(List.of(1, 2, 3)).toEqual(List.of(1, 2, 3));
    expect(Map.of("a", 1, "b", 2)).toEqual(Map.of("b", 2, "a", 1));
    expect(new byte[] {1, 2}).toEqual(new byte[] {1, 2});
    expect(-0.0d).not().toEqual(0.0d);

    assertThrows(BootstrapAssertionError.class, () -> expect(1).toBe(2));
    assertThrows(BootstrapAssertionError.class, () -> expect(1).not().toBe(1));
    assertThrows(BootstrapAssertionError.class, () -> expect(List.of(1)).toEqual(List.of(2)));
  }

  void booleanNullAndTruthinessMatchers() {
    expect(null).toBeNull();
    expect("x").toBeNotNull();
    expect(true).toBeTrue();
    expect(false).toBeFalse();
    expect(true).toBeTruthy();
    expect(1).toBeTruthy();
    expect("hi").toBeTruthy();
    expect(List.of(1)).toBeTruthy();
    expect(Map.of("k", 1)).toBeTruthy();
    expect(new byte[] {1}).toBeTruthy();
    expect(new Object()).toBeTruthy();

    expect(null).toBeFalsy();
    expect(false).toBeFalsy();
    expect(0).toBeFalsy();
    expect(Double.NaN).toBeFalsy();
    expect("").toBeFalsy();
    expect(List.of()).toBeFalsy();
    expect(Map.of()).toBeFalsy();
    expect(new byte[0]).toBeFalsy();

    expect(Double.NaN).toBeNaN();
    expect(Float.NaN).toBeNaN();
    expect(1.0).not().toBeNaN();
    expect("x").not().toBeNaN();

    assertThrows(BootstrapAssertionError.class, () -> expect("x").toBeNull());
    assertThrows(BootstrapAssertionError.class, () -> expect(null).toBeNotNull());
    assertThrows(BootstrapAssertionError.class, () -> expect(false).toBeTrue());
    assertThrows(BootstrapAssertionError.class, () -> expect(true).toBeFalse());
  }

  void numericOrderingAndCloseToMatchers() {
    expect(10).toBeGreaterThan(5);
    expect(10L).toBeGreaterThanOrEqual(10);
    expect(new BigInteger("100")).toBeGreaterThan(99);
    expect(new BigDecimal("1.5")).toBeLessThan(2.0);
    expect(5.0).toBeLessThanOrEqual(5);
    expect(1.001).toBeCloseTo(1.0);
    expect(1.0001).toBeCloseTo(1.0, 3);
    expect(2.0).not().toBeCloseTo(1.0);

    assertThrows(BootstrapAssertionError.class, () -> expect("x").toBeGreaterThan(1));
    assertThrows(BootstrapAssertionError.class, () -> expect(Double.NaN).toBeGreaterThan(1));
    assertThrows(BootstrapAssertionError.class, () -> expect("x").toBeCloseTo(1.0));
    assertThrows(BootstrapAssertionError.class, () -> expect(2.0).toBeCloseTo(1.0));
  }

  void collectionLengthInstanceAndThrowMatchers() {
    expect("hello world").toContain("world");
    expect(List.of(1, 2, 3)).toContain(2);
    expect(Map.of("alpha", 1)).toContain("alpha");
    expect(new byte[] {10, 20, 30}).toContain(20);
    expect(List.of(1, 2)).not().toContain(9);
    expect(123).not().toContain(1);

    expect("abc").toHaveLength(3);
    expect(List.of(1, 2)).toHaveLength(2);
    expect(Map.of("a", 1)).toHaveLength(1);
    expect(new int[] {1, 2, 3, 4}).toHaveLength(4);
    assertThrows(BootstrapAssertionError.class, () -> expect(123).toHaveLength(1));

    expect("abc").toBeInstanceOf(String.class);

    expectThrown(
            () -> {
              throw new IllegalArgumentException("bad input");
            })
        .toThrow();
    expectThrown(
            () -> {
              throw new IllegalArgumentException("bad input");
            })
        .toThrow(IllegalArgumentException.class);
    expectThrown(
            () -> {
              throw new IllegalArgumentException("bad input");
            })
        .toThrow("bad");
    expectThrown(() -> {}).not().toThrow();

    assertThrows(BootstrapAssertionError.class, () -> expectThrown(() -> {}).toThrow());
    assertThrows(
        BootstrapAssertionError.class,
        () ->
            expectThrown(
                    () -> {
                      throw new IllegalStateException();
                    })
                .toThrow(IllegalArgumentException.class));
    assertThrows(
        BootstrapAssertionError.class,
        () ->
            expectThrown(
                    () -> {
                      throw new IllegalStateException();
                    })
                .toThrow("missing"));
    assertThrows(BootstrapAssertionError.class, () -> expect("not a lambda").toThrow());
  }

  /**
   * Registers every case of this class on the L0 suite, one per former JUnit
   * {@code @Test}; the id is {@code ExpectTest.<method>}. Each case gets a fresh
   * instance, matching JUnit's per-method lifecycle.
   */
  public static void register(Cases cases) {
    cases.add("ExpectTest.identityAndDeepEqualityMatchers", () -> new ExpectTest().identityAndDeepEqualityMatchers());
    cases.add("ExpectTest.booleanNullAndTruthinessMatchers", () -> new ExpectTest().booleanNullAndTruthinessMatchers());
    cases.add("ExpectTest.numericOrderingAndCloseToMatchers", () -> new ExpectTest().numericOrderingAndCloseToMatchers());
    cases.add("ExpectTest.collectionLengthInstanceAndThrowMatchers", () -> new ExpectTest().collectionLengthInstanceAndThrowMatchers());
  }
}
