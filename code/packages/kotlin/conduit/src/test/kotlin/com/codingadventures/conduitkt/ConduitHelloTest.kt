package com.codingadventures.conduitkt

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.time.Duration

/**
 * Integration tests for the bundled 8-route demo ([demoApp]) over real HTTP —
 * the Kotlin equivalent of the other ports' `conduit-hello` test suites.
 *
 * Runs on test-bootstrap's L0 runner (no JUnit). Each case starts its own
 * server and stops it afterwards (the old @BeforeTest / @AfterTest), bounded by
 * the 30s watchdog in [bounded]. The native library is required: a missing
 * cdylib makes cases fail, not skip.
 */
private class HelloFixture {
    lateinit var app: ConduitApp
    var port = 0
    val client: HttpClient = HttpClient.newBuilder()
        .followRedirects(HttpClient.Redirect.NEVER)
        .connectTimeout(Duration.ofSeconds(5))
        .build()

    fun start() {
        app = demoApp()
        app.serveBackground("127.0.0.1", 0)
        Thread.sleep(150)
        port = app.localPort()
    }

    fun stop() {
        app.stop()
        app.close()
    }

    fun get(path: String): HttpResponse<String> =
        client.send(
            HttpRequest.newBuilder(URI.create("http://127.0.0.1:$port$path"))
                .timeout(Duration.ofSeconds(5)).GET().build(),
            HttpResponse.BodyHandlers.ofString(),
        )

    fun post(path: String, body: String): HttpResponse<String> =
        client.send(
            HttpRequest.newBuilder(URI.create("http://127.0.0.1:$port$path"))
                .timeout(Duration.ofSeconds(5))
                .header("content-type", "text/plain")
                .POST(HttpRequest.BodyPublishers.ofString(body)).build(),
            HttpResponse.BodyHandlers.ofString(),
        )
}

internal fun addHelloCases(suite: Suite) {

    suite.add("conduit-kt-hello/root") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/")
            expect(r.statusCode()).toBe(200)
            expect(r.body().contains("Hello from Conduit")).toBeTrue()
            expect(r.body().contains("/hello/Adhithya")).toBeTrue()
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/helloParam") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            expect(f.get("/hello/Adhithya").body().contains("Hello Adhithya")).toBeTrue()
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/echo") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.post("/echo", "ping=pong")
            expect(r.statusCode()).toBe(200)
            expect(r.body()).toBe("ping=pong")
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/echoEmpty") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            expect(f.post("/echo", "").body()).toBe("")
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/redirect") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/redirect")
            expect(r.statusCode()).toBe(301)
            expect(r.headers().firstValue("location").orElse("")).toBe("/")
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/halt") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/halt")
            expect(r.statusCode()).toBe(403)
            expect(r.body()).toBe("Forbidden")
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/down") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/down")
            expect(r.statusCode()).toBe(503)
            expect(r.body()).toBe("Under maintenance")
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/error") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/error")
            expect(r.statusCode()).toBe(500)
            expect(r.body().contains("Internal Server Error")).toBeTrue()
            expect(r.body().contains("Something went wrong")).toBeTrue()
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/missing") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            val r = f.get("/missing")
            expect(r.statusCode()).toBe(404)
            expect(r.body().contains("Not Found: /missing")).toBeTrue()
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/anyUnknownIs404") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            expect(f.get("/a/b/c").statusCode()).toBe(404)
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/localPortAssigned") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            expect(f.port > 0).toBeTrue()
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }

    suite.add("conduit-kt-hello/appNameSetting") {
        val f = HelloFixture()
        bounded {
            f.start()
            try {
            demoApp().use { expect(it.getSetting("app_name")).toBe("Conduit Hello (Kotlin)") }
            } finally {
                f.stop()
            }
        }
        Verdict.Pass
    }
}
