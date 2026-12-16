package com.codingadventures.conduit;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.Suite;


/**
 * Tests for {@link Application} registration and lifecycle. These exercise the
 * native library (each builder call crosses into Rust) but never start a
 * server, so they are fast.
 */
final class ApplicationTest {

    static void register(Suite suite) {
        TestKit.add(suite, "ApplicationTest.buildersChainAndReturnSameInstance", ApplicationTest::buildersChainAndReturnSameInstance);
        TestKit.add(suite, "ApplicationTest.settingsRoundTrip", ApplicationTest::settingsRoundTrip);
        TestKit.add(suite, "ApplicationTest.nullHandlerRejected", ApplicationTest::nullHandlerRejected);
        TestKit.add(suite, "ApplicationTest.useAfterCloseThrows", ApplicationTest::useAfterCloseThrows);
        TestKit.add(suite, "ApplicationTest.bindingConsumesTheApp", ApplicationTest::bindingConsumesTheApp);
    }

    static void buildersChainAndReturnSameInstance() {
        try (Application app = new Application()) {
            Application a2 = app
                    .get("/", req -> Responses.text("ok"))
                    .post("/u", req -> Responses.text("u"))
                    .put("/p", req -> Responses.text("p"))
                    .delete("/d", req -> Responses.text("d"))
                    .patch("/x", req -> Responses.text("x"))
                    .before(req -> null)
                    .after(req -> null)
                    .notFound(req -> Responses.html("404", 404))
                    .onError(req -> Responses.text("err", 500));
            expect(a2).toBeSameAs(app);
        }
    }

    static void settingsRoundTrip() {
        try (Application app = new Application()) {
            app.set("app_name", "Conduit");
            expect(app.getSetting("app_name")).toBe("Conduit");
            expect(app.getSetting("missing")).toBeNull();
        }
    }

    static void nullHandlerRejected() {
        try (Application app = new Application()) {
            expectThrown(() -> app.get("/", null)).toThrow(NullPointerException.class);
        }
    }

    static void useAfterCloseThrows() {
        Application app = new Application();
        app.close();
        expectThrown(() -> app.get("/", req -> Responses.text("x"))).toThrow(IllegalStateException.class);
    }

    static void bindingConsumesTheApp() {
        Application app = new Application();
        app.get("/", req -> Responses.text("ok"));
        Server server = Server.bind(app, "127.0.0.1", 0);
        try {
            // After a Server consumes it, the app can no longer be used.
            expectThrown(() -> app.get("/late", req -> Responses.text("x"))).toThrow(IllegalStateException.class);
        } finally {
            server.close();
            app.close(); // no-op (consumed) — must not double-free
        }
    }
}
