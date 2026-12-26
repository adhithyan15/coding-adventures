- `pub fn from_pipeline_with_options(...)` — new entry point.
  Existing `from_pipeline(...)` is unchanged.

UI32 §3.6.2 WebComponent row contract: the Custom Element tag
name MUST contain a hyphen per HTML spec. The `mos-` prefix +
`to_kebab_case` helper guarantee this for any PascalCase or
single-word component (`Hello` → `mos-hello`, `ProfileCard` →
`mos-profile-card`). The shell tag and the
`customElements.define("mos-...", ...)` registration agree by
construction.

9 new tests cover the spec §3 gates plus a Custom Element
hyphen-contract test that exercises single-word + multi-word
component names. Total tests: 92 (was 83, +9).

### Added

