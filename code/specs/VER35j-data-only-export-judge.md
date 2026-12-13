# VER35j — Data-only pilot export judge

**Work item:** [#21201](https://github.com/adhithyan15/coding-adventures/issues/21201).
**Parent:** #21183, VER35c/VER35e/VER35f.

Replace judge-side candidate Cargo packaging with a trusted-main Python entry
that composes bounded artifact inspection, selected Git object admission and
the closed codec export checker. Initially only
`code/packages/rust/wasm-leb128` is supported. Refuse other profiles before
opening artifacts or starting Git; never fall back to Cargo or candidate tools.

The workflow supplies expected source revision from GitHub's commit context,
version/package from the already validated tag parser and the artifact path
from its validated raw download selection. Source revision/version are not
read from the artifact as their own authority. Use the tagged checkout's trusted
Git object database for exact raw objects, never its checkout configuration,
package manager, native loader or executable source. Preserve the source
reader's trusted metadata/executable preconditions and no-lazy-fetch behavior.
Content correspondence to that separately trusted root retains the reader's
Git/SHA-1 collision assumptions. It does not authenticate a producer, owner
approval or qualification receipt.

Load the entry and all sibling helpers from the separate trusted-main tool
checkout. Isolated Python must explicitly add only that trusted sibling root;
candidate cwd/PYTHONPATH/import shadows must not supply checker modules. No
candidate code runs in this entry. Other judge commands may build and execute
the trusted-main report checker from its own working directory, and read
candidate source/reports as data; audit for remaining candidate commands.

Success emits a versioned correspondence record with expected package/version/
source identity and inspected artifact SHA-256/length. It grants no capability,
evidence, owner-approval or publication authority. F13 stays unavailable. Emit
only fixed refusal text on failure, not raw paths/tool exceptions or payloads.
The CLI accepts no qualification pass/waiver flag. Unsupported, malformed or
incomplete inputs fail with nonzero status; no registry operation is performed.

Test actual harmless Git/archive correspondence and drift, invalid metadata,
unknown profile refusal before tool execution, trusted import-root isolation,
and the workflow's expected source context/tool path. The judge must have no
candidate `cargo package`/`cargo publish`/npm build invocation. Keep F13 and the
actual attestation decision refusal controls. Cargo packaging in the producer
and publisher remains outside this increment; the latter still needs an exact
approved-byte upload boundary before any publication can be qualified. This
does not protect old/untrusted workflow versions or modify registry accounts.

## Clean-environment workflow controls

The judge's unit tests and transitive fixture consumers must run using only
the Python standard library. Do not depend on an undeclared YAML parser in the
metadata CI interpreter. The workflow trust control may check the repository's
fixed literal job/step indentation contract as text, refusing an absent,
duplicated or unsupported boundary. It is not a general YAML interpreter or
proof that arbitrary shell programs are safe. Preserve expected GitHub source,
trusted-main isolated Python path, explicit raw Git path and absence of
candidate Cargo/npm packaging commands inside the judge. Keep publisher scope
separate. Harmless text mutations must demonstrate each assertion fails when
its required wiring changes. Verify the suite with site packages disabled.
