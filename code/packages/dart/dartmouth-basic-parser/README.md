# `coding_adventures_dartmouth_basic_parser`

Pure grammar-driven parser for 1964 Dartmouth BASIC producing concrete
`ASTNode` parse trees from the embedded 27-rule `dartmouth_basic.grammar`.

## API

- `DartmouthBasicParser(source, {options})`
- `DartmouthBasicParser.fromTokens(tokens, {options})`
- `parseDartmouthBasic(source, {options})`
- `parseDartmouthBasicTokens(tokens, {options})`
- `createDartmouthBasicParser(source, {options})`
- `createDartmouthBasicParserFromTokens(tokens, {options})`
- `loadDartmouthBasicParserGrammar()`

## 5-Class Security Showcase

1. **Input Size Cap (CWE-400)**: Rejects sources exceeding `maxSourceLength`
   (`1,048,576` UTF-16 code units) before invoking the lexer.
2. **UTF-16 Encoding Integrity**: Rejects lone high or lone low surrogates
   before tokenization (`invalidSurrogates`).
3. **Token & Stack-Exhaustion Guards (CWE-400/CWE-674)**: Rejects token streams
   exceeding `maxTokenCount` (`65,536`) and enforces
   `parenDepth + caretChain <= maxNestingDepth` (`128`) plus consecutive unary
   `MINUS` bounds so deep parentheses or right-recursive `2^2^2^...` chains fail
   fast before exhausting the call stack. `GrammarDepthExceededError` and
   `StackOverflowError` both map to `nestingTooDeep`.
4. **Zero Payload Reflection (Standing Rule #20)**: Closed
   `sealed class DartmouthBasicParseException` exposes 6 static, payload-blind
   variants without echoing caller source text, token values, or line/column
   metadata.
5. **Cross-Call State Isolation**: Token lists passed to `fromTokens` are
   wrapped in `List.unmodifiable`, and each `parse()` constructs a fresh
   `GrammarParser` instance so repeated parses never leak memoized state.
