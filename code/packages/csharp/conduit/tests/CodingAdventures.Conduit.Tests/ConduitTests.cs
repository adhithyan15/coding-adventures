// ConduitTests.cs — 36 Level 0 TAP v14 tests for CodingAdventures.Conduit (WEB15)
//
// Tests are organised in four groups:
//   1. Response unit tests        — pure managed code, no native library
//   2. Application unit tests     — configure-only, require native library
//   3. Server lifecycle tests     — bind + LocalPort + IsRunning + Dispose
//   4. End-to-end HTTP tests      — ServeBackground + HttpClient
//
// E2E WATCHDOG
// ─────────────
// A 30-second System.Threading.Timer fires Environment.Exit(1) to prevent the
// test run from hanging in CI if a deadlock occurs. The timer is cancelled once
// the E2E fixture is disposed at the end of Main.

using System.Net;
using System.Text;
using System.Text.Json;
using CodingAdventures.Conduit;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Conduit.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="CodingAdventures.Conduit"/>.
/// Exercises response factories, native handle management, server lifecycle,
/// and end-to-end HTTP routing without external test framework dependencies.
/// </summary>
public static class ConduitTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        ServerFixture? e2eFixture = null;
        ServerFixture GetFixture() => e2eFixture ??= new ServerFixture();

        try
        {
            return RunMain.Run(BuildSuite(GetFixture), args);
        }
        finally
        {
            e2eFixture?.Dispose();
        }
    }

    public static Suite BuildSuite(Func<ServerFixture>? fixtureProvider = null)
    {
        Suite suite = new();

        ServerFixture? ownedFixture = null;
        ServerFixture GetFixture() => fixtureProvider is not null
            ? fixtureProvider()
            : (ownedFixture ??= new ServerFixture());

        // ═══════════════════════════════════════════════════════════════════════
        // GROUP 1 — Response unit tests (pure managed; native library NOT required)
        // ═══════════════════════════════════════════════════════════════════════

        suite.Add("conduit/response/html-default-status-is-200", _ =>
        {
            var r = Response.Html("<p>hi</p>");
            Expect(r.Status).ToBe(200);
            return Verdict.Pass;
        });

        suite.Add("conduit/response/html-sets-content-type-header", _ =>
        {
            var r = Response.Html("<p>hi</p>");
            Expect(r.Headers.Any(h =>
                h.Name == "content-type" &&
                h.Value.StartsWith("text/html", StringComparison.Ordinal))).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/html-explicit-status", _ =>
        {
            var r = Response.Html("<p>created</p>", 201);
            Expect(r.Status).ToBe(201);
            return Verdict.Pass;
        });

        suite.Add("conduit/response/json-sets-content-type-header", _ =>
        {
            var r = Response.Json("{}", 200);
            Expect(r.Headers.Any(h =>
                h.Name == "content-type" &&
                h.Value == "application/json")).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/text-sets-content-type-header", _ =>
        {
            var r = Response.Text("hello");
            Expect(r.Headers.Any(h =>
                h.Name == "content-type" &&
                h.Value.StartsWith("text/plain", StringComparison.Ordinal))).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/respond-preserves-arbitrary-headers", _ =>
        {
            var r = Response.Respond(418, "teapot",
                ("x-custom", "value1"),
                ("x-other", "value2"));
            Expect(r.Status).ToBe(418);
            Expect(r.Body).ToBe("teapot");
            Expect(r.Headers.Any(h => h.Name == "x-custom" && h.Value == "value1")).ToBeTrue();
            Expect(r.Headers.Any(h => h.Name == "x-other" && h.Value == "value2")).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/redirect-default-302-with-location", _ =>
        {
            var r = Response.Redirect("/new-path");
            Expect(r.Status).ToBe(302);
            Expect(r.Headers.Any(h =>
                h.Name == "location" && h.Value == "/new-path")).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/redirect-rejects-cr", _ =>
        {
            Expect(() => Response.Redirect("/path\r\nX-Injected: bad")).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("conduit/response/redirect-rejects-lf", _ =>
        {
            Expect(() => Response.Redirect("/path\nX-Injected: bad")).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        // ═══════════════════════════════════════════════════════════════════════
        // GROUP 2 — Application unit tests (native library required)
        // ═══════════════════════════════════════════════════════════════════════

        suite.Add("conduit/application/set-and-get-setting-round-trip", _ =>
        {
            using var app = new Application();
            app.Set("key", "value");
            Expect(app.GetSetting("key")).ToBe("value");
            return Verdict.Pass;
        });

        suite.Add("conduit/application/get-setting-missing-key-returns-null", _ =>
        {
            using var app = new Application();
            Expect(app.GetSetting("nonexistent-key-xyz")).ToBeNull();
            return Verdict.Pass;
        });

        suite.Add("conduit/application/get-returns-same-application-for-chaining", _ =>
        {
            using var app = new Application();
            var result = app.Get("/", req => Response.Text("ok"));
            Expect(ReferenceEquals(app, result)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/application/before-returns-same-application-for-chaining", _ =>
        {
            using var app = new Application();
            var result = app.Before(req => null);
            Expect(ReferenceEquals(app, result)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/application/after-returns-same-application-for-chaining", _ =>
        {
            using var app = new Application();
            var result = app.After((req, resp) => resp);
            Expect(ReferenceEquals(app, result)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/application/not-found-returns-same-application-for-chaining", _ =>
        {
            using var app = new Application();
            var result = app.NotFound(req => Response.Text("not found", 404));
            Expect(ReferenceEquals(app, result)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/application/on-error-returns-same-application-for-chaining", _ =>
        {
            using var app = new Application();
            var result = app.OnError(req => Response.Text("error", 500));
            Expect(ReferenceEquals(app, result)).ToBeTrue();
            return Verdict.Pass;
        });

        // Disposing an Application must release each registered GCHandle exactly
        // once (Rust's CtxFree does it). The old Dispose freed them a second time,
        // which .NET does not detect: the slot went back to the handle table twice,
        // so the next two GCHandle.Alloc calls returned the *same* handle and a
        // trampoline could dispatch to the wrong delegate (the intermittent wrong
        // statuses and "Test host process crashed" this suite used to show).
        suite.Add("conduit/application/dispose-releases-each-handler-handle-exactly-once", _ =>
        {
            for (var i = 0; i < 8; i++)
            {
                using (var app = new Application())
                {
                    app.Get("/", req => Response.Text("ok"));
                }

                var a = System.Runtime.InteropServices.GCHandle.Alloc(new object());
                var b = System.Runtime.InteropServices.GCHandle.Alloc(new object());
                try
                {
                    Expect(System.Runtime.InteropServices.GCHandle.ToIntPtr(a))
                        .Not.ToBe(System.Runtime.InteropServices.GCHandle.ToIntPtr(b));
                }
                finally
                {
                    a.Free();
                    b.Free();
                }
            }

            return Verdict.Pass;
        });

        suite.Add("conduit/application/multiple-set-last-value-wins", _ =>
        {
            using var app = new Application();
            app.Set("key", "first");
            app.Set("key", "second");
            Expect(app.GetSetting("key")).ToBe("second");
            return Verdict.Pass;
        });

        suite.Add("conduit/application/get-setting-after-bind-throws", _ =>
        {
            var app = new Application();
            app.Get("/", req => Response.Text("ok"));
            using var server = app.Bind("127.0.0.1", 0);
            Expect(() => app.GetSetting("x")).ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });

        // ═══════════════════════════════════════════════════════════════════════
        // GROUP 3 — Server lifecycle tests
        // ═══════════════════════════════════════════════════════════════════════

        suite.Add("conduit/lifecycle/bind-returns-server-with-positive-port", _ =>
        {
            var app = new Application();
            app.Get("/", req => Response.Text("ok"));
            using var server = app.Bind("127.0.0.1", 0);
            Expect(server.LocalPort).ToBeGreaterThan(0);
            return Verdict.Pass;
        });

        suite.Add("conduit/lifecycle/is-running-true-after-serve-background", _ =>
        {
            var app = new Application();
            app.Get("/", req => Response.Text("ok"));
            using var server = app.Bind("127.0.0.1", 0);
            server.ServeBackground();
            Expect(server.IsRunning).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/lifecycle/dispose-stops-running-server", _ =>
        {
            Server srv;
            var app = new Application();
            app.Get("/", req => Response.Text("ok"));
            srv = app.Bind("127.0.0.1", 0);
            srv.ServeBackground();
            srv.Dispose();
            Expect(srv.IsRunning).ToBeFalse();
            return Verdict.Pass;
        });

        // ═══════════════════════════════════════════════════════════════════════
        // GROUP 4 — End-to-end HTTP tests
        // ═══════════════════════════════════════════════════════════════════════

        suite.Add("conduit/e2e/root-returns-html", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            Expect(body).ToContain("Hello from conduit-test");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/route-param-json-response-contains-id", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/api/42").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            using var doc = JsonDocument.Parse(body);
            Expect(doc.RootElement.GetProperty("id").GetString()).ToBe("42");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/post-echo-reflects-body", _ =>
        {
            var fx = GetFixture();
            var content = new StringContent(
                "{\"hello\":\"world\"}", Encoding.UTF8, "application/json");
            var resp = fx.Http.PostAsync("/api/echo", content).GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            Expect(body).ToContain("hello");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/query-param-round-trip", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/search?q=dotnet").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            using var doc = JsonDocument.Parse(body);
            Expect(doc.RootElement.GetProperty("query").GetString()).ToBe("dotnet");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/before-filter-maintenance-route-returns-503", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/maintenance").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.ServiceUnavailable);
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/before-filter-normal-route-passes-through", _ =>
        {
            // Before-filter only blocks /maintenance; all other routes should work.
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/after-hook-stamps-x-served-by-header", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/").GetAwaiter().GetResult();
            Expect(resp.Headers.TryGetValues("x-served-by", out var vals)).ToBeTrue();
            Expect(vals!.Contains("conduit-test/0.1.0")).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/after-hook-applies-to-all-routes", ctx =>
        {
            _ = ctx;
            // After-hook must run even on 404 responses.
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/nonexistent-path-abc").GetAwaiter().GetResult();
            Expect(resp.Headers.TryGetValues("x-served-by", out _)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/redirect-returns-302-with-location-header", _ =>
        {
            // Disable auto-redirect to observe the 3xx.
            var fx = GetFixture();
            var handler = new HttpClientHandler { AllowAutoRedirect = false };
            using var client = new HttpClient(handler) { BaseAddress = new Uri(fx.BaseUrl) };
            var resp = client.GetAsync("/redirect").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.Redirect);
            Expect(resp.Headers.Location).ToNotBeNull();
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/halt-exception-short-circuits-with-expected-status", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/halt-418").GetAwaiter().GetResult();
            Expect((int)resp.StatusCode).ToBe(418);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            Expect(body).ToContain("teapot");
            return Verdict.Pass;
        });

        // When a C# handler throws a non-Halt exception, the trampoline catches it,
        // logs server-side, and returns a generic 500 JSON response directly.
        // conduit-capi routes the raw error string as plain-text when a C handler
        // returns NULL + conduit_capi_report_error, bypassing the C# error handler
        // callback — so the trampoline handles exceptions internally instead.

        suite.Add("conduit/e2e/throwing-handler-returns-500-with-json-body", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/error-trigger").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.InternalServerError);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            using var doc = JsonDocument.Parse(body);
            Expect(doc.RootElement.GetProperty("error").GetString()).ToBe("internal server error");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/throwing-handler-body-does-not-leak-exception-details", _ =>
        {
            // Exception details must not reach the client — log server-side only.
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/error-trigger").GetAwaiter().GetResult();
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            Expect(body).Not.ToContain("InvalidOperationException");
            Expect(body).Not.ToContain("test error from handler");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/not-found-custom-handler-returns-404-with-json-body", _ =>
        {
            var fx = GetFixture();
            var resp = fx.Http.GetAsync("/path/that/does/not/exist").GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.NotFound);
            var body = resp.Content.ReadAsStringAsync().GetAwaiter().GetResult();
            using var doc = JsonDocument.Parse(body);
            Expect(doc.RootElement.GetProperty("error").GetString()).ToBe("not found");
            return Verdict.Pass;
        });

        suite.Add("conduit/e2e/echo-endpoint-unknown-content-type-normalised", _ =>
        {
            // Sending text/html (not in whitelist) — handler maps it to octet-stream.
            var fx = GetFixture();
            var content = new StringContent("data", Encoding.UTF8, "text/html");
            var resp = fx.Http.PostAsync("/api/echo", content).GetAwaiter().GetResult();
            Expect(resp.StatusCode).ToBe(HttpStatusCode.OK);
            var ct = resp.Content.Headers.ContentType?.MediaType ?? "";
            Expect(ct).Not.ToBe("text/html");
            return Verdict.Pass;
        });

        return suite;
    }
}

/// <summary>
/// Shared server and HttpClient for E2E tests.
/// The 30-second watchdog timer kills the process if any test hangs.
/// </summary>
public sealed class ServerFixture : IDisposable
{
    public readonly HttpClient Http;
    public readonly string     BaseUrl;

    private readonly Server _server;
    private readonly System.Threading.Timer _watchdog;

    public ServerFixture()
    {
        // ── Build the application ─────────────────────────────────────────────

        var app = new Application();
        app.Set("app_name", "conduit-test");
        app.Set("version",  "0.1.0");

        // Capture settings before Bind — the ConduitApp* is consumed by Bind().
        var appName = app.GetSetting("app_name") ?? "";
        var version = app.GetSetting("version")  ?? "";

        // After-hook: stamp every response with x-served-by.
        app.After((req, resp) =>
            resp.WithHeader("x-served-by", $"{appName}/{version}"));

        // Before-filter: block /maintenance with 503.
        app.Before(req =>
            req.Path == "/maintenance"
                ? Response.Text("Down for maintenance", 503)
                : null);

        // Routes.
        app.Get("/", req => Response.Html($"<h1>Hello from {appName}</h1>"));

        app.Get("/api/:id", req =>
        {
            var id = req.Param("id") ?? "unknown";
            var b  = JsonSerializer.Serialize(new { id });
            return Response.Json(b);
        });

        app.Post("/api/echo", req =>
        {
            var ct = req.ContentType;
            ct = ct.StartsWith("application/json")  ? "application/json"
               : ct.StartsWith("text/plain")         ? "text/plain; charset=utf-8"
               : "application/octet-stream";
            return Response.Respond(200, req.BodyString(), ("content-type", ct));
        });

        app.Get("/search", req =>
        {
            var q = req.Query("q") ?? "";
            var b = JsonSerializer.Serialize(new { query = q });
            return Response.Json(b);
        });

        app.Get("/redirect", req => Response.Redirect("/"));

        app.Get("/halt-418", req =>
            throw new HaltException(Response.Text("I'm a teapot", 418)));

        app.Get("/error-trigger", req =>
        {
            throw new InvalidOperationException("test error from handler");
        });

        // Custom not-found handler.
        app.NotFound(req =>
        {
            var b = JsonSerializer.Serialize(new { error = "not found", path = req.Path });
            return Response.Json(b, 404);
        });

        // Custom error handler — log server-side, never reflect raw error to client.
        app.OnError(req =>
        {
            Console.Error.WriteLine($"[test] handler error: {req.Error}");
            return Response.Json("{\"error\":\"internal server error\"}", 500);
        });

        // ── Bind and start ────────────────────────────────────────────────────

        _server = app.Bind("127.0.0.1", 0);
        _server.ServeBackground();

        BaseUrl = $"http://127.0.0.1:{_server.LocalPort}";
        Http    = new HttpClient { BaseAddress = new Uri(BaseUrl) };

        // Wait for conduit-capi's background accept loop to be live.
        //
        // `IsRunning` is set by the .NET side as soon as
        // conduit_server_serve_background returns, but the accept loop starts
        // on its own thread. Polling until IsRunning ensures test requests are
        // not sent before it is up.
        //
        // These suites used to fail intermittently (wrong HTTP statuses in
        // BeforeFilter, Post_EchoReflectsBody and similar, and occasionally a
        // crashed test host). That was not a cold-start cost: Application.
        // Dispose freed every GCHandle a second time after Rust's CtxFree had
        // freed it, so later registrations could share a handle slot and a
        // trampoline dispatched to another test's delegate (fixed; see
        // Dispose_ReleasesEachHandlerHandleExactlyOnce). The readiness wait
        // below only ensures the background server is accepting.
        var rdy = DateTime.UtcNow.AddSeconds(5);
        while (!_server.IsRunning && DateTime.UtcNow < rdy)
            System.Threading.Thread.Sleep(2);

        // ── Watchdog ──────────────────────────────────────────────────────────
        // If any E2E test hangs for 30 seconds, kill the process so CI doesn't
        // wait forever. The timer is disarmed in Dispose().
        _watchdog = new System.Threading.Timer(
            _ => { Console.Error.WriteLine("[watchdog] E2E tests timed out — aborting"); Environment.Exit(1); },
            null,
            TimeSpan.FromSeconds(30),
            System.Threading.Timeout.InfiniteTimeSpan);
    }

    public void Dispose()
    {
        _watchdog.Dispose(); // disarm before tearing down
        Http.Dispose();
        _server.Dispose();
    }
}
