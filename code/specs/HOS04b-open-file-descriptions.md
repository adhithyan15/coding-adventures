# HOS04b — Open file descriptions

## Purpose and boundary

This contract models the relationship between process-local file descriptor
slots and shared open file descriptions. It is a deterministic in-memory
component. It does not read file contents, resolve paths, enforce access flags,
perform syscalls, create or schedule processes, or model `exec`, pipes, or a
filesystem.

An `objectId` is an opaque identity for an underlying object, such as an inode.
Opening the same `objectId` twice creates two independent descriptions. A
description owns its byte offset. `dup` and `dup2` add another descriptor
binding to an existing description, so all aliases observe the same offset.
`table.clone` copies one descriptor mapping to a new owner key while retaining
the same descriptions. It models descriptor-table inheritance only; it does
not create a process or alter process lifecycle state.

HOS00's `DescriptorTable` intentionally has one offset per slot and remains
unchanged. HOS04b is a separate reusable component contract. Existing D15
filesystem packages already have open-file-table implementations; this corpus
provides a common behavioral boundary for those components and later
compositions.

## Numeric and JSON domains

The normalized JSON boundary is the HOS03 finite-JSON boundary: depth at most
64, at most 100,000 nodes, and at most 1,000,000 UTF-16 code units in each
string or object key. Inputs, results, snapshots, and the complete candidate
snapshot are checked. A transition whose result or candidate snapshot exceeds
the boundary fails before commit with `E_LIMIT_EXCEEDED`.

Configuration fields, owner PIDs, object IDs, descriptor numbers, description
IDs, offsets, byte counts, reference counts, and operation counts are exact
integers in `0..=9,007,199,254,740,991`; PIDs and allocated description IDs
start at 1. Booleans and numeric strings are not integers. For integer fields,
JSON tokens such as `1`, `1.0`, and `1e0` denote the same value when the exact
mathematical value is integral and in range. Adapters must preserve enough
token precision to reject fractional values that would round to an integer in
binary64. No numeric value is rounded before an integer field is validated.

An `objectId` is a safe nonnegative integer. A descriptor number is a safe
nonnegative integer; an existing table only has numbers in
`0..maxDescriptorsPerTable`. `advance.bytes` may be zero. The new offset must
remain within the safe-integer range or the operation returns
`E_OFFSET_OVERFLOW` without mutation.

## Configuration and state

Construction requires exactly these fields:

```json
{
  "maxTables": 4,
  "maxDescriptorsPerTable": 8,
  "maxOpenDescriptions": 8
}
```

`maxTables` is 1 through 32. `maxDescriptorsPerTable` and
`maxOpenDescriptions` are each 1 through 64. Invalid, missing, additional, or
wrongly typed configuration fields fail construction with
`E_INVALID_CONFIG`.

Initial state has no tables or descriptions, `nextDescriptionId = 1`, and an
empty successful-operation history. Descriptor numbers are process-local and
start at zero; this component does not reserve standard streams. Each table
owner PID is an opaque positive safe integer. A PID may be introduced only by
`table.create` or `table.clone`; there is no implicit table creation.

Opening allocates the lowest free descriptor number in that owner's table and
the current `nextDescriptionId`. Open-description IDs increase by one after
each successful `open`, are never reused after close, and are independent of
`objectId`. Successful history is limited to 10,000 operations. That bound
makes description-ID exhaustion unreachable from a valid initial state; no
exhaustion error is exposed.

The canonical snapshot has exactly these fields:

```json
{
  "version": 1,
  "config": {
    "maxTables": 4,
    "maxDescriptorsPerTable": 8,
    "maxOpenDescriptions": 8
  },
  "nextDescriptionId": 1,
  "tables": [],
  "descriptions": [],
  "history": []
}
```

Tables are sorted by ascending PID. Each table is
`{"pid": positiveSafeInteger, "bindings": [...]}`; bindings are sorted by
ascending descriptor number and have exactly `{"fd": integer,
"descriptionId": integer}`. Descriptions are sorted by ascending ID and have
exactly `{"descriptionId": integer, "objectId": integer, "offset": integer,
"refCount": positiveInteger}`. `refCount` equals the number of bindings to
that description across every table. Every binding names one description,
every listed description has at least one binding, and no pair of owner PID and
descriptor number is repeated. `nextDescriptionId` equals one plus the number
of successful `open` operations in history.

## Operations

Requests are plain JSON objects with exactly the fields shown. Additional,
missing, malformed, boolean-as-integer, fractional, or out-of-domain fields
return `E_INVALID_REQUEST`.

```json
{"kind":"table.create","pid":7}
{"kind":"table.clone","parentPid":7,"childPid":8}
{"kind":"open","pid":7,"objectId":42}
{"kind":"advance","pid":7,"fd":0,"bytes":4}
{"kind":"dup","pid":7,"oldFd":0}
{"kind":"dup2","pid":7,"oldFd":0,"newFd":1}
{"kind":"close","pid":7,"fd":0}
```

