package com.codingadventures.conduitkt

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.time.Duration
import kotlin.system.exitProcess

/**
 * Tests for the Kotlin Conduit DSL. The response-helper and builder paths are
 * exercised directly; the request handling is verified end-to-end over real
 * HTTP (the Java `Request` constructor is package-private, so the lazy-map
 * parsing is covered through the running server rather than in isolation).
 *
 * Runs on test-bootstrap's L0 runner (no JUnit). Each case is bounded by the
 * 30s watchdog in [bounded] (same hardening as the Java port) and closes any
 * server it started afterwards (the old @AfterTest). The native library is
 * required: a missing cdylib makes cases fail, not skip.
 */
private class KtFixture {
    var appHandle: ConduitApp? = null
    val client: HttpClient = HttpClient.newBuilder()
        .followRedirects(HttpClient.Redirect.NEVER)
        .connectTimeout(Duration.ofSeconds(5))
        .build()

    fun tearDown() {
        appHandle?.let {
            it.stop()
            it.close()
        }
        appHandle = null
    }

    fun start(block: ConduitBuilder.() -> Unit): Int {
        val app = conduit(block)
        appHandle = app
        app.serveBackground("127.0.0.1", 0)
        Thread.sleep(150)
        return app.localPort()
    }

    fun get(port: Int, path: String): HttpResponse<String> =
        client.send(
            HttpRequest.newBuilder(URI.create("http://127.0.0.1:$port$path"))
                .timeout(Duration.ofSeconds(5)).GET().build(),
            HttpResponse.BodyHandlers.ofString(),
        )

    fun post(port: Int, path: String, body: String): HttpResponse<String> =
        client.send(
            HttpRequest.newBuilder(URI.create("http://127.0.0.1:$port$path"))
                .timeout(Duration.ofSeconds(5))
                .header("content-type", "text/plain")
                .POST(HttpRequest.BodyPublishers.ofString(body)).build(),
            HttpResponse.BodyHandlers.ofString(),
        )
}

/** Registers one case that gets a fresh fixture, runs under the watchdog, then tears down. */
private fun Suite.ktCase(name: String, body: KtFixture.() -> Unit) {
    add("conduit-kt/$name") {
        val f = KtFixture()
        try {
            bounded { f.body() }
        } finally {
            f.tearDown()
        }
        Verdict.Pass
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ── Response-helper unit tests (no server) ──────────────────────────────

    suite.ktCase("htmlHelper") {
        val r = html("<h1>Hi</h1>")
        expect(r.status()).toBe(200)
        expect(r.body()).toBe("<h1>Hi</h1>")
        expect(r.headers()["content-type"]).toBe("text/html; charset=utf-8")
    }

    suite.ktCase("jsonAndTextAndRespondHelpers") {
        expect(json("{}").headers()["content-type"]).toBe("application/json")
        expect(text("x", 201).status()).toBe(201)
        val r = respond(204, "", mapOf("x-y" to "z"))
        expect(r.headers()["x-y"]).toBe("z")
    }

    suite.ktCase("haltAndRedirectHelpers") {
        expect(halt(403, "no").status()).toBe(403)
        val r = redirect("/new", 301)
        expect(r.status()).toBe(301)
        expect(r.headers()["location"]).toBe("/new")
    }

    // ── E2E tests ────────────────────────────────────────────────────────────

    suite.ktCase("routesRespond") {
        val port = start {
            before { if (it.path == "/down") halt(503, "Maintenance") else null }
            get("/") { html("<h1>OK</h1>") }
            get("/ping") { text("pong") }
            get("/hello/:name") { json("""{"hi":"${it["name"]}"}""") }
            get("/search") { text("q=${it.queryParams()["q"]}") }
            post("/echo") { respond(200, it.body, mapOf("content-type" to it.contentType)) }
            get("/old") { redirect("/new") }
            get("/forbidden") { halt(403, "Forbidden") }
            get("/boom") { throw RuntimeException("kaboom") }
            notFound { html("Not Found: ${it.path}", 404) }
            onError { json("""{"error":"${it.error}"}""", 500) }
        }

        expect(get(port, "/").body()).toBe("<h1>OK</h1>")
        expect(get(port, "/ping").body()).toBe("pong")
        expect(get(port, "/hello/Ada").body().contains("Ada")).toBeTrue()
        expect(get(port, "/search?q=hello").body().contains("hello")).toBeTrue()
        expect(post(port, "/echo", "hello world").body()).toBe("hello world")

        val down = get(port, "/down")
        expect(down.statusCode()).toBe(503)
        expect(down.body()).toBe("Maintenance")

        val old = get(port, "/old")
        expect(old.statusCode()).toBe(302)
        expect(old.headers().firstValue("location").orElse("")).toBe("/new")

        expect(get(port, "/forbidden").statusCode()).toBe(403)

        val boom = get(port, "/boom")
        expect(boom.statusCode()).toBe(500)
        expect(boom.body().contains("kaboom")).toBeTrue()

        val missing = get(port, "/missing")
        expect(missing.statusCode()).toBe(404)
        expect(missing.body().contains("Not Found: /missing")).toBeTrue()
    }

    suite.ktCase("serverMetadataAndRunning") {
        val app = conduit { get("/") { text("ok") } }
        appHandle = app
        app.serveBackground("127.0.0.1", 0)
        Thread.sleep(150)
        expect(app.localPort() > 0).toBeTrue()
        expect(app.running()).toBeTrue()
        app.stop()
        expect(app.running()).toBeFalse()
    }

    suite.ktCase("settingsReadableBeforeBind") {
        conduit { set("app_name", "Conduit KT") }.use {
            expect(it.getSetting("app_name")).toBe("Conduit KT")
        }
    }

    addHelloCases(suite)
    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
