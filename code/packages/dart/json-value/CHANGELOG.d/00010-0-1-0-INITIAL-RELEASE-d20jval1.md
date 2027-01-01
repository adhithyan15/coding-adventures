## 0.1.0

- Initial Dart lane of `json-value` (`coding_adventures_json_value`, D20):
  closed immutable `sealed class JsonValue` hierarchy (`JsonNull`, `JsonBool`,
  `JsonNumber`, `JsonString`, `JsonArray`, `JsonObject`), strict RFC 8259
  `parse` / `parseNative` / `fromAst` / `fromToken` / `fromNative` /
  `toNative` backed by `coding_adventures_json_parser`.
- Strict escape, surrogate-pair, control-char, and RFC 8259 number validation
  compensating for `dart/json-lexer`'s `escapeMode: 'none'` and permissive
  number pattern. Preserves `int` vs `BigInt` vs finite `double` (`1 != 1.0`).
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class JsonValueException`, zero payload
  reflection, cycle-safe `fromNative` (`Set.identity()`), `maxSourceBytes = 1048576`,
  `maxNestingDepth = 128`, `maxVisitedNodes = 100000`.
- Verified against the 36-case `code/specs/fixtures/json-value-v1/cases.json`
  neutral corpus, 5-Class Security Showcase, 200-case PRNG property test, and
  10,000-iteration fuzz loop.
