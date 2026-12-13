---
category: Python
---

# Run Ruff on every fixture Python file before committing the shared corpus.

The first required Ruff run found import ordering, one unused import, and a lambda loop-variable capture in the new fixture validator. I applied Ruff's import fixes, removed the unused import, bound the callback result as a lambda default, and narrowed the command-line validation exception handler to expected input/contract failures. Run `ruff check` over every new fixture Python file before committing so the independent oracle and generator stay executable under repository lint rules.

The compiler metadata snapshot tests likewise passed before Ruff found a stale
CandidateError import left over from the fixture design. Remove unused imports
and include every new test module in the lint command before review/push.
When adding the fixed driver duplicate-asset control, place dataclasses before
pathlib in the import block; the follow-up lint run caught that ordering too.
The separate inventory CLI also needed the configured multiline from-import
layout. Run the targeted import fixer instead of guessing that a long manually
assembled import matches the repository's formatter settings.

VER35ah: adding a test-fixture module import after the initial lint pass
invalidated import ordering. Rerun lint after final test refactors, including
fixture-only imports.

VER35ai: remove design-stage imports that are unused in the final fixture;
the initial lint pass caught a stale json import before running tests.

VER35aj: the repository enables RUF007. Use itertools.pairwise for adjacent
ordering checks instead of slicing/zip; the first targeted lint pass caught
the older idiom before tests or review.

VER35by: import sorting follows module names rather than local aliases. Keep
ver35_llvm_probe before ver35_mir_coverage even when the latter is called
capture; the first lint pass caught the reversed production import pair.

VER35ak: adding CLI privacy controls changed the import block again;
contextlib sorts before copy. Recheck lint after late fixture additions.
