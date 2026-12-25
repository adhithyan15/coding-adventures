# grammar-tools (Go program)

A standalone binary for validating `.tokens` and `.grammar` files. This program
wraps the `grammar-tools` Go library behind a `cli-builder`-powered interface.

## Usage

```bash
./grammar-tools validate css.tokens css.grammar
./grammar-tools validate-tokens css.tokens
./grammar-tools validate-grammar css.grammar
./grammar-tools --help
```

## `relex:` sections (F12)

A `.grammar` file may carry an F12 `relex:` section, which lets a lazily
lexing parser re-read a token in another lexer mode (`REGEX from SLASH in
mode regex`). `validate` checks that its tokens exist and its modes are
groups in the `.tokens` file, and `compile-grammar` emits the rules into the
generated Go grammar. `compile-grammar-twig` refuses such a file (exit 1,
nothing written, `--force` or not): a Twig CST parser reads a token list
lexed up front, so it could not honour the section.

## Building

```bash
go build -o grammar-tools .
```

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | All checks passed |
| 1 | One or more validation errors, or an unsupported input (a `relex:` section given to `compile-grammar-twig`) |
| 2 | Usage error |
