# BVM11e: TypeScript S7b binding parser and kit handler proposal

**Status: proposal only; no implementation or lane credit is authorized by this document.**

## 1. Scope and dependencies

This proposal names the first bounded TypeScript S7b implementation increment: load, parse, validate, normalize, and kit-check Warrant v2 `evidence.bindings`. It implements the existing VER04r sections 7.1, 11, 13 (S7b), and 16.19 R79–R93 contract. It does not change that contract, the shared kit, a verifier, or an evidence schema.

The generic parser and kit handler are implemented from the existing `typescript/warrant-corpus` library on `main`; they do not depend on Board VM or its package. This proposal was authored in a sparse worktree based on `origin/main` `87f689c340f263048483d63fffbf0ffa268e98e6`. The TypeScript CRC source-loading checkpoint `39e427890e1a2a94e96e6510ded8bc524ce84d9b` is separate context and a future adopter prerequisite only; this generic parser/kit increment neither depends on it nor grants Warrant adoption credit for it.

S7b as a whole remains responsible for a runtime session/source resolver, invoking the subject, aliasing/fault controls, v2 manifest/check support and the TypeScript/Python byte-for-byte conformance comparison. Those are later S7b increments. This component adds no session, subject-call wrapper, manifest writer, adopter, or report. It creates no Board VM binding or fixture. S7c's `ct-compare` migration remains separate.

## 2. Committed kit that this component must implement

The input is the committed `code/specs/fixtures/warrant-corpus-conformance-v1/v2-binding.json`, listed by the canonical fixture `index.json`; its SHA-256 at this proposal base is `9af9b1b70b4410962add9fe845ba2e64eca07b7b38d2e8ad66f21dfe1ac1819f`. That exact file contains 176 cases: 30 accept and 146 reject. Every case has `requires: ["ir.core"]`. Record, variant and tuple declarations in the case corpus do not raise that requirement: R68/R86 make binding validation level-independent. The handler must run and compare all 176 indexed cases at `ir.core`; it must not skip these cases based on the evaluator's data/tuple levels. The 30 successful case IDs are `accept-ct-compare`, `accept-comments-order-and-blank-lines`, `accept-no-comment-in-the-middle-of-a-line`, `accept-depth-full-and-source-dot`, `accept-seed-decimal-maximum`, `accept-seed-hex-with-separators`, `accept-every-level-name`, `accept-levels-fixed-and-tuple-are-siblings`, `accept-width-runtime`, `accept-args-and-ret-overrides`, `accept-fresh-immutable-on-bytes`, `accept-fresh-probe-on-mutable-bytes`, `accept-err-any-on-a-single-case-error`, `accept-error-panics-on-a-single-case-error`, `accept-two-case-error-with-distinct-discriminators`, `accept-inout-forms`, `accept-inout-growable-and-returned`, `accept-record-variant-and-tuple`, `accept-narrow-host-int64`, `accept-size-cap-boundary`, `accept-comment-with-a-line-separator`, `accept-comment-with-a-c1-control`, `accept-no-final-line-feed`, `accept-package-name-with-underscore`, `accept-package-name-with-capitals`, `accept-package-name-with-a-dot`, `accept-seed-decimal-leading-zeros`, `accept-seed-hex-leading-zeros`, `accept-fresh-immutable-on-a-record-of-an-immutable-host`, and `accept-fresh-immutable-on-a-tuple-of-immutable-components`, each prefixed by `v2-binding/`. The other 146 IDs and their exact rejected bytes/outcomes are fixed by the same digest-pinned committed file and canonical index row; tests consume those files rather than duplicating a second case table.

The 39 closed rejection reasons, with the normative phase grouping, are:

- **Bytes (5):** `too-large`, `invalid-utf8`, `bom`, `cr`, `control-character`.
- **Lines (5):** `syntax`, `unknown-directive`, `duplicate-directive`, `bad-value`, `op-key`.
- **Model/corpus/host (29):** `missing-directive`, `level-unknown`, `level-implication`, `values-name`, `values-representation`, `values-missing`, `type-unknown`, `type-shape`, `type-missing`, `op-unknown`, `op-missing`, `export-missing`, `export-unknown`, `args`, `ret`, `width`, `errors-form`, `errors-missing`, `errors-unexpected`, `errors-case`, `errors-incomplete`, `discriminator-shared`, `discriminator-bare`, `discriminator-unknown`, `err-any-multi`, `panics-form`, `inout-param`, `inout-form`, `fresh`.

