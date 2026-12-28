# SAFEX07: Checked patterns for Mosaic package manifests

## Purpose

Replace the six fixed regular expressions used to validate Mosaic package
manifest names and paths with the Rust regex engine's checked pattern API. This
is the first SafeX v0 production consumer: every pattern is fixed by the crate,
case sensitive, anchored, and uses only literals, ASCII classes, groups,
alternation, and repetition.

This change integrates bounded compilation and matching into the manifest
validator. The existing `regex` crate is already non-backtracking; this change
does not claim to fix a backtracking vulnerability in the current implementation.

## Patterns and behavior

The six patterns currently named `kebab_case_re`, `pascal_case_re`,
`host_effect_kind_re`, `host_effect_symbol_re`, `host_effect_include_re`, and
`manifest_target_path_re` define the accepted shapes at the existing validator
call sites. Preserve each accepted and rejected value. Compile patterns under
finite `CompileLimits` and match each complete field with `MatchMode::FullMatch`
and finite `MatchLimits`.

The checked source uses only SafeX v0 syntax. Literal hyphens inside character
classes are written with the profile's explicit `\-` escape, even where the
old Rust regex used an unescaped trailing hyphen; this spelling change must
preserve the old character set.

Before changing implementation, verify anchored end-of-input behavior using
the Rust `regex` crate itself. In particular, a final line feed must be a
rejected value under the existing rules; do not infer `$` semantics from
another language's regular expression implementation. The implementation must
not broaden accepted manifest values.

## Error behavior

A shape mismatch remains the existing field-specific `ManifestError` variant.
A checked compiler failure is a distinct typed error carrying the rule name and
a diagnostic. Match resource exhaustion is another distinct typed error
carrying the rule name, a public resource category, and a diagnostic. Neither
error may be converted to an invalid-shape result, silently skipped, or
retried with the old regex.

Static checked patterns are initialized through fallible cached results; do
not panic or unwrap when compiling them. `parse` and its validators propagate
both checked compilation and matching failures through their existing
`Result<_, ManifestError>` APIs.

At the consumer boundary, a completed non-match remains the existing
field-specific shape error. If a field exceeds `MatchLimits.max_input_bytes`,
`parse` must preserve the checked matcher failure as
`ManifestError::RegexMatchError` with the `InputBytes` resource category; it
must not relabel exhaustion as an invalid shape or retry through another
matcher. The exact byte boundary is tested separately from the completed
non-match case.

## Resource limits

Use conservative finite production compile limits sized for the six small
constant patterns, and finite per-field match limits. Tests call a private
helper with intentionally low limits to force both compile and match resource
exhaustion deterministically. The input-byte ceiling applies before regex
matching; it is not a total manifest parser, TOML decoder, or whole-manifest
memory limit. No timing-based benchmark is required.

## Dependency boundary

`regex-engine` becomes a runtime path dependency. The third-party `regex` crate
is removed from runtime dependencies; it may remain as a dev dependency for
small bounded differential checks. No fallback from checked execution is
allowed.

## Verification

Cover all six existing rules with accepted and rejected values, preserve the
current behavior for final line feeds using a direct Rust `regex` oracle, assert
that a clean non-match keeps its original field-specific error, and assert
that compile and match exhaustion surface their distinct typed error variants.
For match input bytes, test one byte at the limit, one byte over the limit,
and a non-matching value that remains within the limit. Also call public
`parse` with an otherwise valid manifest whose ASCII package name is one byte
over the production input-byte limit and assert the exact `kebab-case` /
`InputBytes` `RegexMatchError`. This proves the consumer propagates exhaustion
without claiming that the input-byte limit bounds TOML decoding or the whole
manifest.
