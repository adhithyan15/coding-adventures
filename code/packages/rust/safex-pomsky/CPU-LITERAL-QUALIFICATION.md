# Pomsky P0b checked CPU literal profile: qualification

P0b supports nonempty quoted literals/sequence and explicit WholeText/AtStart/
Search scope. It is a first semantic subset, not full Pomsky. It constructs
public target-independent IR and always invokes CheckedPattern::compile.
Compilation/translation never run an external compiler, match fallback or GPU.
The CPU implementation preserves original source spans and local foreign
leftmost-first/report-only/API policies. SafeX snippets retain their stricter
linked-pattern checks; cross-frontend composition remains outside this slice.

## Source and executed checks

Spec-first `13142ef6b2dca15ac84127513a413ad944cf19ff` and emission amendment
`b9c5106a04966fb405f98ed77503cccc99630a85` precede implementation
`ae137a7ea11d0c92c08e67dfc0164190753a7138`, tree
`017f0882c7c943622aa606c12d0bd612082d54c6`. Its CPU module blob is
`4d43b3664f9ddfd8e67f7fece343799ff6f9ceee`. Independent runtime source review
passed at that checkpoint; finishing-tree/evidence review is separate.

Rust1.100.0 on Linux x86-64: full BUILD passed 12 unit, 5 integration and 2
documentation tests; formatting and all-target Clippy with warnings denied pass.
The capability analyzer passes 5 package source files, with four explicit G-1
warnings for grammar-tools, lexer, parser and safex-vm; it is not a transitive
capability certificate. No authority/dependency exception is expanded. Cargo
policy passes 71 approved names/1,897 manifests; CI-S17 and lessons pass. The
lockfile only adds the existing VM and approved dev regex edges. Windows BUILD
is provided but not locally executed. Parent P0a must merge and final restack
must be verified before this child can open a PR.

## Independent finite conformance

The immutable original fixture contains 148 successful official compiler outputs
under pinned Pomsky0.12.0 `--flavor rust --json`. Five further official observations
cover NUL, bare-CR comment termination and literal emission boundaries. Exact
source/raw-response/output hashes are checked by offline tests. Compiler output
is fixture data, never used by the shipping IR translator. A bounded host helper,
version/archive/ELF/executable identities, selected resolved dynamic libraries,
upstream source evidence and acquisition metadata are retained separately. The
GNU artifact dynamically needs PCRE2-8/libgcc/libc; resource caps are not a
filesystem/network sandbox, a complete loader audit or authenticity proof.
No external executable is shipped. This is not a reproducible source build.

Rust regex1.13.1 (the actual workspace lock selection for this run) matches the
retained expressions; upstream CLI's test engine1.12.2 is not reproduced. Scope
is compiled with exact noncapturing start/end anchors before comparison, not
post-filtered from the first match. More than4,000 original-case scope/text cells
compare Boolean/selected byte spans with both that matcher and a separate literal
model; supplementary cases exercise further distinctions. These are authored
finite conformance cases, not mined task coverage or engine performance data.

An initial red run exposed 18 reference/model disagreements in CR/CRLF cases.
Pinned Regex::codegen rewrites CR per literal, consumes the next scalar and
preserves a consumed non-LF scalar unchanged. Explicit consecutive-CR and
cross-literal observations rule out whole-source/global replacement. The final
translator performs that bounded UTF-8-preserving emission without growing
storage, changing comments or touching the shared VM/SafeX language. Syntax-only
P0a values remain decoded syntax descriptions, not final matching values. Original
oracle records were not edited to agree with the implementation.

A separate2,184 scope/work/decode/text combination matrix compares each Boolean
and find usage/error contract with an independently built exact-literal IR under
the same VM. This shares the VM accounting model; it is not an independent proof
of the VM itself. Owned controls exercise wrong scope/order, omitted node
admission, malformed candidate IR, capacity refusal, wrong emission and invalid
UTF-8 output. Public mutable IR remains inert until checked compilation.

## Native coverage scope

A separate unoptimized instrumented native test run at implementation ae137a7
passed all12unit+5integration tests. LLVM23.1.5 file-summary data for src/cpu.rs
reports229/232lines (98.71%),24/25functions (96%),202/207regions (97.58%), and
36/50instantiations (72%). Branch/MCDC coverage was not requested. Test-only fault
logic is included; separate test bodies, generated tables and dependencies are
excluded. This is the LLVM file metric, not a unique annotated-line recount or a
pure-production-build metric. Summary, selected export/function records, source/
binary/compiler identities, commands and compressed annotation are retained in
evidence/p0b-coverage. Full profiles/export and native executables remain local.
These finite executions and scoped static checks are not a proof, full-language
compatibility, readability result, usage percentage, runtime speedup or GPU/SIMD
execution evidence. No numeric performance target is imposed.


## Final parent-first restack qualification

Parent PR #23982 merged at reviewed head
`436322b452b90de31dd6b2986a87673e4eb88622`, squash
`56ca5cb462cc0b6088956e8dd073dc5eb340ac0d`; both required gates passed.
The final parent head was already contained by qualified P0b. Before creating
an ancestry bridge, `S^ + P` was proven tree-identical to S, S was proven on
pinned main, and final P was contained by the child. Parent-first restack
checkpoint `b380d23c41ce5d731ce4d3d217e387784ac7ad37`, tree
`b9abab9c5535b965baa48039bb377eabface7b22`, preserves the entire frontend
package tree and exact own patch apart from index/hunk offsets. No conflict
resolution or frontend source/dependency-declaration/capability-grant change was
needed.

Against that pinned merged main, complete BUILD again passed 12 unit,
5 integration and 2 doctests. Formatting, all-target Clippy with warnings denied,
shipping-library check, Cargo inventory, CI-S17, package monkey policy and lessons
passed. Direct capability analysis passed 5 files/46,335 bytes with four explicit
G-1 dependency warnings, without whole-graph certification. Held repository
profile files and frozen P0c coverage/native evidence remain unchanged.

The historical native coverage report remains tied to its original source/run;
all its relocated native executable hashes were checked, and the CPU blob is
unchanged. Fresh contract executions exercise the inherited updated VM closure;
old coverage is not relabeled as a new transitive coverage or performance run.
Exact source/ancestry/patch receipts and check logs are in
[evidence/p0b-restack](evidence/p0b-restack/README.md). The original parent-merge
obligation is now fulfilled; final independent tree review and a fresh release
queue gate remain separate requirements before publication.
