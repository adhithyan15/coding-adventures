# Corpus consumer source-context guard verification

## Scope and source pins

This main-rooted item starts at
`main@18abfcc024687aa875207b0b525dd43384796679`. The initial corpus
consumer test blob is `dbe772993ce1e8d7475e0eff96628eef66929fea`,
engram `Download.tsx` is `0361fd0149692e4e2ef1273c00bbc101d86ba367`,
and the gate registry is `8e8d6a347ed9eac8977355107926d1159d792c82`.
The P0 priority row and spec preceded the source edit. The implementation
changes only `code/scripts/tests/test_human_language_corpus_consumers.py`:
it masks standalone TS/TSX comments whose lexical context is clear before
possible JSX text, then runs the existing package/gate comparison. Registry
bytes, `MENTION_ONLY`, `Download.tsx`, and BUILD scheduling remain unchanged.
Executable strings and ambiguous source remain possible readers; this is
bounded lexical selectivity, not a TypeScript compiler or data-flow proof.

## Executed controls

The isolated fixture writes the actual engram source at the same relative
path under a temporary root. It runs the production `corpus_mentions(root)`
and `uncovered_reader_files_from_mentions` path. The comment-only source and
an added quoted comment have no missing reader. Adding a real relative corpus
import or a corpus `readFile` path makes the same package missing from the
gate. A fabricated skipped-reader map is rejected by the same coverage
predicate. Additional direct controls retain executable strings, template
interpolations and JSX text conservatively, and keep code after closed block
comments visible. Two focused tests passed locally; `py_compile` and
task-local Ruff 0.14.10 passed. An untouched complete checkout at exact
`main@18abfcc0` failed the prior four-test corpus suite only for engram
(log SHA-256 `480183c1`). The disposable complete-tree fix simulation
`5ebac10b48de26c3cf968d276c1c05ef3600ebb7` has tree
`a4a707ed91cb04a6c41e853bcb1d13b640ac7760`, equal to the staged
source/receipt tree before the diagnostic and evidence update. The final
diagnostic-corrected source simulation `d380604e65e32bdff07a913183c7bee689e48c2d`
has tree `bfd44df1f21de39c3621a2f56365a373dea50ce0`, equal to the
staged source/receipt tree before these final evidence paragraphs. Its
complete corpus suite passed all six tests (log `70f949e5`), including both
stale gate and `MENTION_ONLY` checks. Source-boundary 45/45 (`5bf358ac`)
and CI metadata consumer 18/18 (`09ec447f`, earlier source simulation)
passed. Compiled global doc-shards passed with
empty log SHA-256 `e3b0c442`; CI-S20 reported no new violation (`a0fd6901`),
with inherited stale-baseline warnings. This tests bounded source contexts
and present repository files, not every TypeScript syntax or future reader.

## Release boundary

The earlier C++ cycle warehouse branch records the inherited corpus failure
on its feature, NN49 parent and then-fresh main. A disposable integration
merge has exact parents final P0 source simulation `d380604e65e32bdff07a913183c7bee689e48c2d`
and independently verified C++ stack
`5a79053a9871db1a7a55f027322ad36c5176c825`, commit
`b0e48b1a5ae8f418198374e67d1f88ba474cdbad` and tree
`166960e2b0d8addbabc4cbc23ce641efe2e1a38b`. Its sole VER
conflict was resolved to retain one NN49 row and one P0 row; C++ graph and
registry blobs match the stack parent, and the detector blob matches the P0
parent. The complete corpus suite passed 6/6 on this final simulated tree
(log `b8f61cc2`); the earlier pre-diagnostic integration also passed 6/6
(`7232b591`). This is integration evidence, not a real merge.

The first planner attempt on a shallow checkout refused Git diff and fell
back to all-changed hash-cache selection despite exit zero; those flags are
excluded. After unshallowing the same checkout, normal validated feature and
combined-vs-fresh-`main@d7f6ebaa` plans both discovered 6,538 packages,
zero changed and 62 affected through unknown/products inputs, with orphan
checks OK. Only ADJ stdlib was selected among 33 special jobs, because its
registry path list includes `code/scripts/tests/**` (feature log/JSON
`2e355789`/`8bc57211`; combined `87f9cb6d`/`c59ce16b`). The corpus special
job was false in these plans. Planner selection measures changed paths and
registry policy; it does not inspect whether the engram comment is a read.
The same distinction appears in nonshallow synthetic controls based on the
source simulation: a comment-only engram edit at `171e36e760` passed the
actual guard (`6150da73`) and selected one affected package with all 33
special jobs false (normal plan log/JSON `61a5492c`/`65d48dc9`); a real
corpus import at `b141e0fe69` failed the guard with engram named as missing
(`17ece0e6`), but had the same planner JSON selection (log `b04bc78b`).
The latter demonstrates why the guard must remain fail-closed. A direct
change in the already registered `typescript/human-language-data` reader
package at `c4bc13cbb2` selected the corpus special job alone among 33,
with eight affected packages (log/JSON `78d5e4aa`/`f3438c04`). A benign
registry self-change at `5569fd3a16` selected all 33 special jobs (normal
plan log/JSON `b4547ce7`/`b53763c4`). All four plans discovered 6,538
packages and passed orphan checks. These synthetic commits were never
uploaded. Independent final correctness/security review passed at exact staged
tree `211c78dd607a4cb5bfb834673e96d7f423b950bc`. CI-S19 passed for
implementation `de4ac7ef853a6a9f60aaa7d83fb1d6ae6b0a651a`, and an
independent fresh fetch matched its reviewed tree
`1fbdf3d7b018ffd839fc9ed3c113ae6123c4cb07` byte-for-byte. Hosted CI,
PR and merge remain pending; no second queue request is authorized while the
Java edge slot is occupied.

A disposable metadata simulation `884c79ad1b01936c34895c816e7acb60fb11c5f3`
on actual implementation parent `de4ac7ef853a6a9f60aaa7d83fb1d6ae6b0a651a`
has exact pre-plan staged docs tree `ae2758e0d34d2c7070f1ddc27eae8a24dcba7c84`.
Its nonshallow normal validated plan discovered 6,538 packages, zero changed
and 62 affected via unknown/products inputs; all 33 special jobs were false,
including the corpus job, and orphan checks passed (log/JSON SHA-256
`8d3ff36a`/`85beb7de`). These are selections, not executed package BUILDs.
Independent final metadata review passed at exact staged tree
`22410b265285222c215d691806415ad84208bdc4`. Metadata CI-S19 and
remote verification remain pending.
