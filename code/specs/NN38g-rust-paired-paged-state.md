# NN38g — Paired Rust paged state

`PairedPagedState<B: Backing>` publishes the router and one expert in a
single sparse training step. The immutable profile carries training and
dataset identities, a nonzero expert count, and an independent width for
each role. Page zero contains the router. Pages one through the expert
count contain experts. There are at most 256 pages in total. Both widths
are positive and at most 65,536 binary64 words per vector.

## Update and recovery

Create the store by initializing each page's weight and optimizer vectors.
To update, submit a sequence and fingerprint scoped to the bound profile.
A new request is exactly the current cursor plus one. Read and verify the
previous router and call the selector on its immutable weights. The
selector chooses an expert page by its positive index. Then lend the
router's mutable candidate vectors to the router callback and stage them
at the next revision. Release its working buffers before reading the
chosen expert. Lend that expert's mutable candidate vectors to the expert
callback and stage them at its next revision. The two callbacks receive
the selected expert index. All other expert records carry forward from
the previous manifest.

Before publication, the old manifest remains authoritative. Check each
candidate's numeric values and both backing stage results. Publish the
whole next manifest once after both pages succeed. Callback and stage
failures leave any staged bytes in their inactive banks. A new attempt
must stage both pages afresh. The caller owns any external effects of its
callbacks.

Publication refusal permits retry against the previous manifest.
Uncertain publication requires a new backing session and authoritative
open. An exact duplicate returns the committed expert and an already
committed outcome before callbacks or page I/O. Older requests, gaps and
mismatched fingerprints refuse before callbacks or page I/O. The backing
supplies exclusive access and settles publication durability as in NN38a.
One encoded page and its two decoded vectors constitute a working page.

## V3 manifest

All integer fields are little-endian. The header contains the following
fields in order.

| Field | Width in bytes |
| --- | ---: |
| NN38a manifest magic `NVSTATE1` | 8 |
| Version 3 | 2 |
| Expert count | 2 |
| Router width | 4 |
| Expert width | 4 |
| Cursor | 8 |
| Training identity | 32 |
| Dataset identity | 32 |
| Last selected expert page | 2 |
| Last request fingerprint | 32 |

The 126-byte header is followed by one 72-byte NN38a page record per
page in ascending order. Each record carries the revision, weights digest
and full page digest. The 32-byte SHA-256 digest of the header and records
comes last. At cursor zero the last page is 65,535 and the fingerprint
is zero. At positive cursors the last page is in the expert range and
its revision is positive. The router revision equals the cursor. The
checked sum of expert revisions independently equals the cursor.

The NN38a page tag, version, index, role-derived width, revision, binary64
payload and per-page two-bank parity continue to apply. Each store opens
through its matching manifest version. NN38a V1 applies one selected-page
update. NN38b V2 applies an ascending full-roster update.