Reason meanings are exactly the normative `warrant-oracle` README table referenced by VER04r R20/R85(d); do not create a TypeScript-specific subcode, message or acceptance rule. The reasons in the fixture are one-defect vectors. The validator preserves the observable **bytes → lines → model** phase precedence. In particular, line-shape errors beat missing directives and model/corpus errors; the committed cases pin `bom-at-the-start`, `cr-in-a-line-ending`, `syntax-double-space`, `syntax-leading-space`, `syntax-trailing-space`, `missing-directive-lane`, `op-missing-binding-is-total`, and `type-shape-unknown-key` among others. R85 does not require an otherwise-unobservable ordering among defects inside a phase.

The normalized accept value is exactly the eleven-key object of R85(c): `lane`, `package`, `module`, `import`, `source`, `depth`, `seed`, `levels`, `values`, `types`, `ops`. Preserve the specified normalization: `seed` is canonical decimal text; `levels` are code-point sorted; absent `values` becomes `{}`; `type` record fields retain written host names, while normalized variant constructor names follow corpus declaration order; `ops` only carries the optional keys the directive writes, except a corpus `fresh` op without `fresh=` normalizes to `fresh: "probe"`. Comments, blank lines, directive order, level order and op-key order disappear. Equality is exact deep JSON equality, not subset/containment.

## 3. Public API and error boundary

Add one v2 module, proposed path `code/packages/typescript/warrant-corpus/src/v2/binding.ts`, and export its stable surface from `src/v2/index.ts`. The implementation must preserve the package's existing `.ts` source-import behavior and emitted `.js` build behavior.

```ts
export type BindingReason =
  | "too-large" | "invalid-utf8" | "bom" | "cr" | "control-character"
  | "syntax" | "unknown-directive" | "duplicate-directive" | "bad-value" | "op-key"
  | "missing-directive" | "level-unknown" | "level-implication"
  | "values-name" | "values-representation" | "values-missing"
  | "type-unknown" | "type-shape" | "type-missing"
  | "op-unknown" | "op-missing" | "export-missing" | "export-unknown"
  | "args" | "ret" | "width" | "errors-form" | "errors-missing"
  | "errors-unexpected" | "errors-case" | "errors-incomplete"
  | "discriminator-shared" | "discriminator-bare" | "discriminator-unknown"
  | "err-any-multi" | "panics-form" | "inout-param" | "inout-form" | "fresh";

export interface V2BindingCorpus {
  readonly types: unknown;
  readonly ops: unknown;
}
export interface V2BindingHost {
  readonly values: Readonly<Record<string, readonly string[]>>;
  readonly exports: readonly string[];
  readonly discriminators: readonly string[];
  readonly immutable: readonly string[];
}
/** Opaque identity minted only by parseV2Binding; there are no public fields. */
declare const parsedV2BindingBrand: unique symbol;
export interface ParsedV2Binding { readonly [parsedV2BindingBrand]: true }
export interface NormalizedV2Binding { /* exactly the R85(c) eleven-key JSON form */ }
export class BindingInvalid extends Error {
  readonly code: "BindingInvalid";
  readonly reason: BindingReason;
}
export class BindingArgumentError extends TypeError {
  readonly code: "BindingArgumentError";
}
export function parseV2Binding(bytes: Uint8Array): ParsedV2Binding;
export function validateV2Binding(
  parsed: ParsedV2Binding,
  corpus: V2BindingCorpus,
  host: V2BindingHost,
): NormalizedV2Binding;
```

