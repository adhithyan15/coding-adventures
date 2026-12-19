# Changelog

## [Unreleased]

- Read specs with the in-repo `java/json-value` package (consumed as a composite build, like `test-bootstrap`) instead of `jackson-databind`; the `implementation` dependency on Jackson (`com.fasterxml.jackson.core:jackson-databind:2.18.3`) is removed, so the package has no third-party runtime dependency. `settings.gradle.kts` now includes the Java json-value parser chain and `BUILD`/`BUILD_windows` list it in `# build-tool: deps=`. Public API unchanged.
- Field coercions that Jackson's tree nodes performed (`asText`, `asBoolean`, `asInt`, `asLong`/`asDouble` for defaults) are reproduced over `JsonValue`, so for every document that is accepted both before and after, the resulting `CliSpec` is identical (checked against the previous implementation on 36,000 real and mutated specs).
- Input differences in `loadString`/`load` (all in the direction of RFC 8259 strictness or json-value's documented limits): text after the top-level value (for example `{...} garbage`) was silently ignored and is now rejected with "Spec file is not valid JSON"; nesting deeper than 128 levels (Jackson allowed 1000) is rejected; number literals longer than 4,300 characters are accepted (Jackson's limit was 1,000); a decimal that overflows a double (`1e999`) is rejected (Jackson produced Infinity). Duplicate keys still resolve as last value wins at the first key's position; comments, single quotes, NaN and leading zeros are still rejected. The text of the "not valid JSON" message now comes from json-value rather than Jackson.
- Deliberate departure from Jackson: integers that do not fit are now refused instead of silently changed. `variadic_min`/`variadic_max` outside the 32-bit int range (as integers, decimals or numeric strings; `4294967297` used to wrap to `1`, `1e10` used to saturate) raise `SpecError` "Field '...' is out of range for a 32-bit integer", and an integer `default` outside the 64-bit range raises `SpecError` instead of wrapping. In-range values and unparseable strings (which still fall back to the default) behave as before. Covered by the new `rejectsNumbersOutsideTheirRange` test.
- A numeric string with more than 10 significant digits is refused by length before any parsing, with a short message: JSON strings have no length cap of their own, and big-integer parsing is quadratic (a million-digit `variadic_max` took about 13 s).

## 0.2.0 - 2026-12-01

- Migrate test suite from JUnit 5 / `kotlin.test` to zero-dependency `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`) emitting TAP v14 output.
- Wire `kotlin/test-bootstrap` in `BUILD`, `BUILD_windows`, `build.gradle.kts`, and `settings.gradle.kts`.

## 0.1.0

- Add initial Kotlin implementation of `cli-builder`
- Implement spec validation, help generation, and argv parsing
- Cover count flags, enum `default_when_present`, variadic arguments, and builtins
