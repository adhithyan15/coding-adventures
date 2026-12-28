# lz77 weakness report

The weakness classes (CWE) of [registry v2](../../../specs/data/weakness-registry-v2.json),
all 29, as they apply to `@coding-adventures/lz77`. It follows
[KILN22 section 10.5](../../../specs/KILN22-leaf-package-pilot.md).

## How to read it

Status words follow VER15a:

- **excluded**: cannot happen, and something mechanical checks that;
- **discharged**: every item of the registry's `required_evidence` is supplied;
- **open**: anything else.

"Tested" is evidence, not discharge. **Exempted** (P9) is an explicit exemption
on an open row, ending when issue #22588 delivers proof tooling. It is never
reported as passed. No row here is **discharged**: lz77 has no proofs, and the
registry's corpus items are not yet mapped to these tests.

**The capability and CWE analyzer has not been run on lz77.** The `audit`
action of KILN22 section 3.5 does not exist yet. So every row whose exclusion
depends on the analyzer is **open**, however plainly the source shows it.

## Where the evidence is

| Action | File | What it does |
|---|---|---|
| `unit` | `tests/*.test.ts` (hardening, hostile headers, round trips) | cases by hand |
| `unit` | `tests/warrant_examples.test.ts` | the Warrant file's examples, hand-written |
| `property` | `tests/property.test.ts` | the Warrant file's claims and CWE properties, 1,000 cases each |
| `fuzz` | `tests/fuzz.test.ts` | three campaigns of 20,000 mutations, then injected refusals |
| `bounds` | `tests/bounds.test.ts` | counted work and allocations, with failing collaborators |

A test's name starts with the class it emulates. The Warrant tests are the
exception: their names are fixed by the Warrant file. A fuzz target's name
starts `fuzz target `, then the class. Kiln's judge holds each property to
1,000 cases and each target to 20,000 iterations and 1,000 accepted inputs, and
requires every code of the Warrant file, from records the tests print. The
gate also refuses fewer property tests or fuzz targets than at base, removing
either action, and removing this package's Kiln marker. It refuses a property
test name or fuzz target that turns up in another action, or a target that
loses its prefix, even when the counts are unchanged
(CWE-693; KILN22 slice 4b). It does not see a test moved and renamed at once.
It cannot tell a false record from a true one, so
the floors are advisory, not a trust boundary, until base-built `pbt` and
`fuzz` engines emit the records (tracked follow-up "engine-emitted evidence
records", KILN22 section 11).

## Classes that apply

| Class | Status | Evidence | What is left |
|---|---|---|---|
| CWE-409 decompression bomb | open, tested, exempted | property, fuzz, bounds, unit | a caller may raise the budget; memory is still linear in it |
| CWE-400 resource exhaustion | open, tested, exempted | property, fuzz, bounds, unit | the counters see only work that calls them |
| CWE-190 integer overflow | open, tested, exempted | property, bounds, unit | none known; no real stream that large is built |
| CWE-704 incorrect conversion (and CWE-681) | open, tested, exempted | property, fuzz, bounds, unit | hostile objects from a JavaScript caller beyond those tried |
| CWE-20 improper input validation | open | property, fuzz, bounds, unit | the registry's corpus items are not mapped; well-formed data's meaning is the caller's |
| CWE-843 type confusion | open | property, fuzz, bounds, unit | as CWE-704 |
| CWE-502 deserialization | open | property, unit | no decoder proof |
| CWE-674 uncontrolled recursion | open | bounds decodes 200,000 tokens | the source has no recursion; only the analyzer can keep it so, and it does not see mutual recursion |
| CWE-407 algorithmic complexity | open | property, bounds, unit | `encode` is a search; callers choose its parameters |
| CWE-787 out-of-bounds write (logic) | open | property, fuzz, bounds, unit | engine defects; memory exclusion needs the analyzer |
| CWE-125 out-of-bounds read (logic) | open | property against a reference decoder, unit | engine defects; as above |
| CWE-416 use after free (detached buffer) | open | property, fuzz, bounds, unit | a garbage-collected runtime; needs the analyzer to confirm no FFI |
| CWE-1321 prototype pollution | open | none here beyond CWE-502's shape check | nothing writes a computed key; needs the analyzer rule |
| CWE-208 timing discrepancy | excluded (`no_secret_inputs`) | not tested | **compressed length and encode time depend on content**: see the README |

Lane threats that are not registry classes, tested: CWE-835 (a loop bound that
is not a number; unit and property), CWE-209 (an error message carries no input;
unit and property) and CWE-755 (every error code is reachable and handled;
fuzz).

## Classes that do not apply

No test emulates these, because lz77 has nothing for the attack to act on. Each
stays **open** until the analyzer checks the stated fact.

| Class | Why it does not apply |
|---|---|
| CWE-415 double free, CWE-476 null dereference | no manual memory and no FFI; a `null` argument is a CWE-843 case and is tested |
| CWE-78 OS command injection | no process is started |
| CWE-89 SQL injection | no database |
| CWE-22 path traversal | no file or path is used |
| CWE-79 cross-site scripting | no markup or page is produced |
| CWE-94 code injection | no `eval`, `Function` or dynamic import |
| CWE-116 output encoding | output is bytes in lz77's own fixed format, with no interpreter behind it |
| CWE-117 log injection | nothing is logged, and error messages are fixed |
| CWE-1333 regular expression denial of service | no regular expression |
| CWE-362 race condition, CWE-367 time of check to time of use | no threads or shared memory of its own; a caller's getter or detached buffer changing values mid-call is emulated in `unit` |
| CWE-326, CWE-327, CWE-330 cryptography and randomness | no cryptography and no randomness |

## What no suite shows

- Inputs are small. Nothing here runs at the 4 MiB and 64 MiB budgets except
  the Warrant examples of the budgets themselves.
- The fuzzer has no source coverage: its feedback is edges the targets place by
  hand.
- The Warrant tests are written by hand. The gate compares names, not meaning.