`ParsedV2Binding` is opaque at both the TypeScript and JavaScript boundary. The implementation retains parsed state only in a module-private `WeakMap`, returns a frozen opaque handle with no syntax-tree references, and accepts a handle only if the exact object identity was minted by `parseV2Binding`. `validateV2Binding` returns a fresh JSON-compatible normalized value. The kit adapter catches only `BindingInvalid` and produces the exact fixture outcome `{outcome:"reject",error:"BindingInvalid",reason}`. Acceptance is `{outcome:"accept",normalized}`. Wrong JavaScript argument types, a forged/cross-module parsed handle, or malformed API context are programmer/harness misuse: report a stable `TypeError`-class `BindingArgumentError` (with a non-echoing fixed message), not a `BindingInvalid` and not a new Warrant reason. The kit adapter treats such misuse as a harness failure. A malformed kit envelope, `corpus`, or `host` is never disguised as a `BindingInvalid` outcome: these fixture inputs are trusted schema, while binding bytes are the object under test. No thrown error may echo binding text, an input token, source path, module export, or host value. Internal programmer errors remain harness errors, not one of the closed reasons.

The byte parser checks the 65,536-byte bound before decoding/copying; uses fatal UTF-8; rejects BOM, CR, C0 controls other than LF, and DEL; enforces the exact LF/token/comment grammar and validates every locally decidable R79 line argument (`lane`, package form, `module`, relative `source`, bounded `seed`, `depth`, and duplicate `levels`) in the line phase. Package-to-lane equality, level existence and implication remain whole-file model checks. The seed is bounded before any BigInt conversion. The kit first validates the trusted `corpus` and `host` context, including op `inout`/`fresh` metadata: `inout` names a unique ordered subsequence of the op parameters and a nonempty `inout` list cannot accompany `fresh: true`. It validates all named and error-type references in op signatures against `corpus.types`. It then parses the untrusted binding bytes: malformed case context is always a harness failure, even when the binding bytes are also invalid. The standalone byte parser still reports byte defects before line defects. It has no filesystem, module loader, `eval`, subject invocation, or ambient host discovery. The validator treats corpus and host values as data and reads only their declared own fields; its context snapshot bounds nodes/text before descriptor materialization and counts property-name text.

## 4. Corpus metadata needed by validation

`Program.table` currently retains error cases and a data-name-to-kind map. That is insufficient for R85's exact type validation: the validator must compare host record field names and corpus-order variant constructor names and payload shapes. Extend `TypeTable` with validated, ordered structural metadata for each record and variant, for example `records` and `variants` views of those rows. Preserve `errors` and `data` compatibility. Copy the caller's raw objects, rows and nested arrays when validating; never retain caller-owned references. A `ReadonlyMap` annotation or `Object.freeze(new Map())` is insufficient because JavaScript callers can still invoke `.set()`. Keep mutable backing state private and either expose detached copies on read or a genuinely non-mutable view. Tests must prove isolation at runtime: mutate the original raw `types`/`ops` after parsing and mutate every public map/array/object view obtained from the validated metadata; subsequent reads and binding results must still match the original validated snapshot. Also check nested payload arrays and declaration order. A read-only TypeScript annotation alone does not meet this requirement.

The kit API receives raw `types` and `ops`, so the pure validator must also build/read the same bounded metadata from its `V2BindingCorpus` argument. It must not assume the evaluator's `TypeTable` or `ir.data`/`ir.tuple` support. The later runtime loader may pass a validated metadata view derived from the already-validated `V2Corpus.part.program`, provided it is semantically identical to this table and keeps the same corpus declaration order. For this binding-kit subset, the context preflight also verifies that every named value type and every `Result` error type in each op signature is declared by `types`; it validates `inout` metadata as a unique, ordered subsequence of that op's parameter names, and refuses a nonempty `inout` list on an op marked `fresh`. This is schema integrity for the kit context, not a full corpus-reader rule: `requires` and `post_slot` remain ignored here, and `fresh: true` alone is not a malformed context.

## 5. Kit integration and exhaustive controls

Add `v2-binding` to `KNOWN_CATEGORIES`, and add an explicit `case "v2-binding"` dispatch in `runOne`; do not let it fall through to `runFault`. Keep digest verification and count checks for all v2 categories. The binding kit handler must run all 176 and report run=176, skipped=0, passed=176, failed=0, unrunnable=0 at `ir.core`; it asserts exact outcomes and exact normalized output. The test must also prove that all 176 rows are exercised and every committed case ID is unique, and that one deliberately corrupted expectation is reported against its own committed ID rather than silently skipped.

