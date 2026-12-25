- **Tested: hostile style values are proven to reach the output (#22266).**
  - `tests/hostile_literals.rs` counted a hostile style value as reaching
    the output when the output differed from a harmless probe's. A value
    the emitter *dropped* also differs, because the style attribute
    disappears. A mutant that discarded every value containing `<`
    survived. A value now counts only if the output also differs from
    emitting with no style. Every styled tag must carry all 26 payloads,
    not at least one, as the #22266 entry already claimed. The mutant is
    killed.
