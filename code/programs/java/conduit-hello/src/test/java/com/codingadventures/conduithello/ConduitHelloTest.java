package com.codingadventures.conduithello;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.conduit.Application;
import com.codingadventures.conduit.Server;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * Integration tests for the conduit-hello demo, driven over real HTTP.
 *
 * <p>The suite runs on test-bootstrap's L0 runner (no JUnit). Every case, and
 * the shared server's start-up, is bounded to 30s by a watchdog so a hung
 * server/dispatch surfaces as a failure instead of stalling CI toward the
 * multi-hour job limit. The native library is required: a missing cdylib makes
 * cases fail, not skip.
 */
public final class ConduitHelloTest {

    private static final long TIMEOUT_SECONDS = 30;

    private final ExecutorService watchdog = Executors.newCachedThreadPool(r -> {
        Thread t = new Thread(r, "conduit-hello-watchdog");
        t.setDaemon(true);
        return t;
    });
    private boolean started;
    private Application app;
    private Server server;
    private int port;
    private final HttpClient client = HttpClient.newBuilder()
            .followRedirects(HttpClient.Redirect.NEVER)
            .connectTimeout(Duration.ofSeconds(5))
            .build();

    public static void main(String[] args) {
        ConduitHelloTest t = new ConduitHelloTest();
        Suite suite = new Suite();
        t.register(suite);
        int code;
        try {
            code = L0Runner.runMain(suite, args);
        } finally {
            t.stop();
        }
        System.exit(code);
    }

    private void register(Suite suite) {
        add(suite, "rootIsHtml", this::rootIsHtml);
        add(suite, "helloCapturesParam", this::helloCapturesParam);
        add(suite, "helloWorks", this::helloWorks);
        add(suite, "echoReturnsBody", this::echoReturnsBody);
        add(suite, "echoPreservesJsonBody", this::echoPreservesJsonBody);
        add(suite, "redirectIs301ToRoot", this::redirectIs301ToRoot);
        add(suite, "haltIs403", this::haltIs403);
        add(suite, "downTriggersBeforeFilter", this::downTriggersBeforeFilter);
        add(suite, "errorRoutesToErrorHandler", this::errorRoutesToErrorHandler);
        add(suite, "missingReturnsCustomNotFound", this::missingReturnsCustomNotFound);
        add(suite, "anyUnknownPathIs404", this::anyUnknownPathIs404);
        add(suite, "appFactoryIsPureAndInspectable", this::appFactoryIsPureAndInspectable);
        add(suite, "localPortIsAssigned", this::localPortIsAssigned);
        add(suite, "emptyEchoBody", this::emptyEchoBody);
    }

    private void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                bounded(body);
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }

    /** Runs {@code body} (after lazy server start-up) under the 30s watchdog. */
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
        } catch (TimeoutException e) {
            f.cancel(true);
            throw new AssertionError("timed out after " + TIMEOUT_SECONDS + "s");
        } catch (ExecutionException e) {
            throw e.getCause().getCause() != null ? e.getCause().getCause() : e.getCause();
        }
    }

    private synchronized void ensureStarted() throws Exception {
        if (started) {
            return;
        }
        started = true;
        app = ConduitHello.app();
        server = Server.bind(app, "127.0.0.1", 0);
        server.serveBackground();
        Thread.sleep(150);
        port = server.localPort();
    }

    /** Asserts {@code cond}, reporting {@code message} when it does not hold. */
    private static void require(boolean cond, String message) {
        if (!cond) {
            throw new BootstrapAssertionError(message);
        }
    }

    /** Stops the shared server and application (the old @AfterAll). */
    void stop() {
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
        return client.send(
                HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + port + path))
                        .timeout(Duration.ofSeconds(5)).GET().build(),
                HttpResponse.BodyHandlers.ofString());
    }

    private HttpResponse<String> post(String path, String body) throws Exception {
        return client.send(
                HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + port + path))
                        .timeout(Duration.ofSeconds(5))
                        .header("content-type", "text/plain")
                        .POST(HttpRequest.BodyPublishers.ofString(body)).build(),
                HttpResponse.BodyHandlers.ofString());
    }

    void rootIsHtml() throws Exception {
        HttpResponse<String> r = get("/");
        expect(r.statusCode()).toBe(200);
        expect(r.body().contains("Hello from Conduit")).toBeTrue();
        expect(r.body().contains("/hello/Adhithya")).toBeTrue();
    }

    void helloCapturesParam() throws Exception {
        expect(get("/hello/Adhithya").body().contains("Hello Adhithya")).toBeTrue();
    }

    void helloWorks() throws Exception {
        expect(get("/hello/World").body().contains("Hello World")).toBeTrue();
    }

    void echoReturnsBody() throws Exception {
        HttpResponse<String> r = post("/echo", "hello world");
        expect(r.statusCode()).toBe(200);
        expect(r.body()).toBe("hello world");
    }

    void echoPreservesJsonBody() throws Exception {
        String payload = "{\"ping\":\"pong\"}";
        expect(post("/echo", payload).body()).toBe(payload);
    }

    void redirectIs301ToRoot() throws Exception {
        HttpResponse<String> r = get("/redirect");
        expect(r.statusCode()).toBe(301);
        expect(r.headers().firstValue("location").orElse("")).toBe("/");
    }

    void haltIs403() throws Exception {
        HttpResponse<String> r = get("/halt");
        expect(r.statusCode()).toBe(403);
        expect(r.body()).toBe("Forbidden");
    }

    void downTriggersBeforeFilter() throws Exception {
        HttpResponse<String> r = get("/down");
        expect(r.statusCode()).toBe(503);
        expect(r.body()).toBe("Under maintenance");
    }

    void errorRoutesToErrorHandler() throws Exception {
        HttpResponse<String> r = get("/error");
        expect(r.statusCode()).toBe(500);
        expect(r.body().contains("Internal Server Error")).toBeTrue();
        require(r.body().contains("Something went wrong"), r.body());
    }

    void missingReturnsCustomNotFound() throws Exception {
        HttpResponse<String> r = get("/missing");
        expect(r.statusCode()).toBe(404);
        expect(r.body().contains("Not Found: /missing")).toBeTrue();
    }

    void anyUnknownPathIs404() throws Exception {
        expect(get("/anything/else").statusCode()).toBe(404);
    }

    void appFactoryIsPureAndInspectable() {
        try (Application a = ConduitHello.app()) {
            expect(a.getSetting("app_name")).toBe("Conduit Hello (Java)");
        }
    }

    void localPortIsAssigned() {
        expect(port > 0).toBeTrue();
    }

    void emptyEchoBody() throws Exception {
        expect(post("/echo", "").body()).toBe("");
    }
}
