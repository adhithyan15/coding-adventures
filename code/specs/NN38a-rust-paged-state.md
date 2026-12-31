# NN38a — Bounded Rust paged training state V1

A routed model can hold its finite binary64 weights and auxiliary optimizer
state in fixed-width pages. The host selects the page, computes the update,
and determines the next training request. The store validates and publishes
the result through a caller-injected backing. Each commit replaces one page and
advances one global cursor.

## Caller and memory contract

The profile declares a page count from 1 through 256, a uniform page width
from 1 through 65,536 values, a 32-byte training-contract identifier, and a
32-byte ordered dataset identifier. Two equal-width vectors store weights and
optimizer state. The training-contract identifier binds the graph, parameter
layout, optimizer and its hyperparameters, sample ordering rule and any random
stream rules. These identifiers come from the caller and must agree on reopen.
The request fingerprint is a caller-supplied 32-byte identity for the exact
inputs to that update, including data selection and randomness where
applicable. Sequence numbers start at one. An update identifies its sequence,
page, and fingerprint.

Create streams initialized pages one at a time. Open reads only the manifest.
A weights-only read selects a page, verifies its file extent and weights
prefix, and exposes a temporary validated slice through a callback. An update
reads and validates the complete selected page before calling a host function
on private weights and optimizer slices. It validates finite candidate values
before staging anything. A duplicate of the latest request succeeds without
opening a page or invoking the callback. A different request at that sequence,
older requests, and gaps fail, also without opening a page. Callbacks should
compute only their intended changes to the slices. Their outside effects are
governed by the caller.

The store's numeric working set is at most one encoded page and two decoded
vectors: 2,097,176 bytes for an update or initialization and 1,048,600 bytes
for a weights-only read, plus bounded manifest metadata and fixed-size codec
work. The bounds describe buffer payloads. They exclude the host's callback
state, process overhead, and the operating system's page cache. No model-sized
mmap or resident tensor is required.

## Binary records

Integers and IEEE 754 values are little-endian. A page has a 24-byte header
with magic `NVPAGE01`, version `u16` (1), page index `u16`, width `u32`,
and per-page revision `u64`. The body is the weights followed by optimizer
state. The weights prefix includes the header. Finite float bits, including
signed zero and subnormals, round-trip exactly. The reader validates full
stored length even on a prefix-only read.

The manifest has magic `NVSTATE1`, version `u16` (1), count `u16`,
width `u32`, global cursor `u64`, both 32-byte profile identifiers in
training/data order, the last request's page `u16`, and its 32-byte fingerprint.
An empty cursor uses the page sentinel 65,535 and a zero fingerprint.
Each page has a record with its revision `u64`, SHA-256 of its weights prefix,
and SHA-256 of its full page, in ascending page index. The manifest ends with
SHA-256 of all prior manifest bytes. Its maximum extent is 18,586 bytes.
The exact length, ordered table, known version, last request fields,
checked sum of page revisions equal to the cursor, and the profile cap are
checked on load. Digests detect integrity errors in a caller-controlled
store; the file store trusts its private directory and cooperating lock users.

## Backing publication and retry

The backing holds one exclusive store session. It reads the complete manifest
into a bounded buffer or reports absence, reads an exact page prefix given
the required full length, stages a complete inactive page revision, and
publishes the manifest. A page revision uses one of two banks for its page
index. Initial revision is zero. Staging writes only the inactive bank, so a
refused or interrupted stage cannot overwrite the active page. A retry can
overwrite an orphan in the same inactive bank. This bounds persistent file
count by two per page plus the manifest, pending manifest and lock.

A publication result is committed, positively refused before replacement, or
unresolved. After refusal the current manifest and request remain eligible for
retry. After an unresolved result the handle refuses further page operations
until the caller drops it and reopens. On reopen the authoritative manifest
determines whether to run the request or acknowledge it already committed.
The backing must settle outstanding work before completing reopen. A success
must mean that the new manifest and referenced page are committed. Reopening
or retrying never guesses from side files.

## Application-provided backing

The portable library takes a `Backing` argument and does not acquire a host
filesystem handle. The application assembles the provider and grants it
access to its own records. A memory provider can use the same byte format
and publication contract.

A Unix application can provide local file storage by holding an exclusive
OS file lock for the session, synchronizing the staged page and directory,
then writing and synchronizing a temporary manifest before same-directory
rename. It synchronizes the directory again before acknowledging success.
A rename or subsequent synchronization error is unresolved. Upon reopen
the application acquires a fresh lock and synchronizes the directory before
reading the authoritative manifest. This host adapter requires a private
directory and local filesystem with those guarantees. It is assembled
outside the portable library.

This version handles selected-page state for routed models and independent
tiles. A transaction that publishes a whole dense step across many pages or
coordinates concurrent ranks requires a wider commit contract.
