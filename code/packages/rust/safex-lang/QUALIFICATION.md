# Standalone language qualification

The readable front end is based on landed regex PR #23786: final head
`108ad237aa6e9fe298b3fd34c43681b61ef27a9d`, squash
`363903aff18054c15b15ad3975d2c691165224ea`. It incorporates current main
`2ccd41c7e61b08c8105159eb203890c3d57c5c15`; those subsequent upstream changes
only add unrelated Python packages/specs and lessons. The language patch was
preserved exactly through that merge.

## Completed corrected-source checks

The capability-corrected source at `de90bc2436a30d277553a2c5719b3f71c84c5538`
passes the complete package BUILD, package formatting, all-target Clippy with
warnings denied, and the non-test library check. BUILD retains its configured
optimization, debug assertions and overflow checks. Generated source-versus-IR
comparison covers 264,288 inputs with no differences; public formatter round
trips, diagnostics/span coverage, module laws, bounded campaigns and all four
documentation tests pass. Longer ignored campaigns remain ignored.

Both platform BUILD files now run package capability analysis before tests.
The local scan passes over 20 source files (492,813 bytes), reporting no unsafe
code, assembly, foreign linkage or FFI. The tool explicitly does not analyze
five direct dependencies automatically (VER08a G-1): SHA-256, grammar-tools,
lexer, parser and safex-vm. Existing source/interface reviews cover the used
boundaries; this package result is not a transitive-analysis certificate.
The dependency-policy check verifies the narrowly scoped test oracle and
71 names across 1,887 manifests. Cargo manifests, approval scope and enforcement
are unchanged by the capability correction.

## Corrected source and compatibility

- Compiler: `9ea7f78d0ddb9092901bef1c3b61350860b886bc`.
- Diagnostics: `67b67d8988b16fcd57cab3d866506f70cc32dd7e`.
- Formatter implementation: `b192986e7b4ab076d446fcd1e06ec3842833c508`.
- Public facade: `3368fbdb09faffcc038f9f7a0e2b9924b5bc0700`.
- Explanation: `1da5db8407a69238a3b83e121fb00fac4a7f03ca`.

The initial dependency scan found diagnostic-macro attribute/path splices the
analyzer could not inspect, a pure module binding named `print` classified as
stdout, and a local inclusion boolean classified as a forwarded include macro.
The PR was held in draft with auto-merge disabled while correcting them.

Literal diagnostic declarations preserve all 59 variants, enum order, ALL
order and stable string mappings; independent extraction and source review
confirm equality to the prior macro form. The pure implementation is named
`formatting` and explicitly re-exported as `print`, preserving caller paths.
Scanner discovery still reads its source independently of doc visibility.
The UpTo inclusion binding was renamed locally; AST fields and emitted text
are unchanged. No stdout grant, scanner exemption or host authority is added.
Read-only security review passed for this source at tree
`329ac06e6391e736453e2edf52b6065142e699c6`; final release review binds the
finishing documentation tree.

Host parameters remain bounded before retained work: 256 entries by default,
64 KiB per key and 4 KiB per value. All compile, IR, snippet and explain entry
points admit map shape before module/source work and values before linking,
cloning, lowering or report construction. Known value errors retain declaration
spans; names in diagnostics use bounded prefixes. Unknown-name lookup uses
borrowed declarations and diagnostic counts are bounded by admitted entries.
Template and root-source admission retain separate boundary coverage.

## Owner-approved test oracle

B06 requires explicit owner review of a new test-only exception. The owner
answered “Approve this test-only exception” on 2026-12-27, recorded in
[PR #22667](https://github.com/adhithyan15/coding-adventures/pull/22667) and the
registry metadata. The grant is only `regex-syntax` in
`code/packages/rust/safex-lang/Cargo.toml` dev-dependencies, for independent
Unicode, lexical-codepoint and grammar-structure tests. It grants no normal or
build use, other manifests or wider dependency names. The crate's direct
runtime dependencies are in-repository packages. The checker and workflow are
unchanged.

## Scope

The injected module interface constructs no host-backed loader. The directory
loader is excluded from this release. Linux checks above are local evidence;
Windows qualification belongs to CI at the final pull-request head. Prior
baseline checks remain historical evidence, not a substitute for the corrected
source qualification recorded here.
