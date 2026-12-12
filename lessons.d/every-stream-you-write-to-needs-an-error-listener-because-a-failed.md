---
category: TypeScript / JavaScript
---

# Every stream you write to needs an error listener, because a failed write also emits an error event

**What went wrong.** `forme-plugin-host`'s `RpcPeer` wrote frames to the
plugin's stdin and awaited the write callback, but never listened for
'error' on that stream. When the plugin exited with a frame in flight, Node
reported `EPIPE` to the callback (handled) *and* as an 'error' event
(unhandled), so Vitest failed the whole run with "write EPIPE" on macOS CI.
The existing unit test hid the gap by attaching `on("error", () => {})` to
its own fake stream.

**Fix.** The component that owns the stream attaches the listener when it
takes the stream, and routes the error into its fail-closed path.

**Do differently.** Whenever code accepts a `Writable` (or `Readable`),
attach an 'error' listener in the same place, not in callers or tests. A
test double should not add the listener for the code under test: leave it
off so a missing listener fails the test.
