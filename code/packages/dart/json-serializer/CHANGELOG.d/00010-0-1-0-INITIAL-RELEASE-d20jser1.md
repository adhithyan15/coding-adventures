## 0.1.0

- Initial Dart lane of `json-serializer` (`coding_adventures_json_serializer`,
  D20): compact and pretty RFC 8259 serializer (`serialize`, `serializePretty`,
  `stringify`, `stringifyPretty`) with validated `SerializerConfig`.
- Rejects `NaN`/`Infinity` and lone UTF-16 surrogates, keeps `/` unescaped,
  escapes `"`, `\`, `\b`, `\f`, `\n`, `\r`, `\t`, and control characters
  `0x00..0x1F` as `\u00xx`, and preserves empty `{}` / `[]` compactly.
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class JsonSerializerException`, zero payload
  reflection, `maxNestingDepth = 128`, `maxVisitedNodes = 100000`, and
  `maxOutputBytes = 4194304`.
- Verified against the 36-case `code/specs/fixtures/json-value-v1/cases.json`
  neutral corpus, 5-Class Security Showcase, 200-case PRNG round-trip property
  test, and 10,000-iteration fuzz loop.
