package com.codingadventures.conduit;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.Suite;


/**
 * Pure-JVM tests for {@link Request} parsing (no native lib). The constructor
 * is package-private; we feed it the same percent-encoded wire format the Rust
 * side produces.
 */
final class RequestTest {

    static void register(Suite suite) {
        TestKit.add(suite, "RequestTest.scalarAccessors", RequestTest::scalarAccessors);
        TestKit.add(suite, "RequestTest.nullsBecomeDefaults", RequestTest::nullsBecomeDefaults);
        TestKit.add(suite, "RequestTest.routeParamsParseAndDecode", RequestTest::routeParamsParseAndDecode);
        TestKit.add(suite, "RequestTest.percentEncodedValuesDecode", RequestTest::percentEncodedValuesDecode);
        TestKit.add(suite, "RequestTest.queryParamsParseFromQueryString", RequestTest::queryParamsParseFromQueryString);
        TestKit.add(suite, "RequestTest.queryStringPlusIsSpace", RequestTest::queryStringPlusIsSpace);
        TestKit.add(suite, "RequestTest.headersParseLowercasedAndCaseInsensitiveLookup", RequestTest::headersParseLowercasedAndCaseInsensitiveLookup);
        TestKit.add(suite, "RequestTest.emptyEncodedMapsAreEmpty", RequestTest::emptyEncodedMapsAreEmpty);
        TestKit.add(suite, "RequestTest.mapsAreCachedAcrossCalls", RequestTest::mapsAreCachedAcrossCalls);
        TestKit.add(suite, "RequestTest.errorFieldSurfacedForErrorHandler", RequestTest::errorFieldSurfacedForErrorHandler);
    }

    private static Request req(String routeParamsEnc, String queryString, String headersEnc) {
        return new Request("GET", "/p", queryString, "body", "application/json",
                "127.0.0.1", routeParamsEnc, headersEnc, "");
    }

    static void scalarAccessors() {
        Request r = new Request("POST", "/echo", "a=1", "hello", "text/plain",
                "10.0.0.1", "", "", "");
        expect(r.method()).toBe("POST");
        expect(r.path()).toBe("/echo");
        expect(r.queryString()).toBe("a=1");
        expect(r.body()).toBe("hello");
        expect(r.contentType()).toBe("text/plain");
        expect(r.remoteAddr()).toBe("10.0.0.1");
        expect(r.error()).toBe("");
    }

    static void nullsBecomeDefaults() {
        Request r = new Request(null, null, null, null, null, null, null, null, null);
        expect(r.method()).toBe("");
        expect(r.path()).toBe("/");
        expect(r.body()).toBe("");
        expect(r.params().isEmpty()).toBeTrue();
    }

    static void routeParamsParseAndDecode() {
        Request r = req("name=world&id=42", "", "");
        expect(r.param("name")).toBe("world");
        expect(r.param("id")).toBe("42");
        expect(r.param("missing")).toBeNull();
    }

    static void percentEncodedValuesDecode() {
        // "%20" → space, "%2F" → '/', "%2B" → '+'
        Request r = req("greeting=hello%20world&path=a%2Fb&op=1%2B1", "", "");
        expect(r.param("greeting")).toBe("hello world");
        expect(r.param("path")).toBe("a/b");
        expect(r.param("op")).toBe("1+1");
    }

    static void queryParamsParseFromQueryString() {
        Request r = req("", "q=hello&page=2", "");
        expect(r.queryParam("q")).toBe("hello");
        expect(r.queryParam("page")).toBe("2");
        expect(r.queryParam("nope")).toBeNull();
    }

    static void queryStringPlusIsSpace() {
        // Raw query strings use '+' for space (form convention); URLDecoder honors it.
        Request r = req("", "q=hello+world", "");
        expect(r.queryParam("q")).toBe("hello world");
    }

    static void headersParseLowercasedAndCaseInsensitiveLookup() {
        Request r = req("", "", "content-type=application%2Fjson&host=localhost");
        expect(r.header("content-type")).toBe("application/json");
        expect(r.header("Content-Type")).toBe("application/json"); // case-insensitive
        expect(r.header("host")).toBe("localhost");
        expect(r.header("x-absent")).toBeNull();
    }

    static void emptyEncodedMapsAreEmpty() {
        Request r = req("", "", "");
        expect(r.params().isEmpty()).toBeTrue();
        expect(r.queryParams().isEmpty()).toBeTrue();
        expect(r.headers().isEmpty()).toBeTrue();
    }

    static void mapsAreCachedAcrossCalls() {
        Request r = req("k=v", "", "");
        expect(r.params()).toBe(r.params()); // stable
        expect(r.param("k")).toBe("v");
    }

    static void errorFieldSurfacedForErrorHandler() {
        Request r = new Request("GET", "/boom", "", "", "", "127.0.0.1", "", "",
                "RuntimeException: kaboom");
        expect(r.error()).toBe("RuntimeException: kaboom");
    }
}
