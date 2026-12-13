---
category: Repo policy / workflow reminders
---

# Verify the returned blob OID before publishing byte-sensitive GitHub content

While preparing a spec-only CI change, I passed a byte-approved document through
GitHub's tree `content` field. The returned blob was one trailing newline
shorter than the reviewed postimage: expected blob `b8203537…`, returned blob
`f9ee8351…`. Fetching that returned blob showed the exact EOF-only difference.
The resulting unreferenced tree `966b9650…` was preserved as a nonqualifying
artifact; no branch or commit pointed to it.

For this change, I switched to `create_blob` with the exact base64-encoded
postimage, checked the returned blob OID, then checked the complete root tree
OID before creating a commit or ref. This documents the behavior observed in
that text-field call only; it is not a claim that every GitHub connector or
text field rewrites trailing newlines.

Do differently: for byte-sensitive Git content, use an exact-byte payload,
verify the returned blob and expected tree identities, and only then publish a
commit or branch. Keep failed, unreferenced object results separate from the
accepted source record.
