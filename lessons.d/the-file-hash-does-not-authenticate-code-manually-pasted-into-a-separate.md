---
category: Security boundaries
---

# The file hash does not authenticate code manually pasted into a separate execution cell

A Board VM capture caller existed as a file with a reviewed SHA-256 digest. I
checked that file, then manually pasted its source into a separate V8 execution
cell. The subject command ran and its actual tool return was stored. The
persistence helper then stopped at a verifier-pin check. Later read-only
checks found that the pinned verifier path and file digest matched the grant.
The evaluator received a separate input whose exact bytes and submitted helper
argv had not been recorded, so the reason for the pin failure remains unknown.
The file digest identifies the file. It does not prove which bytes the evaluator
received.

For a bounded execution that depends on reviewed source, load the approved
source bytes programmatically. A small, bounded loader should read the current
controller, lease, and caller from their pinned paths, validate their hashes,
and return only the selected paths, hashes, run arguments, and caller source.
Keep large authority documents parsed by the trusted loader. Do not parse and
reserialize a large numeric document in JavaScript, where integers can lose
precision.

Use this process with a harmless control whose arguments and returns contain
no credentials or private data, because exact argv and tool output can retain
sensitive material. In the execution cell, store the loader's exact tool-return
object before examining any field. Verify the returned caller bytes against
the granted source digest. Preserve those bytes and invocation metadata, then
evaluate those same bytes. If the runtime requires a mechanical change, such as
removing one module `export` token, declare that single transform, apply it
once, and record both the original and transformed source identities. Do not copy source
text or retype its hash into the execution cell.

Before each bounded tool call, store the exact command, argv, and options. As
soon as the tool returns, store that exact return object before reading its
status or output. Persist the actual serialized return with exclusive creation,
fsync, and readback comparison against those same bytes. Keep the source,
arguments, receipts, and resource snapshots together so a failed pin can be
diagnosed from what was actually submitted.

If source bytes, arguments, pins, or readback disagree, stop and preserve the
original tool returns. A later control needs a fresh run identity and
authorization. Its success cannot authenticate or promote the earlier attempt.
