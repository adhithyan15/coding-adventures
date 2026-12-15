# java/json-serializer

Writes JSON text from [json-value](../json-value) trees or plain Java objects.
This is "Package 2" of [D20 - JSON Ecosystem](../../../specs/D20-json.md).

No third-party dependencies (JDK 21 only); tests run on the in-repo
[test-bootstrap](../test-bootstrap) harness.

## Usage

```java
import com.codingadventures.jsonserializer.*;
import com.codingadventures.jsonvalue.*;

JsonValue v = JsonValues.parse("{\"name\":\"Alice\",\"tags\":[1,2]}");

JsonSerializer.serialize(v);
// {"name":"Alice","tags":[1,2]}

JsonSerializer.serializePretty(v);
// {
//   "name": "Alice",
//   "tags": [
//     1,
//     2
//   ]
// }

SerializerConfig cfg = SerializerConfig.defaults()
    .withIndentSize(1).withIndentChar('\t').withSortKeys(true).withTrailingNewline(true);
JsonSerializer.serializePretty(v, cfg);

// Straight from native Java objects (Map, List, String, Number, Boolean, null):
JsonSerializer.stringify(Map.of("a", 1));        // {"a":1}
JsonSerializer.stringifyPretty(List.of(1, 2));
```

| `SerializerConfig` field | default | meaning |
|---|---|---|
| `indentSize` | 2 | indent characters per level |
| `indentChar` | `' '` | `' '` or `'\t'` |
| `sortKeys` | `false` | sort object keys (UTF-16 order) instead of insertion order |
| `trailingNewline` | `false` | end the document with `\n` |

## Output rules

- Compact output has no whitespace; empty containers are always `[]` and `{}`.
- Strings: `"` `\` and U+0000..U+001F are escaped (`\b \f \n \r \t`, others as
  `\u00xx`); `/` is not. Valid surrogate pairs pass through; an unpaired
  surrogate (not encodable in UTF-8) is written as a `\uXXXX` escape.
- Integers print as digits. Decimals print the shortest round-trip text and
  always keep a `.` or exponent (`1.0`, `1.0e10`), so they parse back as
  decimals.
- `NaN` and infinities raise `JsonSerializerError`, as does nesting too deep for
  the stack.

## Where it fits

```
json-serializer   <- this package
json-value        <- JsonValue types, parse, fromNative / toNative
json-parser, json-lexer, lexer, parser, grammar-tools
```

## Development

```bash
bash BUILD    # gradle test check (runs the test-bootstrap TAP suite)
```
