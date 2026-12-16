package com.codingadventures.conduit;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.conduit.TestKit.require;

import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.Suite;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

/**
 * End-to-end tests: a real server on an OS-assigned port, driven over HTTP with
 * {@link HttpClient}. One application with every feature is started once and
 * shared across the test methods.
 *
 * <p>Every case (and the server start-up) is bounded to 30s by a watchdog, so a
 * hung server/dispatch surfaces as a clear failure instead of stalling the
 * whole CI job toward the multi-hour default limit. The shared server is
 * started lazily on first use and stopped by {@link #shutdown()} after the
 * suite finishes.
 */
final class ServerTest {

    private static final long TIMEOUT_SECONDS = 30;

    private final ExecutorService watchdog = Executors.newCachedThreadPool(r -> {
        Thread t = new Thread(r, "server-test-watchdog");
        t.setDaemon(true);
        return t;
    });
    private boolean started;

    /** Runs {@code body} under the 30s watchdog, rethrowing whatever it threw. */
    private void bounded(Expect.ThrowingRunnable body) throws Throwable {
        Future<?> f = watchdog.submit(() -> {
            try {
                ensureStarted();
                body.run();
            } catch (Throwable t) {
                throw new RuntimeException(t);
            }
        });
        try {
            f.get(TIMEOUT_SECONDS, TimeUnit.SECONDS);
        } catch (java.util.concurrent.TimeoutException e) {
            f.cancel(true);
            throw new AssertionError("timed out after " + TIMEOUT_SECONDS + "s");
        } catch (java.util.concurrent.ExecutionException e) {
            throw e.getCause().getCause() != null ? e.getCause().getCause() : e.getCause();
        }
    }

    private void addCase(Suite suite, String name, Expect.ThrowingRunnable body) {
        TestKit.add(suite, "ServerTest." + name, () -> bounded(body));
    }

    void register(Suite suite) {
        addCase(suite, "rootReturnsHtml", this::rootReturnsHtml);
        addCase(suite, "pingReturnsText", this::pingReturnsText);
        addCase(suite, "healthReturnsJson", this::healthReturnsJson);
        addCase(suite, "routeParamCaptured", this::routeParamCaptured);
        addCase(suite, "queryParamsParsed", this::queryParamsParsed);
        addCase(suite, "echoReturnsBody", this::echoReturnsBody);
        addCase(suite, "beforeFilterHalts", this::beforeFilterHalts);
        addCase(suite, "redirectReturns302WithLocation", this::redirectReturns302WithLocation);
        addCase(suite, "haltResponseReturns403", this::haltResponseReturns403);
        addCase(suite, "thrownHaltExceptionReturnsStatus", this::thrownHaltExceptionReturnsStatus);
        addCase(suite, "thrownErrorRoutesToErrorHandler", this::thrownErrorRoutesToErrorHandler);
        addCase(suite, "notFoundHandlerRuns", this::notFoundHandlerRuns);
        addCase(suite, "serverMetadata", this::serverMetadata);
        addCase(suite, "runningTogglesAfterStop", this::runningTogglesAfterStop);
    }

    private Application app;
    private Server server;
    private int port;
    private final HttpClient client = HttpClient.newBuilder()
            .followRedirects(HttpClient.Redirect.NEVER)
            .connectTimeout(Duration.ofSeconds(5))
            .build();

    private synchronized void ensureStarted() throws Exception {
        if (started) {
            return;
        }
        app = new Application();
        app.before(req -> req.path().equals("/down") ? Responses.halt(503, "Maintenance") : null)
                .get("/", req -> Responses.html("<h1>OK</h1>"))
                .get("/ping", req -> Responses.text("pong"))
                .get("/health", req -> Responses.json("{\"ok\":true}"))
                .get("/hello/:name", req -> Responses.text("Hello " + req.param("name")))
                .get("/search", req -> Responses.text("q=" + req.queryParam("q")))
                .post("/echo", req -> Responses.respond(200, req.body(),
                        java.util.Map.of("content-type", "text/plain; charset=utf-8")))
                .get("/old", req -> Responses.redirect("/new"))
                .get("/forbidden", req -> Responses.halt(403, "Forbidden"))
                .get("/deephalt", req -> {
                    throw new HaltException(401, "deep");
                })
                .get("/boom", req -> {
                    throw new RuntimeException("kaboom");
                })
                .notFound(req -> Responses.html("Not Found: " + req.path(), 404))
                .onError(req -> Responses.json("{\"error\":\"" + req.error() + "\"}", 500));

        server = Server.bind(app, "127.0.0.1", 0);
        server.serveBackground();
        // Give the background server a moment to bind/accept.
        Thread.sleep(150);
        port = server.localPort();
        // Mark started only once the server is up, so a failed start is
        // retried by the next case and reports its real error.
        started = true;
    }

