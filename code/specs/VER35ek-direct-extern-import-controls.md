# VER35ek — Direct resolved-extern and core-import controls

Work item #22021 under #21985/#21158. Commit before tests/allowance changes.
Active main deliveries and dependency-ready free slots take priority. Preserve
every production blob/mode/API/profile/limit and all unrelated test assertions.

## Direct byte fixtures replace imported host and limit substitutions

Remove the imported host-function spies around the existing extern and core
import positive fixtures. Keep the same fixture bytes and all alias, crate,
unknown, immutable, privacy and unqualified-result assertions. Add explicit
closed-provider/options and non-byte caller-object callback controls. Do not
claim cold-import, ambient-host or kernel isolation from direct input results.
No provider/backend/allowlist/source parser hooks or production changes.

Replace the extern test's global MAX_BINDINGS substitution with independent
original-byte controls against the unchanged real guards. Distinguish:

- MAX_BINDINGS is4096, but MAX_DEFINITIONS4096 includes the mandatory module
  root. Complete extern binding populations are therefore at most4095 even
  before the outer512KiB transport cap and other constraints apply.
- A literal complete3000-binding fixture, with3001 definitions and one loaded
  core crate, is admitted in both fixed and core/alloc profiles. Validate the
  nested inventory and preserve all original IDs, stable identity and counts.
  This is a finite positive, not a maximum-attainability proof.
- A literal4095-binding fixture with4096 definitions independently admits its
  nested inventory but exceeds the outer512KiB cap. Check that specific scope;
  do not call the full context admitted or reduce the cap to fit a test.
- Repeated4096-entry lists fit the transport/structure envelope but refuse the
  later declaration coverage;4097 entries refuse the binding-count guard.
  These duplicate lists are NOT valid complete contexts. They expose the
  defensive count boundary without inventing a complete maximum witness.

Build these controls from fixed literal names, indices and existing canonical
fixture encoding, not production binding construction helpers or imported-state
changes. Pin fixed refusal causes and original bytes/counts. Keep every previous
malformed-profile/identity/order/declaration/alias control and closed schemas.

## Exact shrink and validation

Remove only `test_ver35_core_import_policy.py::PY2` count1 and
`test_ver35_extern_projection.py::PY2` count2 from the existing allowance file,
using their full `code/scripts/tests/` paths. Preserve every other entry,
ordering, schema, category cap and enforcement setting. Validate schemas and
exact remaining metadata; scan both final test files with zero findings,
unreadable or oversized inputs. No new allowance or global enforcement change.

Run focused meaningful coverage, full related tests, policy contract suite,
registry contract/runner and only affected existing commands, Ruff, full docs/
lessons/whitespace and independent exact-head review. Verify unaffected test
methods/helpers and every production blob/mode remain identical. Existing
global unlisted base findings stay explicit; a scoped shrink is not a global
pass. No native/SDK/container program is executed by this change.

Verified local shelving precedes reprioritization. Fresh main integration,
checks/review and a free delivery slot precede a PR. Return the borrowed
warehouse after shelving; never delete that physical checkout. No source/tool/
effect/origin/eligibility promotion, registry/key/account/enrollment/F13 or
package qualification operation.
