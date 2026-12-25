# VER35bs — Bounded reported native line-data admission

Standalone pure-data delivery #22004 under #21300/#21303/#21158 preserves
this original strict same-count API alongside the separately named VER35bu
profile. This contract is limited to data admission. Historical runtime
measurements and wrapper execution are outside this delivery.

## Exact report and source data

`ver35_native_coverage_lines.decode_native_lines(payload, *, source)` accepts
exact immutable bytes only. The trusted fixed source role is the existing
summary receiver's SF:/input/definition-driver.rs; callers cannot substitute
a path, parser, profile, threshold, receipt or backend. No host service or
native parser is acquired. The reviewed summary receiver is prerequisite
#22003, actually merged through PR#22016 at main commit
b57a79238579e91c2473c3f3fc2d9c995d038410. The fresh delivery preflight verifies
both production summary and self-contained summary tests byte-for-byte against
the reviewed local prerequisite before copying this receiver. Recheck the full
closure on the actual delivery head; no local composition is presumed main.

Bound original report bytes to1..256KiB before splitting. Require10..4105
LF-separated fields: three fixed prefix records,1..4096 DA rows and six fixed
trailing fields, including the final empty field. Remove only the DA block;
join the retained prefix/suffix with LF and admit that normalized summary
through the unchanged VER35bl receiver against the original source bytes.
Preserve its exact framing, canonical uint32 counts, zero-branch profile,
positive denominators, source UTF8/NUL/64KiB bounds and raw source identity.
LF remains capped by physical source lines as a narrow admission restriction,
not a universal LLVM invariant. Do not parse Rust or normalize source bytes.

Each DA row matches `DA:<line>,<count>` with no extra fields. Line is canonical
positive decimal, at most10digits, strictly increasing and within admitted
physical source lines. Count is canonical unsigned decimal (zero or nonzero
leading digit), at most20digits and at most2**64-1. Reject duplicate/out-of-
order/out-of-range lines, unsupported tokens, unknown records and extra files.
This original strict profile requires DA row count equal LF and positive DA
count equal LH. Preserve every refusal; unmapped source lines have no inferred
meaning. A fabricated perfectly consistent report still grants no authority.

## Immutable result and honest scope

Return frozen original report bytes, the typed admitted summary and ordered
immutable `(line,count)` tuples. Descriptions distinguish report and normalized
summary identities, retain source identity, report mapped/hit counts and list
only bounded uncovered mapped line IDs. Preserve data-only, unauthenticated,
unbound instrumented/production coverage and unevaluated capability/eligibility
states. No instruction, mapping, source semantics, runtime, complete effects,
compiler/tool authentication or package qualification follows.

## Controls and delivery constraints

Preserve reviewed production bytes and existing format/type/source/uint64/
count/immutability/privacy controls. For CI-S16/#21985 replace imported-function,
global-limit and process-module replacement with direct byte fixtures, exact
refusals and closed-argument/fresh-description controls. Exercise actual4096
rows and+1 in both entries with otherwise valid sources/reports. At the actual
256KiB outer cap a deliberately malformed input passes byte admission then
fails framing; +1 must fail byte admission. Do not label that first case full
acceptance: row/token/source bounds keep complete valid reports below the
outer transport cap. Never lower a production limit or add a test parser knob.
Unit checks do not demonstrate runtime denial of ambient services.

Run focused coverage, full related composed-stack tests, registry/docs/lessons/
Ruff and independent exact-head review. Source/segment prerequisites #21986/
#21990 and summary#22016 have actually merged. Scheduling lives in #21158;
this thin delivery uses the freed summary slot while passive ELF#22015 remains
independent. Preserve the reviewed parser/tests/registry/root feature shards;
only current dependency/owned-checkout delivery wording changes. The dedicated
PR checkout is archived and removed only after verified actual merge and native
required gates; never remove a borrowed/shared checkout. No native execution,
registry, key/account/enrollment/F13 action or qualification. See VER35bu and
#22003/#22004.
