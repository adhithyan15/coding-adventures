# java/json-value

Typed JSON values for Java: turns the generic AST produced by
[json-parser](../json-parser) into a small sealed hierarchy of immutable
records, and converts to and from plain Java objects. This is "Package 1" of
[D20 - JSON Ecosystem](../../../specs/D20-json.md); the writer half is
[json-serializer](../json-serializer).

```
text --JsonValues.parse--> AST --fromAst--> JsonValue --toNative--> Map / List / String / Long / Double / Boolean / null
                                               ^                          |
                                               +------- fromNative -------+
```

No third-party dependencies (JDK 21 only); tests run on the in-repo
[test-bootstrap](../test-bootstrap) harness.

## The types

```java
public sealed interface JsonValue
    permits JsonObject, JsonArray, JsonString, JsonNumber, JsonBool, JsonNull {}
```

| JSON | Java record | Notes |
|---|---|---|
| object | `JsonObject(Map<String, JsonValue> pairs)` | insertion-ordered, unmodifiable; a repeated key keeps its first position, last value wins |
| array | `JsonArray(List<JsonValue> elements)` | unmodifiable |
| string | `JsonString(String value)` | decoded text (no quotes, escapes resolved) |
| number | `JsonNumber(Number value)` | `Long`/`BigInteger` if the text had no `.`/`e`/`E`, `Double` otherwise (`1 != 1.0`) |
| boolean | `JsonBool(boolean value)` | `JsonBool.TRUE` / `JsonBool.FALSE` |
| null | `JsonNull()` | `JsonNull.INSTANCE` |

Because the interface is sealed, a `switch` over a `JsonValue` needs no
`default` and the compiler flags a forgotten case.

## Usage

```java
import com.codingadventures.jsonvalue.*;

JsonValue v = JsonValues.parse("{\"name\": \"Alice\", \"tags\": [1, 2.5, null]}");

if (v instanceof JsonObject o && o.get("name") instanceof JsonString s) {
    System.out.println(s.value());            // Alice
}

Object plain = JsonValues.toNative(v);        // LinkedHashMap{name=Alice, tags=[1, 2.5, null]}
JsonValue back = JsonValues.fromNative(plain); // equals v
Object direct = JsonValues.parseNative("[1, 2]"); // List<Long>
```

Native mapping: object to `LinkedHashMap<String,Object>`, array to
`ArrayList<Object>`, string to `String`, integer to `Long` (or `BigInteger`
when it does not fit), decimal to `Double`, boolean to `Boolean`, null to
`null`. `fromNative` also accepts any `Map` with `String` keys, any `List`,
`Object[]`, and the other primitive wrapper / `BigInteger` / `BigDecimal`
number types.

All failures raise the unchecked `JsonValueError`: invalid JSON (with
line/column when known), invalid numbers such as `01` or `1e`, raw control
characters or bad escapes in strings, out-of-range decimals such as `1e999`,
non-`String` map keys, unsupported native types, and nesting deeper than
`JsonValues.MAX_DEPTH` (128, the deepest the recursive grammar parser handles on a default 1 MB thread stack; a linear pre-scan rejects deeper text before parsing, and the limit also catches self-referential native data). Number literals longer than `JsonValues.MAX_NUMBER_LENGTH` (4,300 characters, CPython's default digit limit) are rejected before `BigInteger` sees them, since parsing digits costs quadratic time.

## Where it fits

```
json-serializer   <- writes JsonValue / native values as text
json-value        <- this package: AST -> JsonValue -> native
json-parser       <- grammar-driven parser (code/grammars/json/json.grammar)
json-lexer        <- grammar-driven lexer  (code/grammars/json/json.tokens)
lexer, parser, grammar-tools, directed-graph, graph
```

Note for maintainers: the Java `GrammarLexer` returns STRING tokens exactly as
written (quotes and raw escapes included), so quote stripping and escape
decoding happen here, in `JsonValues.fromToken`. The lexer's NUMBER pattern is
loose, so strict RFC 8259 number validation happens here too.

## Development

```bash
bash BUILD    # gradle test check (runs the test-bootstrap TAP suite)
```
