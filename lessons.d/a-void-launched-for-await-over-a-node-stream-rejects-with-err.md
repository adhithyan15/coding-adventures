---
category: TypeScript / JavaScript
---

# A void-launched for-await over a Node stream rejects with ERR_STREAM_PREMATURE_CLOSE when teardown destroys the stream

forme-plugin-host launched its plugin-stderr reader as `void this.readStderr(...)`, a `for await` over `child.stderr`. When a consumer abandoned a stream early, the host disposed the session and destroyed stderr while the plugin's pipe was still open. Node rejects a `for await` over a destroyed-before-end Readable with `ERR_STREAM_PREMATURE_CLOSE`, and since nothing awaited the detached promise it became an unhandled rejection. It showed up only on the Windows CI runner, where pipes close later, and Vitest failed the run with "Unhandled error" even though all 144 tests passed.

Fix: wrap the loop in try/catch, swallow ERR_STREAM_PREMATURE_CLOSE only while the owner is disposing/disposed, and route anything else to the fatal path.

Do differently: every `void asyncFn()` that iterates a stream you also destroy needs its own catch. Prove it with a deterministic test (keep the stream open with a PassThrough, destroy it, listen for `unhandledRejection`) rather than relying on platform timing, and confirm the test fails without the fix.
