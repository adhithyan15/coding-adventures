/**
 * app.ts — the conduit-hello route table, free of host services.
 *
 * `buildHelloApp` assembles the Express-style application (routes,
 * before/after filters, halt, redirect, not-found and error handlers).
 * The only side effect the app has — the access-log line written by the
 * after-filter — goes through the injected `writeLine`, so tests pass a
 * recorder and `hello.ts` (the application boundary) passes a function
 * that writes to stdout.
 */

import {
  Application,
  html,
  json,
  halt,
  redirect,
} from "../../../packages/typescript/conduit/src/index.js";

/** Narrow output port: write one line of text (no trailing newline). */
export type LineWriter = (line: string) => void;

export function buildHelloApp(writeLine: LineWriter): Application {
  const app = new Application();

  // Store a setting — accessible anywhere that has the app reference.
  app.set("appName", "Conduit Hello");
  app.set("version", "0.1.0");

  // ── Before filter: maintenance mode ───────────────────────────────────────────
  //
  // Runs before every route lookup.  If the path is "/down" we halt immediately
  // with 503 so the route handler is never reached.
  app.before((req) => {
    if (req.path === "/down") halt(503, "Under maintenance");
  });

  // ── After filter: access log ───────────────────────────────────────────────────
  //
  // Runs after every successful route handler.  Cannot modify the response yet,
  // but is ideal for logging and metrics.
  app.after((req) => {
    writeLine(`[after] ${req.method} ${req.path}`);
  });

  // ── Routes ────────────────────────────────────────────────────────────────────

  // Root — plain HTML greeting.
  app.get("/", () =>
    html("<h1>Hello from Conduit!</h1><p>Try <a href='/hello/Adhithya'>/hello/Adhithya</a></p>"),
  );

  // Named capture — extracts :name from the URL path.
  app.get("/hello/:name", (req) =>
    json({
      message: `Hello ${req.params["name"] ?? "world"}!`,
      app: app.getSetting("appName"),
    }),
  );

  // JSON body echo — parse the request body as JSON and send it back.
  app.post("/echo", (req) => {
    const body = req.json<Record<string, unknown>>();
    return json(body);
  });

  // Redirect — 301 Moved Permanently to /.
  app.get("/redirect", () => redirect("/", 301));

  // Halt — immediately return 403 Forbidden.
  app.get("/halt", () => halt(403, "Forbidden — this route always halts"));

  // /down — the before filter intercepts this before it reaches here.
  // This handler is unreachable when the maintenance filter is active.
  app.get("/down", () => html("Maintenance mode is off — we're up!"));

  // Error trigger — throws an unhandled exception to exercise the error handler.
  app.get("/error", (_req) => {
    throw new Error("Intentional error for demo purposes");
  });

  // ── Custom not-found handler ──────────────────────────────────────────────────
  //
  // Called when no route pattern matches the incoming request.
  // Returns 404 with a friendly HTML page.
  app.notFound((req) =>
    html(
      `<h1>404 Not Found</h1><p>No route matches <code>${req.path}</code></p>`,
      404,
    ),
  );

  // ── Custom error handler ──────────────────────────────────────────────────────
  //
  // Called when a route handler throws an exception that is not a HaltError.
  // Returns 500 with a JSON body containing the error message.
  app.onError((_req, msg) =>
    json({ error: "Internal Server Error", detail: msg }, 500),
  );

  // ── Server ────────────────────────────────────────────────────────────────────

  return app;
}
