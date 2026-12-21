/**
 * hello.ts — conduit-hello: full Express-style demo built on Conduit.
 *
 * Exercises every feature of the WEB05 TypeScript DSL:
 *
 *   GET  /                  → HTML greeting
 *   GET  /hello/:name       → JSON with captured name
 *   POST /echo              → echoes JSON body
 *   GET  /redirect          → 301 to /
 *   GET  /halt              → 403 via halt()
 *   GET  /down              → 503 via before filter (maintenance mode)
 *   GET  /error             → triggers custom error handler (500)
 *   GET  /missing           → custom not-found handler (404)
 *
 * Run:
 *   npx tsx hello.ts
 *   # or after compiling:
 *   node dist/hello.js
 *
 * Then:
 *   curl http://localhost:3000/
 *   curl http://localhost:3000/hello/Adhithya
 *   curl -X POST http://localhost:3000/echo -H 'Content-Type: application/json' -d '{"ping":"pong"}'
 *   curl -L http://localhost:3000/redirect
 *   curl http://localhost:3000/halt
 *   curl http://localhost:3000/down
 *   curl http://localhost:3000/error
 *   curl http://localhost:3000/missing
 */

// Adjust the path to match the local monorepo layout.
// In production this would be: import { ... } from "coding-adventures-conduit";
import { Server } from "../../../packages/typescript/conduit/src/index.js";
import { buildHelloApp } from "./app.js";

// ── Application setup ─────────────────────────────────────────────────────────

// Application boundary: the only place stdout is touched.
const app = buildHelloApp((line) => process.stdout.write(`${line}\n`));

const HOST = "127.0.0.1";
const PORT = 3000;

const server = new Server(app, { host: HOST, port: PORT });

console.log(`${String(app.getSetting("appName"))} v${String(app.getSetting("version"))}`);
console.log(`Listening on http://${HOST}:${PORT}`);
console.log("");
console.log("Routes:");
console.log("  GET  /                 → HTML greeting");
console.log("  GET  /hello/:name      → JSON with captured name");
console.log("  POST /echo             → echo JSON body");
console.log("  GET  /redirect         → 301 to /");
console.log("  GET  /halt             → 403 Forbidden");
console.log("  GET  /down             → 503 (before filter)");
console.log("  GET  /error            → 500 via custom error handler");
console.log("  GET  /missing          → 404 via custom not-found handler");
console.log("");
console.log("Press Ctrl-C to stop.");

// ── Signal handling ───────────────────────────────────────────────────────────
//
// On SIGINT (Ctrl-C) or SIGTERM (Docker / k8s), call server.stop() which
// signals the Rust background thread to shut down.  The event loop drains
// naturally once all TsFns are released.
process.on("SIGINT", () => {
  console.log("\nShutting down...");
  server.stop();
  process.exit(0);
});
process.on("SIGTERM", () => {
  server.stop();
  process.exit(0);
});

server.serve();