    /** Stops the shared server and application (the old @AfterAll). */
    void shutdown() {
        watchdog.shutdownNow();
        if (server != null) {
            server.stop();
            server.close();
        }
        if (app != null) {
            app.close();
        }
    }

    private HttpResponse<String> get(String path) throws Exception {
        HttpRequest request = HttpRequest.newBuilder()
                .uri(URI.create("http://127.0.0.1:" + port + path))
                .timeout(Duration.ofSeconds(5))
                .GET()
                .build();
        return client.send(request, HttpResponse.BodyHandlers.ofString());
    }

    private HttpResponse<String> post(String path, String body) throws Exception {
        HttpRequest request = HttpRequest.newBuilder()
                .uri(URI.create("http://127.0.0.1:" + port + path))
                .timeout(Duration.ofSeconds(5))
                .header("content-type", "text/plain")
                .POST(HttpRequest.BodyPublishers.ofString(body))
                .build();
        return client.send(request, HttpResponse.BodyHandlers.ofString());
    }

    void rootReturnsHtml() throws Exception {
        HttpResponse<String> r = get("/");
        expect(r.statusCode()).toBe(200);
        expect(r.body()).toBe("<h1>OK</h1>");
        expect(r.headers().firstValue("content-type").orElse("").contains("text/html")).toBeTrue();
    }

    void pingReturnsText() throws Exception {
        expect(get("/ping").body()).toBe("pong");
    }

    void healthReturnsJson() throws Exception {
        HttpResponse<String> r = get("/health");
        expect(r.statusCode()).toBe(200);
        expect(r.body().contains("\"ok\":true")).toBeTrue();
    }

    void routeParamCaptured() throws Exception {
        expect(get("/hello/Adhithya").body()).toBe("Hello Adhithya");
    }

    void queryParamsParsed() throws Exception {
        expect(get("/search?q=hello&n=5").body()).toBe("q=hello");
    }

    void echoReturnsBody() throws Exception {
        HttpResponse<String> r = post("/echo", "hello world");
        expect(r.statusCode()).toBe(200);
        expect(r.body()).toBe("hello world");
    }

    void beforeFilterHalts() throws Exception {
        HttpResponse<String> r = get("/down");
        expect(r.statusCode()).toBe(503);
        expect(r.body()).toBe("Maintenance");
    }

    void redirectReturns302WithLocation() throws Exception {
        HttpResponse<String> r = get("/old");
        expect(r.statusCode()).toBe(302);
        expect(r.headers().firstValue("location").orElse("")).toBe("/new");
    }

    void haltResponseReturns403() throws Exception {
        HttpResponse<String> r = get("/forbidden");
        expect(r.statusCode()).toBe(403);
        expect(r.body()).toBe("Forbidden");
    }

    void thrownHaltExceptionReturnsStatus() throws Exception {
        HttpResponse<String> r = get("/deephalt");
        expect(r.statusCode()).toBe(401);
        expect(r.body()).toBe("deep");
    }

    void thrownErrorRoutesToErrorHandler() throws Exception {
        HttpResponse<String> r = get("/boom");
        expect(r.statusCode()).toBe(500);
        require(r.body().contains("kaboom"), r.body());
    }

    void notFoundHandlerRuns() throws Exception {
        HttpResponse<String> r = get("/missing");
        expect(r.statusCode()).toBe(404);
        expect(r.body().contains("Not Found: /missing")).toBeTrue();
    }

    void serverMetadata() {
        expect(port > 0).toBeTrue();
        expect(server.running()).toBeTrue();
    }

    void runningTogglesAfterStop() throws Exception {
        try (Application a = new Application()) {
            a.get("/", req -> Responses.text("ok"));
            Server s = Server.bind(a, "127.0.0.1", 0);
            s.serveBackground();
            // Let the background accept loop fully enter its event wait before
            // stopping, so stop() reliably wakes it (mirrors the @BeforeAll
            // pattern). Stopping the instant after serveBackground() can race
            // the loop's startup on some platforms.
            Thread.sleep(150);
            expect(s.running()).toBeTrue();
            s.stop();
            expect(s.running()).toBeFalse();
            s.close();
        }
    }
}