`table.create` adds an empty table. A repeated PID returns
`E_TABLE_EXISTS`; if a new table would exceed `maxTables`, it returns
`E_TABLE_LIMIT`.

`table.clone` requires an existing parent table, a child PID without a table,
and remaining table capacity, in that order. It copies all descriptor-number
bindings to the child. Each copied binding adds one reference to its existing
description. The result is
`{"parentPid":pid,"childPid":pid,"copiedDescriptors":count}`. Cloning an
empty table is valid.

`open` requires an existing table. It allocates the lowest free descriptor
first; if no descriptor slot remains it returns `E_DESCRIPTOR_LIMIT`. It then
checks `maxOpenDescriptions`, returning `E_DESCRIPTION_LIMIT` if full. A
successful open creates a new description with offset zero even if another
description already has the same `objectId`. Its result is
`{"pid":pid,"fd":fd,"descriptionId":descriptionId,
"objectId":objectId,"offset":0}`.

`advance` represents the byte count of a successful operation performed by a
caller; it does not read or write file data. It checks table existence, then
descriptor existence, then offset overflow. It returns
`{"pid":pid,"fd":fd,"descriptionId":id,"previousOffset":old,
"bytes":count,"nextOffset":new}` and updates the one shared description.

`dup` checks the table, then the source descriptor, then availability of the
lowest free descriptor slot. It binds that slot to the same description and
increments its reference count. It returns
`{"pid":pid,"oldFd":fd,"newFd":fd,"descriptionId":id}`.

`dup2` checks the table and source descriptor before checking that `newFd` is
less than `maxDescriptorsPerTable`; an out-of-range target returns
`E_FD_RANGE`. If `oldFd == newFd`, it succeeds without changing the mapping
or reference count. Otherwise it replaces the target binding, if present, with
the source description. Replacing a target drops its previous description
reference and removes that description if it was the last one. The successful
result has `pid`, `oldFd`, `newFd`, `descriptionId`, `replaced`, and
`releasedDescriptionId`; the last field is null unless replacement removed
the prior description entirely. `replaced` is true exactly when the source
and target numbers differ and the target had a binding before the operation;
otherwise it is false. Replacing a target that already aliases the source is
valid and leaves the final reference count unchanged.

`close` checks the table, then the descriptor. It removes the binding and
decrements its description's reference count. A description is removed when
the count reaches zero; its ID is not reused. The result has `pid`, `fd`,
`descriptionId`, `remainingReferences`, and `descriptionClosed`.

For every operation, shape and numeric validation precede semantic checks.
Missing owner tables return `E_TABLE_UNKNOWN`; missing source or close/advance
descriptors return `E_FD_UNKNOWN`. `table.clone` checks parent existence,
child-PID absence, then table capacity. `table.create` checks duplicate PID
before capacity. `open` checks descriptor capacity before description
capacity. `dup` checks its source before descriptor capacity. `dup2` checks its
source before target range. `advance` checks its descriptor before offset
overflow. Any candidate result, history, or complete snapshot beyond the
configured structural limits returns `E_LIMIT_EXCEEDED` before commit.

Failures return `{"error":"CODE","unchanged":true}`. They change neither
the tables, descriptions, allocator, nor successful history. Successful
operations append the normalized request to history, including successful
no-ops such as self-`dup2`; rejected operations are not recorded.

## Snapshot and restore

Restore accepts only version 1 with the exact snapshot fields and canonical
ordering. It validates structural JSON bounds, field types, numeric domains,
configuration, binding uniqueness, reference counts, description reachability,
and allocator consistency. It then replays successful history from the empty
initial state and requires the reproduced snapshot to match exactly. It rejects
malformed or impossible input with `E_INVALID_SNAPSHOT`; it never repairs or
normalizes an inconsistent reference count. Snapshot and returned values are
detached copies. A restored component continues with the same results and
snapshot as uninterrupted execution.

The first shared vectors are defined in
`code/specs/fixtures/open-file-description-v1/descriptors.json`. Each case
contains an operation sequence, one expected result for every operation,
optional one-based restore-prefix lengths, and a final snapshot. At each
restore prefix, an adapter snapshots the actual replay state, restores that
snapshot, and replays the remaining suffix, comparing each result and final
snapshot to uninterrupted execution. An error result's `unchanged` assertion
compares the entire snapshot immediately before and after that operation.
Invalid configurations and snapshots are checked before any usable state is
exposed.

## Explicit limits

This is descriptor/OFD data semantics, not a POSIX compatibility claim. It
does not model pathname resolution, file bytes, access modes, append behavior,
seek origins, close-on-exec, descriptor passing, process creation, process
exit, syscall error numbers, concurrency, or kernel-global descriptor policy.
HOS00's shell and independent per-slot offset model remain unchanged; D15's
filesystem APIs remain separate implementations.
