package com.codingadventures.conduit;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.Suite;

import java.util.Map;

/** Pure-JVM tests for {@link HaltException} (no native lib). */
final class HaltExceptionTest {

    static void register(Suite suite) {
        TestKit.add(suite, "HaltExceptionTest.storesStatusAndBody", HaltExceptionTest::storesStatusAndBody);
        TestKit.add(suite, "HaltExceptionTest.storesHeaders", HaltExceptionTest::storesHeaders);
        TestKit.add(suite, "HaltExceptionTest.nullBodyBecomesEmpty", HaltExceptionTest::nullBodyBecomesEmpty);
        TestKit.add(suite, "HaltExceptionTest.isRuntimeExceptionAndThrowable", HaltExceptionTest::isRuntimeExceptionAndThrowable);
        TestKit.add(suite, "HaltExceptionTest.messageIncludesStatus", HaltExceptionTest::messageIncludesStatus);
    }

    static void storesStatusAndBody() {
        HaltException e = new HaltException(503, "Maintenance");
        expect(e.status()).toBe(503);
        expect(e.body()).toBe("Maintenance");
        expect(e.headersEncoded().isEmpty()).toBeTrue();
    }

    static void storesHeaders() {
        HaltException e = new HaltException(301, "", Map.of("location", "/new"));
        expect(e.status()).toBe(301);
        expect(e.headersEncoded().startsWith("location=")).toBeTrue();
    }

    static void nullBodyBecomesEmpty() {
        expect(new HaltException(404, null).body()).toBe("");
    }

    static void isRuntimeExceptionAndThrowable() {
        HaltException e = null;
        try {
            throw new HaltException(418, "teapot");
        } catch (HaltException caught) {
            e = caught;
        }
        expect(e).toBeNotNull();
        expect(e.status()).toBe(418);
        expect(e.body()).toBe("teapot");
    }

    static void messageIncludesStatus() {
        expect(new HaltException(500, "x").getMessage().contains("500")).toBeTrue();
    }
}
