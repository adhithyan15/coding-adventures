---
category: Compiler / VM / language pipeline
---

# A Warrant model body must stay on its declaration line unless parentheses keep the lexer in continuation mode

While adding the bounded Torch embedding model, I formatted a `model` declaration
with `=` at the end of one line and the expression on the next. Warrant's lexer
emits a newline whenever the parenthesis depth is zero, so the parser saw the
declaration end before its body and reported `UnexpectedToken` on the signature.

Keep the expression on the declaration line, or wrap a continuation in
parentheses so the lexer remains inside the expression. Always run the actual
package Warrant parser on a new multiline form; visual indentation alone does
not make a model body continue.
