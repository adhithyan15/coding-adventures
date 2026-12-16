package com.codingadventures.conduit;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;
import static com.codingadventures.conduit.TestKit.require;

import com.codingadventures.testbootstrap.l0.Suite;

import java.util.Map;

/** Pure-JVM tests for the {@link Responses} factory helpers (no native lib). */
final class ResponsesTest {

    static void register(Suite suite) {
        TestKit.add(suite, "ResponsesTest.htmlDefaultsTo200AndSetsContentType", ResponsesTest::htmlDefaultsTo200AndSetsContentType);
        TestKit.add(suite, "ResponsesTest.htmlWithExplicitStatus", ResponsesTest::htmlWithExplicitStatus);
        TestKit.add(suite, "ResponsesTest.jsonSetsApplicationJson", ResponsesTest::jsonSetsApplicationJson);
        TestKit.add(suite, "ResponsesTest.jsonWithStatus", ResponsesTest::jsonWithStatus);
        TestKit.add(suite, "ResponsesTest.textSetsTextPlain", ResponsesTest::textSetsTextPlain);
        TestKit.add(suite, "ResponsesTest.respondPassesEverythingThrough", ResponsesTest::respondPassesEverythingThrough);
        TestKit.add(suite, "ResponsesTest.respondWithoutHeaders", ResponsesTest::respondWithoutHeaders);
        TestKit.add(suite, "ResponsesTest.haltSetsStatusAndBody", ResponsesTest::haltSetsStatusAndBody);
        TestKit.add(suite, "ResponsesTest.redirectDefaults302WithLocation", ResponsesTest::redirectDefaults302WithLocation);
        TestKit.add(suite, "ResponsesTest.redirectWithExplicitStatus", ResponsesTest::redirectWithExplicitStatus);
        TestKit.add(suite, "ResponsesTest.redirectRejectsCrlf", ResponsesTest::redirectRejectsCrlf);
        TestKit.add(suite, "ResponsesTest.headersEncodedIsPercentEncodedPairs", ResponsesTest::headersEncodedIsPercentEncodedPairs);
        TestKit.add(suite, "ResponsesTest.headersEncodedDropsCrlfBearingHeaders", ResponsesTest::headersEncodedDropsCrlfBearingHeaders);
        TestKit.add(suite, "ResponsesTest.headersEncodedLowercasesNames", ResponsesTest::headersEncodedLowercasesNames);
    }

    static void htmlDefaultsTo200AndSetsContentType() {
        Response r = Responses.html("<h1>OK</h1>");
        expect(r.status()).toBe(200);
        expect(r.body()).toBe("<h1>OK</h1>");
        expect(r.headers().get("content-type")).toBe("text/html; charset=utf-8");
    }

    static void htmlWithExplicitStatus() {
        Response r = Responses.html("<h1>Created</h1>", 201);
        expect(r.status()).toBe(201);
    }

    static void jsonSetsApplicationJson() {
        Response r = Responses.json("{\"ok\":true}");
        expect(r.status()).toBe(200);
        expect(r.headers().get("content-type")).toBe("application/json");
        expect(r.body()).toBe("{\"ok\":true}");
    }

    static void jsonWithStatus() {
        expect(Responses.json("{\"error\":\"x\"}", 500).status()).toBe(500);
    }

    static void textSetsTextPlain() {
        Response r = Responses.text("pong");
        expect(r.headers().get("content-type")).toBe("text/plain; charset=utf-8");
        expect(r.body()).toBe("pong");
    }

    static void respondPassesEverythingThrough() {
        Response r = Responses.respond(204, "", Map.of("x-custom", "v"));
        expect(r.status()).toBe(204);
        expect(r.headers().get("x-custom")).toBe("v");
        expect(r.body()).toBe("");
    }

    static void respondWithoutHeaders() {
        Response r = Responses.respond(200, "hi");
        expect(r.status()).toBe(200);
        expect(r.headers().isEmpty()).toBeTrue();
    }

    static void haltSetsStatusAndBody() {
        Response r = Responses.halt(403, "Forbidden");
        expect(r.status()).toBe(403);
        expect(r.body()).toBe("Forbidden");
    }

    static void redirectDefaults302WithLocation() {
        Response r = Responses.redirect("/login");
        expect(r.status()).toBe(302);
        expect(r.headers().get("location")).toBe("/login");
        expect(r.body()).toBe("");
    }

    static void redirectWithExplicitStatus() {
        expect(Responses.redirect("/new", 301).status()).toBe(301);
    }

    static void redirectRejectsCrlf() {
        expectThrown(() -> Responses.redirect("/x\r\nSet-Cookie: evil=1")).toThrow(IllegalArgumentException.class);
    }

    static void headersEncodedIsPercentEncodedPairs() {
        Response r = Responses.respond(200, "b", Map.of("content-type", "text/html"));
        // single pair → "content-type=text%2Fhtml"
        String enc = r.headersEncoded();
        require(enc.startsWith("content-type="), enc);
        require(enc.contains("%2F"), enc); // '/' is percent-encoded
    }

    static void headersEncodedDropsCrlfBearingHeaders() {
        Response r = Responses.respond(200, "b", Map.of("x-bad", "line1\r\nline2"));
        expect(r.headersEncoded()).toBe("");
    }

    static void headersEncodedLowercasesNames() {
        Response r = Responses.respond(200, "b", Map.of("X-Upper", "v"));
        expect(r.headersEncoded().startsWith("x-upper=")).toBeTrue();
    }
}
