## 0.14.1 — Security fix: `sanitize_ident` was not injective

Task #65 (`/security-review`, discovered while auditing `java-to-
semantic-ir`'s own loop-control synthetic-flag naming): mirrors
`semantic-ir-to-javascript` v0.54.1's identical finding — this backend's
`sanitize_ident` escaped a reserved-word collision with a `_$` prefix
(`"class"` -> `"_$class"`), but a raw SIR name literally spelled
`_$class` passed through unchanged as the exact same string, silently
aliasing two distinct SIR locals onto one TypeScript identifier with no
error anywhere in the pipeline.

Fixed by making the passthrough and escaped output sets disjoint by
construction: every non-passthrough case is now prefixed with a
reserved `_$sir_esc_` marker, and any raw name that already starts with
that marker is itself routed into the escaped case rather than allowed
to pass through — see `sanitize_ident`'s own doc comment for the full
argument. Also switched the illegal-character escape from unpadded
`_{hex}` to fixed-width `_u{4-hex}_`, closing a separate hex-digit-count
ambiguity the same review round found.

**A second `/security-review` round found the marker alone still wasn't
enough**: mirrors `semantic-ir-to-javascript` v0.54.1's identical
follow-up finding — a valid, marker-prefixed name kept verbatim after
the marker could still collide with a different, illegal-character name
that happens to escape to that exact same text. Fixed by tagging the two
marker sub-cases with distinct fixed characters (`v`/`e`) immediately
after the marker.

**A third `/security-review` round found the escaped sub-case's own
per-character encoding was still not injective**: mirrors
`semantic-ir-to-javascript`'s identical follow-up finding — `_` was both
the escape token's own delimiter and, previously, a character that
passed through verbatim. Fixed by escaping every underscore too and
widening the hex width from a minimum-4 `{:04x}` to a genuinely fixed
`{:06x}`.

This changes the exact spelling `sanitize_ident` produces for every
reserved-word/invalid-character case (e.g. `"class"` now sanitizes to
`"_$sir_esc_eclass"`, not `"_$class"`) — a deliberate, disclosed
behavior change: the old spellings were exactly the ones proven to
collide.

