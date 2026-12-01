# coding_adventures_lisp_compiler

Lisp S-expression to bytecode compiler: source text (or a pre-parsed
AST from `lisp-parser`) in, a `CodeObject` (instructions, constants,
names) out. Handles special forms (`define`, `lambda`, `cond`,
`quote`), arithmetic/comparison operators, function calls with tail
call optimization, quoted data (cons chains, dotted pairs, nested
quotes), and jump patching.