Add bounded, deterministic wrong-validator controls over the committed case table. Each control instantiates a deliberately wrong implementation and demonstrates non-vacuous failures with named committed IDs:

- A parser that accepts CR or strips BOM must disagree at `v2-binding/cr-in-a-line-ending` and `v2-binding/bom-at-the-start`.
- A token parser that normalizes repeated/leading/trailing spaces must disagree at `v2-binding/syntax-double-space`, `v2-binding/syntax-leading-space`, and `v2-binding/syntax-trailing-space`.
- A validator omitting total op coverage must disagree at `v2-binding/op-missing-binding-is-total`.
- A validator that treats type declarations as evaluator-level-gated must disagree with `v2-binding/accept-record-variant-and-tuple` at `ir.core`: corrupt a required record directive while retaining the case, prove the correct validator reports its named type-shape refusal, and show the test-local gated line checker skips that malformed type line. State that this control covers the invalid gate decision, not the rest of a complete runner. Do not simulate the mutant by deleting fields from the correct output.
- `fresh=immutable` on the committed record case remains accepted when `host.immutable` contains the named record host type but omits the primitive host marker used by one field (R83 treats a named record/variant as its named host representation; only tuple, `Option`, and list recurse). Keep the recursive container negative controls.

Controls report their case IDs and must fail if a named control case disappears or no longer distinguishes the wrong rule. They do not mutate the shared fixture, spawn unbounded processes, or claim runtime source/aliasing coverage. The binding package/runner tests should exercise the published public functions, not a copied private implementation.

## 6. Same-increment ct-compare v1 evidence refresh

The current main v1 manifest at this proposal base declares `runner.src_sha256` `ff7061f6cc4a7be8ddc1dbdccf3c3658176552c510143a97f1b470de232735d5a`. The existing `runnerDigest()` includes every production `.ts` file recursively under this package's `src`, including `src/v2`. Therefore **the first implementation increment that adds or edits `src/v2/binding.ts`, `src/v2/kit.ts`, `src/v2/types.ts`, `src/v2/index.ts` or any other runner source must, in that same increment, mechanically regenerate and commit both `code/packages/typescript/ct-compare/evidence/test-manifest.json` and `code/packages/typescript/ct-compare/evidence/domain-labels.json`**. The existing `run` path writes both; `domain-labels.json` commits to the manifest digest, and `check`/`validate-manifest` reject a stale sidecar. Verify the new digest from the actual resulting source using the existing generator, run the same v1 corpus, and show that its cases, binding/corpus/spec digests and outcomes are unchanged. The sidecar's `manifest_sha256` must match the regenerated manifest. Other than the runner source digest and that sidecar digest, only fields that the actual producer mechanically changes may move. In particular, the producer records `process.versions.node`; when the pinned Node patch differs from the committed baseline, preserve and report its actual `toolchain.version` rather than editing producer output to resemble the old patch. Do not defer either output to a later S7b session/manifest increment. Do not migrate ct-compare to v2 as part of this refresh.

The source-loading prerequisite at `39e42789` is separate from this branch and does not change `warrant-corpus/src`; it does not satisfy the same-increment refresh requirement for the future S7b runner change.

## 7. Explicitly deferred work

This component does not resolve `import`/`source` to filesystem paths, load the actual subject module, call exports, resolve runtime discriminator classes, create per-call mutable argument copies, detect `arg-mutated`, probe `fresh` storage, implement `inout`, emit or check a v2 manifest, compare whole-run TypeScript/Python `conformance_sha256` or `conformance_run`, or include Board VM's CRC adopter. Those remain later named S7b/S7c/report tasks under VER04r. No result from this parser/kit increment is described as a complete S7b lane, a conformance adopter, or independent Warrant verification.

## 8. Acceptance gate for the proposed implementation increment

Before implementation, accept this spec-first proposal. The implementation increment is ready for review only when the complete 176-case kit passes; the wrong-parser controls fail on the named committed case IDs; package typecheck/build and existing v1/v2 tests pass; `TypeTable` retains exact ordered structure with runtime defensive copies; the same-increment v1 manifest regeneration is mechanically verified; and an independent security review confirms the exact public error boundary and bounded parsing behavior. Do not push or claim lane credit based on this increment alone.
