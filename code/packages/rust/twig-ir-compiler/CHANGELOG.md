# Changelog — twig-ir-compiler

## Unreleased — LP-2 (#21871)

- `tests/cst_walk.rs`: a struct-update expression names `rule_name` explicitly,
  because `GrammarASTNode` now implements `Drop` (no move out of its fields).
  Test-only; no behaviour change.

## Unreleased — #18474 re-review: imported name bytes; pre-pass test

- `MAX_IMPORTED_NAME_BYTES` (16 MiB) and `check_imported_name_bytes`, for
  `twig-module-driver`'s per-edge byte charge.
- Test `the_compiler_pre_pass_charges_generated_names_itself`: a
  `parse_to_ast` tree (never extracted) given to `Compiler::compile` is
  refused by the pre-pass's own charge, at the union *variant* that went
  over (line 125). One variant fewer compiles.

## Unreleased — #18474 security review: names, functions, driver budgets

### Added

- **Name and generated-name budgets** (from `twig-parser`, re-exported:
  `MAX_NAME_BYTES` 256, `MAX_GENERATED_NAME_BYTES` 1 MiB). `check_cst_items`
  is now public and also refuses a `NAME` token over 256 bytes, so a
  hand-built tree gets the lexer's rule. The pre-pass charges each record's
  and union variant's invented names (`twig_parser::generated_name_bytes`)
  before formatting one.
- **`MAX_FUNCTIONS_PER_MODULE` (2¹⁶)**, twig-vm's `MAX_PROFILED_FUNCTIONS` /
  `MAX_IC_FUNCTIONS`: the 65,537th function is a compile error, not a
  run-time refusal. `check_linked_functions` holds a linked program to it.
- **Driver budgets**, with the driver: `MAX_PROGRAM_SOURCE_BYTES` (4 MiB,
  `check_graph_source_bytes`) and `MAX_IMPORTED_NAMES` (2²⁰,
  `check_imported_names`).

### Fixed

- **Names of any length reached the pre-pass**, which formatted
  `{record}-{field}` per field: a 512 KB record name × 58,000 fields was
  about 30 GB, and `emit_record_def` built about 750 MB of 512 KB accessor
  names before the module budget tripped. Both are refused now.

### Tests

- `tests/budgets.rs`: the review's record through `compile_source` and
  `compile_typed_source`; a 256-byte name compiles and 257 is refused; a
  hand-built tree with a long name is refused by `compile_ast` and
  `Compiler::compile`; generated names at exactly 1 MiB compile and one
  byte more is refused through both source entry points; 65,536 functions
  compile and 65,537 are refused.
- `tests/cst_walk.rs`: the CST-only import contract allows the parser's
  CST-level budget items (never the `Program`-level
  `check_generated_names`), and now scans `src/budgets.rs` too.

## Unreleased — #18474: compile-time resource budgets

### Added

- **`src/budgets.rs`: five compile-time budgets**, each a public constant,
  each refusing with an ordinary `TwigCompileError` whose message starts
  with the budget's name (``registers per function exceeds the limit of
  65536 in function `main` ``) before anything reaches a backend:

  | Budget | Limit | Checked |
  |--------|-------|---------|
  | `MAX_SOURCE_BYTES` | 1 MiB | `compile_source`, `compile_typed_source`, before lexing |
  | `MAX_CST_ITEMS` | 2²⁰ | every `compile_ast*` entry point and `Compiler::compile`, iteratively, before `check_cst` |
  | `MAX_REGISTERS_PER_FUNCTION` | 2¹⁶ = 65,536 | each finished function: params + distinct non-param dests (vm-core's count) |
  | `MAX_IIR_INSTRUCTIONS_PER_FUNCTION` | 2¹⁸ = 262,144 | each finished function |
  | `MAX_IIR_INSTRUCTIONS_PER_MODULE` | 2²⁰ = 1,048,576 | running total as each function is admitted |

  Tree depth was already bounded (256, `check_cst` and
  `MAX_COMPILE_DEPTH`). The register budget is the frame limit of both
  VMs Twig runs on, twig-vm's `MAX_REGISTERS_PER_FRAME` and vm-core's
  `VMFrame::MAX_FRAME_REGISTERS`; twig-vm's and this crate's tests pin
  both. A breach names the function and points at the source of the
  instruction that went over, walking back past compiler-written
  (`SYNTHETIC`) instructions, else at the declaration.
- **`Compiler::admit_function`** is now the only way a function enters
  the module, so no function skips the checks.
- **`budgets::check_source`, `check_source_len` and
  `check_linked_instructions`** are public. `check_source_len` measures a
  file's size before it is read; `check_linked_instructions` holds a
  program linked from several modules (`twig-module-driver`) to the same
  2²⁰-instruction budget as one module, because the linker merges them
  into the one module the VM runs.
- `RecordView::pos` and `VariantView::pos` (crate-internal), so a record's
  or union's helper functions can be blamed on their declaration.
- `tests/budgets.rs`: every budget at its limit and one past it, plus the
  at-limit module through vm-core's `VMFrame::check_register_limit`
  (vm-core is a new dev-dependency, not a dependency).

### Fixed

- **A function too big for a VM frame compiled and failed at run time.**
  65,537 top-level `1`s compiled to a `main` of 65,537 registers, which
  twig-vm refused mid-run (`frame register count exceeds
  MAX_REGISTERS_PER_FRAME`). It is now refused at 65537:1.
- **A record of n fields lowered to ≈ n²/2 instructions with no limit.**
  Field *i*'s accessor walks *i* `cdr`s, so a 25 KB `(record P (f0 : int)
  … (f1999 : int))` compiled to 2,009,006 instructions in 7 s, and a
  250 KB one would have asked for 200 million. The module budget stops it
  after at most 2²⁰ instructions of work. Unions have the same shape.
- **Twig source had no size limit** on `compile_source` /
  `compile_typed_source`.

### Changed

- `tests/cst_walk.rs`'s `wide_and_or_compile_in_constant_stack` compiled
  `(and 1 … 1)` with 50,000 arguments: 150,000 registers, a program no VM
  could run. It now compiles 21,000 arguments (63,000 registers) on a
  256 KiB stack, a quarter of the old 1 MiB, and asserts that 50,000 are
  refused by the register budget, not by a stack overflow.

The IIR of every program under the budgets is unchanged: the checks only
read finished functions, and functions enter the module in the same order.

## Unreleased — #18453: `and` / `or` inside a lambda; `string<?` is a `bool`

### Fixed

- **`and` / `or` inside an anonymous lambda compile.** `free_vars` walked
  the head of every application as a name reference. `(and …)` / `(or …)`
  parse as applications, so their head looked like a free variable called
  `and` / `or`, and

  ```scheme
  (let ((f (lambda () (or "a" 1)))) (f))
  ; unbound name "or" captured by lambda
  ```

  failed to compile. The walk now skips the head of an `(and …)` /
  `(or …)` and still walks the arguments. An `and` / `or` in value
  position is still a name: `(let ((or 7)) ((lambda () (or #f or))))`
  captures the local `or`, and `((lambda () or))` with nothing bound is
  still an "unbound name" error. A new predicate,
  `cst::is_short_circuit_form` (and `ApplyView::is_short_circuit_form`),
  names the two heads. `compile_apply`, `free_vars` and the call-site
  string-evidence walk all ask it, so they cannot disagree. Every other special form is a lexer keyword with
  its own grammar rule, so it never parses as an application, and
  `free_vars` already handled it as syntax. As a side effect,
  `lambda_captured_globals` no longer counts a `(or …)` inside a lambda as
  a capture of a top-level value named `or`. Such a value now stays in a
  register when nothing captures it in value position.
- **`string<?` / `string>?` write their result as a `bool`.** The E4 fast
  path lowers them to a three-way `str_cmp [i64]` and then a `cmp_lt` /
  `cmp_gt` against 0. That comparison was emitted `[i64]` but recorded as
  `bool`, so a typed `mov` / `ret [bool]` read a register whose only
  writer claimed `i64`. It is now emitted `[bool]`, the same hint that
  `(< a b)` gets. `str_cmp` is a real three-way integer and stays `i64`.
  On x86-64 and AArch64 this hint selects the comparison's signedness
  (`cmp_lt_bool`). Those backends used to treat `bool` as unsigned, so they
  needed the matching fix in this change: there, `-1 < 0` would otherwise
  have been false (see their changelogs). The IR of the 826-program corpus
  changes in only the two programs that use `string<?` / `string>?`, by that
  hint. One of them is a
  `lang_matrix` program. The strengthened soundness check now finds 0
  problems across the corpus (it found 1 before).

### Not changed

- `str_eq` (`string=?`) is still typed `i64`. Its writer hint and its
  recorded type agree, so the soundness check has nothing to report. The
  wasm, JVM, CLR and BEAM validators all require an `i32` / `i64` result
  hint on `str_eq`, so a `bool` hint would be rejected by every backend.

### Tests

- `and_or_inside_a_lambda_compile_and_capture_nothing`,
  `and_or_arguments_inside_a_lambda_are_still_captured`,
  `a_local_named_and_or_is_captured_in_value_position`,
  `an_unbound_and_or_value_inside_a_lambda_is_still_an_error`,
  `string_order_result_is_written_as_a_bool` and
  `string_order_in_a_join_agrees_with_other_bools_only`. `free_vars` has
  three new unit tests for `and` / `or` heads, `and` / `or` in value
  position, and `lambda_captured_globals`.
- `JOIN_PROGRAMS` gains 7 programs with joins inside lambdas (nested joins,
  a lambda inside a lambda, and a lambda returned from a function) and 5
  `string<?` / `string>?` joins. `assert_registers_sound` now covers them.
  Before the fix, the lambda programs failed to compile and the `string<?`
  programs failed the typed `mov` / `ret` check.

## Unreleased — #18438: a top-level definition shadows a builtin

### Fixed

- **A user's top-level definition now beats a builtin of the same name
  everywhere.** Before, the call and value positions disagreed, and the
  typed fast paths trusted the builtin's name:

  ```scheme
  (define car 5) car (car p)              ; 5, but (car p) ran the builtin car
  (define (string-append a b) 5)
  (string-length (string-append "a" "b")) ; call string-append; str_len on 5
  (define (+ a b) "zz")
  (string-ref "abc" (+ 0 1))              ; str_index with a str index
  (define (f x) (string-length x)) (define (string-append a b) 5)
  (f (string-append "a" "b"))             ; evidence typed x : str
  ```

  `compile_apply` already called a user *function* before a builtin, but
  `unshadowed_apply`, the `can_compile_e4_*` and `is_syntax_static_e4_*`
  checks, and string-parameter evidence only excluded *locals*. So the
  user's function was called, while the code around it was typed as if the
  builtin had run. The VM's typed string ops check their operands and
  raised a `TypeError`. The native backends trust the hint, so there this
  was type confusion. A user *value* define named like a builtin lost in
  call position altogether.

  A new predicate, `Compiler::resolves_to_builtin(name, is_bound)`, is true
  only for a builtin that is neither a local nor a top-level definition
  (function or value define, record or union function, or extern). The
  `call_builtin` arm of `compile_apply` and every name-recognising fast path
  ask it. `unshadowed_apply` became the method `builtin_apply`, and
  `is_syntax_static_e4_string_expr` / `_index_expr` became methods so they
  can see the globals. A call to a value define named like a builtin now
  takes the indirect path (`call_closure` on its value), like any other
  value define. Redefining a builtin is not an error, as in Scheme.
- **`(and …)` / `(or …)` are no evidence about a user `and` / `or`.**
  Found in the security review. `collect_direct_string_call_evidence` counted
  `(and "x" "y")` as a direct call to a user `(define (and a b) …)` and
  typed its parameters `str`, although the special form never calls that
  function. The evidence walk now skips `and` / `or` heads, as
  `compile_apply` does. Test:
  `and_or_calls_are_no_string_evidence_for_a_user_and_or`. It failed
  before the fix.
- **Special forms are unchanged and now documented.** Keywords (`if`,
  `let`, `let*`, `lambda`, `define`, `quote`, `begin`, `match`, …) cannot
  be defined: that is a positioned parse error. `and` / `or` can be: the
  definition is what the name means as a value, but `(and …)` / `(or …)`
  stay the short-circuit forms.

### Changed

- **IR changes only for programs that define a builtin-named global.** Over
  an 826-program corpus (the 780 Twig program literals from the twig, twigc
  and lang-aot test sources, plus this change's 46 new programs), 28
  programs' IR changed relative to the base branch. Every one of them
  defines a global named like a builtin. The other 798 are byte-identical,
  including all 49 Twig programs in `lang-aot`'s `lang_matrix`. Of the 49
  corpus programs that define such a global, the 21 unchanged ones only
  call a user function by its name, which was already a `call`.

### Tests

- `BUILTIN_SHADOWING_PROGRAMS`: 31 programs, all run through
  `assert_registers_sound`. They are the issue's and comment's programs, a
  user function named like each name-recognised builtin (`string-append`,
  `string-length`, `substring`, `string-ref`, `+`, `-`, `*`, `/`, `<`, `=`,
  `car`, `cons`), user values named like builtins, string-parameter
  evidence through a shadowing definition, and uses before the definition,
  in a function body and in a lambda.
- `user_function_named_like_a_builtin_wins_in_both_positions`,
  `user_value_named_like_a_builtin_wins_in_both_positions`,
  `typed_fast_paths_do_not_trust_a_shadowing_definition`,
  `string_param_evidence_ignores_a_shadowing_definition` and
  `extern_named_like_a_builtin_is_not_typed_as_the_builtin` pin the IR
  shape. `unshadowed_builtins_keep_their_fast_paths` is the control: only
  the shadowed name loses its fast path.
- `and_or_stay_special_forms_when_defined` and
  `keyword_special_forms_cannot_be_defined` pin the special-form behaviour.
- Five of these tests failed before the fix. The other four (both-positions
  for functions, the control and the two special-form tests) pin behaviour
  that was already right.

## Unreleased — #18448: join temporaries take the consensus of every writer

### Fixed

- **`and`, `or` and `match` no longer type their result with the last
  path's type.** Each of them is a *join*: several paths `mov` a value into
  one temporary register, and the rest of the program reads that register
  without knowing which path ran. `emit_move` recorded the source's type on
  the destination at every `mov`, so the temporary ended up typed with
  whichever path was compiled **last**. A typed op then read a value of
  another kind:

  ```scheme
  (+ (or (< 1 2) 5) 1)                                  ; add [i64] on #t
  (let ((s (or (< 1 2) "abc"))) (string-length s))      ; str_len on #t
  (union T (A (v : int)) (B))
  (let ((s (match (A 1) ((A v) 7) (_ "abc")))) (string-length s))   ; str_len on 7
  (define c #t) (and c 5)                               ; typed bool, holds 5
  ```

  The VM's typed string ops check their operand and raised a `TypeError`;
  the native and LLVM backends trust the hint, so there it was type
  confusion — memory-unsafe for `str_len` / `str_index`.

  A join temporary's type is now the **consensus** of all its writers: the
  common type if every writer agrees on a concrete one, otherwise none. Every
  writer counts, including the ones with no source expression of their own:
  the `#f` of `and`'s short-circuit path, the test value `or` returns when it
  is truthy, and the `nil` a `match` starts from in case no arm matches.

  | join                       | writers                    | type before | type now |
  |----------------------------|----------------------------|-------------|----------|
  | `(or (< 1 2) 5)`           | `bool`, `i64`              | `i64`       | none     |
  | `(and c 5)`                | `i64`, `bool` (`#f`)       | `bool`      | none     |
  | `(match 5 (x 1))`          | `ref<LispyPair>`, `i64`    | `i64`       | none     |
  | `(and (< 1 2) (< 2 3))`    | `bool`, `bool`             | `bool`      | `bool`   |
  | `(or 1 2)`                 | `i64`, `i64`               | `i64`       | `i64`    |
  | `(match 5 (_ nil))`        | `ref<LispyPair>` ×2        | `ref<LispyPair>` | `ref<LispyPair>` |

  When the paths agree, nothing changes, so `(+ (or 1 2) 3)` keeps its
  typed `add` and `(if (and (< a b) (< b c)) …)` its `bool` test.

### Changed

- **One consensus helper for all four joins.** `compile_if` already
  computed a consensus for its two arms by hand. That logic is now a small
  `JoinType` fold plus two `FnCtx` methods, used by `if`, `and`, `or` and
  `match` alike: `emit_join_move` emits a path's `mov` (still carrying the
  source's type, which is true for that path) and counts its type, and
  `settle_join` records the consensus — or clears the type — once the last
  writer is in. `if`'s IR is byte-identical.
- **IR changes only where the paths disagree.** Over a 780-program corpus
  (every Twig program literal in the twig, twigc and lang-aot test sources),
  47 programs' IR changed relative to the base branch, and every one of
  them has a join whose writers disagree; the other 733 are
  byte-identical. In the changed programs, a typed op on the join result
  becomes the dynamic builtin (`add` → `call_builtin "+"`, `str_len` →
  `call_builtin "string-length"`), a typed `mov` / `ret` / call / return
  type becomes `any`, and a `let` that used to alias a `str`-typed join as
  an E4 string binding now copies it into its own register with
  `mov [any]`. Of the 49 Twig programs in `lang-aot`'s `lang_matrix`, 47
  are byte-identical. The two union `match` rows,
  `(match (Some 42) ((Some v) v) ((None) 0))` and
  `(match (None) ((Some v) v) ((None) 42))`, now return `any` instead of
  `i64`. Their writers are `nil` (`ref<LispyPair>`), the boxed field `v`
  (`ref<any>`) and an `i64` literal, so `i64` was wrong whenever the `Some`
  arm ran. Only the final `ret`'s hint and `main`'s return type change; the
  backends' boxing passes (`dyn_repr`, `dyn_repr_structural`) already pick
  the exit coercion from the returned register's representation, not from
  that hint.

### Tests

- `JOIN_PROGRAMS`: 23 programs whose join writers disagree. They are the
  issue's programs plus variants: `or` nested in `and` and `and` in `or`,
  a wrong type escaping through a function's return type, a `match` whose
  arms agree but whose `nil` initialiser does not, and `#f` short-circuit
  paths. Each one goes through `assert_registers_sound`, and every one
  failed before the fix.
- `assert_typed_ops_sound` now also checks a typed `mov` or `ret`: its hint
  is a claim about the register it reads. Without this, a wrong join type
  that flowed through a `let` (`mov s ← _or [str]`) or a function return
  went unnoticed, because the typed op only saw the binding register's
  single, consistent writer.
- `disagreeing_join_falls_back_to_the_dynamic_op` checks that the typed op is
  gone and that `main` returns `any`. `agreeing_join_keeps_its_type` checks
  that `and` / `or` / `match` whose paths agree keep `bool`, `i64`, `str` or
  `ref<LispyPair>` and their typed ops. That second test is a guard against
  over-pessimising the IR, so it passed before the fix too.
- `twig_typed_match_wildcard_accepted_by_every_backend` now asserts that
  `(match 1 (_ 42))` returns `any`, and its comment says why.

## Unreleased — #18439: every binding owns its register

### Fixed

- **A nested binding with the same name no longer overwrites the outer
  one.** A local's IIR register was its source name, so every binding of a
  name shared one register. An inner `let` / `let*` / lambda / `match`
  binding wrote over the outer binding, and the outer value was gone when
  the inner scope ended:

  ```scheme
  (define (f x) (begin (let ((x 5)) x) x)) (f 1)                ; 5, now 1
  (define (f helper) (begin (let ((helper (lambda (x) 0))) (helper 1))
                            (helper 2)))                         ; called the inner lambda
  ```

  Through E4 aliases this was type confusion, not just a wrong value: in
  `(let* ((x "abc") (y x) (x 5)) (string-length y))` and
  `(define (g x) (let ((y x)) (let ((x 5)) (string-length y)))) (g "abc")`,
  `y` read register `x`, which held 5, and the native backends trusted the
  `str_len`'s `[str]` hint. The VM raised a `TypeError`.

  `FnCtx` now keeps a **name → stack of registers** map (`scope`) instead of
  the `locals` set and the `local_aliases` map. Every binder pushes onto it
  and pops on scope exit: top-level and lambda parameters, closure captures,
  `let`, `let*`, `match` variant fields and `match` binding arms. Every
  reader resolves through `FnCtx::lookup`: `compile_var_ref`, the
  call-position check in `compile_apply`, the E4 checks
  (`is_known_value_type`, `is_known_main_value_type`, `unshadowed_apply`)
  and lambda captures. An E4 string binding pushes its producer's register,
  so an alias is just a stack entry.
- **Closure captures read the alias register.** `alloc_closure` passed the
  raw register named after each captured variable and ignored aliases, so
  `(let ((s (string-append "a" "b"))) ((lambda () s)))` captured register
  `s`, which nothing had written. Captures now pass `lookup(name)`.
- **Register names are collision-free.** The first binding of a name in a
  function keeps the name as its register; any later binding, nested or
  sibling, gets `__r{n}_{name}`. A new per-function `claimed` set holds
  every register handed out (parameters, bindings, temporaries). A binding
  takes its own name only if it is free, a rebinding skips any taken
  `__r{n}_{name}`, and `fresh_var` skips a temporary name that a user
  binding already holds. So `(define (f _r1) (+ (g) (string-length _r1)))`
  no longer overwrites the parameter `_r1` with `(g)`'s result. This does
  not rely on #18444 reserving the `__` prefix.
- **Duplicate parameter names** (`(define (f x x) x)`) get distinct
  registers, and the body reads the last one, as before.

### Changed

- **The `shadow` / `unshadow` write-counter machinery from #18435 is
  removed.** It existed because bindings shared registers: at scope exit it
  had to decide whether a nested binding had overwritten the register an
  outer type fact described. Now every binding register has exactly one
  writer, so the type recorded at that write is true for the register's
  whole life, and a scope exit is a plain `pop_binding`. `OuterBinding`,
  `FnCtx::writes`, `write_count`, `shadow` and `unshadow` are gone.
- **Sound typed ops come back.** Four #18435 follow-up tests asserted *no*
  `str_len`, because the old fix could only forget the outer `str` type.
  Each program's `(string-length x)` reads the `str` parameter, whose
  register is now never overwritten, so the typed `str_len` is emitted and
  sound. The tests now assert both: the fast path fires and every typed op
  is sound.

### Tests

- 8 new IR-shape tests, including `SHADOWING_PROGRAMS`: every program from
  #18439, nested lambdas capturing a shadowed name, `match` shadowing a
  parameter (binding arm and variant field), recursion through shadowed
  names, and the #18435 review programs. Two whole-IR checks run on them:
  `assert_typed_ops_sound` (every register a typed op reads is only ever
  written with that kind) and `assert_binding_registers_written_once`
  (only `if` / `and` / `or` / `match` join temporaries have several
  writers). All 8 failed before the fix. twig-vm runs the same programs
  end to end.
- **IIR diff.** Over 728 Twig programs harvested from the twig, twigc and
  lang-aot test sources (including all `lang_matrix` Twig programs), 679
  compile to byte-identical IIR to `origin/main`. Of the 49 that differ, 14
  differ only because of #18435 and are identical to this branch's base, 29
  bind a name more than once, and 6 are the alias-capture and
  user-names-like-temporaries test programs. All 49 are shadowing test
  programs. Run over the same corpus, the (flow-insensitive)
  `assert_typed_ops_sound` check flags 18 programs on `origin/main`, 3 on
  the #18435 branch (one a real temporary-name collision) and none now; 31
  programs had a binding register with several writers before, none now.

## Unreleased — #18435: lexical scope wins in call position

### Fixed

- **A local now shadows a global, extern or builtin of the same name in
  call position.** `compile_apply` used to check `fn_globals` (top-level
  functions and externs) and then `BUILTINS` *before* looking at the lexical
  scope. So in

  ```scheme
  (define (helper x) (* x 100))
  (define (f helper) (helper 1))
  (f (lambda (x) (+ x 1)))
  ```

  `f`'s body compiled to `call helper`, the global function, and the program
  returned 100 instead of 2. Value position (`compile_var_ref`) was already
  correct. Call position now checks `FnCtx::locals` first. A parameter,
  `let`/`let*` binding, lambda parameter or `match` binding is called with
  `call_closure`. The shadowed global's return type and parameter types are
  no longer stamped on the call.
- **Lambda captures.** `compile_anonymous_lambda` passed `free_vars` every
  global and builtin name as "never free". A lambda that used an enclosing
  local named like a global, as in
  `(define (mk helper) (lambda (y) (helper y)))`, therefore did not capture
  the local and called the global. Names bound in the enclosing scope are
  now removed from that set, so they are captured.
- **E4 string fast paths.** `can_compile_e4_string_expr`,
  `can_compile_e4_index_expr` and the `(string-length (string-append …))`
  fold recognised builtins by name only. A local named `string-append`
  (or `substring`, `string-length`, `+`) could be lowered to `str_concat` and
  the other typed string ops. They now use a new `unshadowed_apply` helper,
  which ignores a call whose head is lexically bound.
- **`main` direct-call string evidence.** The pre-pass that seeds
  unannotated parameters as `str` (`collect_main_direct_string_call_evidence`
  and `is_syntax_static_e4_{string,index}_expr`) now tracks the names bound by
  enclosing `let`/`let*` forms. A call to a shadowing `let` binding is no
  longer counted as evidence about the global function of the same name.
- **Value-global type facts.** `is_known_main_value_type` ignored a `let`
  binding that shadowed a typed value-global. So
  `(define s "HELLO") (let ((s 5)) (string-length s))` lowered to `str_len`
  on the integer. It now defers to the local.

### Fixed (security review follow-up)

- **Call-site string inference is now sound.** It used to look only at
  direct calls in `main`. Lambda and `match` bodies, other function bodies,
  and value-position uses were not seen. So each of these programs typed
  `x : str`, lowered `strlen`'s body to `str_len`, and then passed it an
  integer:
  - `(strlen "abc") (let ((strlen strlen)) (strlen 5))`
  - `(define (g) (strlen 5)) (strlen "abc") (g)`
  - `(define h strlen) (h 5)`

  Each one is type confusion on the AOT backends.
  `collect_direct_string_call_evidence` (renamed from
  `collect_main_direct_string_call_evidence`) now walks every function body,
  lambda and `match` arm in a new `EvidenceMode::Elsewhere`, which can only
  weaken evidence. It also marks a function `Conflict` when the function is
  used as a value (an escape). Only direct
  calls in `main` can establish `str`.
- **Scoped type facts no longer leak.** `compile_let`, `compile_let_star` and
  the two `match` binding paths restored `locals` and (for `let`) the E4
  aliases, but never `var_types`. So in
  `(define (f x) (begin (let ((x (string-append "a" "b"))) x) (string-length x)))`
  the outer `(string-length x)` lowered to `str_len` on the integer
  parameter. In the other direction, an inner binding inherited the outer
  binding's type and alias. An inner `(car l)` kept an outer `i64`, so
  `(+ x 1)` became a typed `add`. An inner `s` bound to 5 still read the outer
  string's alias.

  New `FnCtx::shadow` / `FnCtx::unshadow` helpers fix this. A binding now
  starts with no type or alias. When the scope ends, the outer meaning comes
  back. Same-name locals still share one register, which is tracked
  separately, so `unshadow` keeps a type only when the register still holds
  a value of that type. Otherwise it drops to `any`.
- IIR is byte-identical to `origin/main` for all 49 Twig programs in
  `lang-aot`'s `lang_matrix` and for about 430 other Twig programs taken from
  the test sources of the twig and lang-aot crates. Only the new shadowing
  test programs change.

### Fixed (second security re-review)

- **`unshadow` could restore a type the register no longer held.** This was
  a regression from the first follow-up. The first version treated an outer
  alias as proof that register `name` was never written. But a nested
  same-name binding (a `mov`, a `str_const` or a `match` arm) writes that
  register. So in
  `(define (g x) (let ((x (string-append x "b"))) (let ((x 5)) x)) (string-length x))`
  the `str` type came back on a register holding 5, and the call lowered to
  `str_len`. The same happened through a `match` arm, through `let*`
  rebinding a `str` parameter, and in
  `(let ((y (let ((x 5)) x))) (string-length y))` under an outer string `x`.

  `FnCtx::emit` now keeps a per-register write counter, and `shadow` records
  it. If the counter has moved when the scope closes and the name has an
  outer binding, the type becomes `any`. If the counter has not moved, the
  outer type is restored. If the counter moved but the name has no outer
  binding, the register's current type is kept, so `(let ((x 1)) x)` still
  returns a typed `i64`.

  `var_types` now describes registers only: alias bindings no longer record
  `str` under the alias name, and `is_known_value_type` resolves an alias to
  its target register. So `(let ((y x)) (let ((x 5)) (string-length y)))`,
  where `y` aliases the `str` parameter register `x`, no longer reaches
  `str_len`. That register's type is updated when it is overwritten.
- **Module code gets no call-site string inference.** The export-only
  conflict rule missed the module driver, which registers every module's
  function names, private ones included, as externs of every other module.
  So a private `strlen` in `lib.tw`, called only with `"abc"` there, got
  `x : str`, and `main.tw`'s `(strlen 5)` reached `str_len`.
  `infer_main_direct_string_param_types` now returns early for any program
  with a `(module …)` declaration or with externs registered by
  `with_extern_fns` (tracked by a new `has_externs` flag). The export rule
  is subsumed by this and removed. This does not rely on #18437: the repro
  also works through an exported function.
- The IIR diff was re-run over 505 harvested programs, including all 49
  `lang_matrix` Twig programs. Only the 22 shadowing test programs differ
  from `origin/main`.
- **Third review: keep a register's type only after its first-ever write.**
  "Rewritten, no outer binding ⇒ keep the current type" was unsafe. A scope
  can return its named register (`(let ((x "s")) x)`) for use after the name
  is out of scope. A later sibling binding of the same name, possibly in an
  `if` branch that never runs, then stamped its own type onto that register.
  For example, `(+ (let ((x "s")) x) (if c (let ((x 1)) x) 3))` became a
  typed `add` on `"s"`. `unshadow` now keeps the type only when the count
  recorded at `shadow` time is 0; otherwise the type is `any`.
  `(let ((x 1)) x)` still returns an `i64` register. Three new tests cover
  the review's programs and all failed before the fix; a fourth guards the
  `i64` return. The re-run IIR diff over 508 programs changes only the 25
  shadowing test programs.

### Docs

- The README's apply-site table now lists the lexical row first. Its stale
  last row, `call_builtin "apply_closure"`, now reads `call_closure`, which
  the compiler has emitted since LANG34. TW00 gains a
  "Name resolution: lexical scope wins" section.

### Tests

- 15 new IIR-shape tests in `src/lib.rs`. They cover a parameter, a `let`,
  a `let*`, a lambda parameter and a `match` binding shadowing a global. They
  also cover a captured shadowing parameter in call and value position, the
  global call coming back after the `let` ends, the return type not being
  inherited, an extern, a builtin, the E4 string builtins, both evidence
  pre-pass cases and a shadowed typed value-global. All except the
  scope-exit control failed before the fix.
- 12 more tests for the follow-up fixes (11 failed before them; the
  `str` control passes either way). Six cover string-parameter
  inference: a `let`/`let*` alias, a call in another function body, a
  `define` alias, calls in a lambda and a `match` arm, a function passed as
  an argument, and an exported function. Five cover scope type leaks: after a
  `let`/`let*` and after a `match` arm, a literal `let`, an inherited outer
  `i64`, and an inner binding hiding an outer alias.
- 7 more tests for the second re-review, all failing before it:
  - review programs A and B
  - a `match` arm over an aliased outer binding
  - `let*` rebinding a `str` parameter
  - an alias whose target register is overwritten (two shapes)
  - module code with a `(module …)` declaration
  - code compiled with externs
- End-to-end runs of the same programs are in `twig-vm`'s dispatch tests
  (the example from the issue now returns 2). The imported-function case is
  in `twig-module-driver`.
## Unreleased — security review: the whole `__` namespace, and unspellable temporaries

- **Every name beginning with `__` is now reserved** (new `RESERVED_NAMESPACE = "__"`), not only the listed prefixes. A parameter or `let` name is an IIR register, and the compiler and the passes after it invent registers in the same function: twig-aot's `__aot_str{n}_len` (the byte count it hands the runtime's print), closure_heap's `__clo_*`, dyn_repr's `__truthy_*` / `__unbox_*`, iir-to-llvm's `__<hint><n>` SSA names. Listing each prefix is whack-a-mole, so the namespace is reserved, as C reserves `__` identifiers. `RESERVED_PREFIXES` also names `__gc_`, `__aot_` and `__clo_` (seven entries) so errors name the owner; `reserved_prefix` returns the most specific listed prefix, else `"__"`. Behaviour change: a program that used a `__` name of its own (none in this repo) is now refused.
- **The compiler's temporaries and labels are unspellable.** `fresh_var` names a temporary `__t{n}_{what}` (was `_{what}{n}`) and `fresh_label` a label `__l{n}_{what}` (was `_{what}{n}`). The old names could be spelled by a program, and collided: `(let ((_n2 40)) (+ _n2 2))` wrote the literal `2` into the program's `_n2` and computed 4 on every column; `(define (f _n1) (+ _n1 2)) (f 40)` likewise; and a parameter `_else1` met the label `_else1` in LLVM's single `%` namespace (clang: "'%_else1' is not a basic block"). The `__t<digit>` / `__l<digit>` shape ending in a letter also cannot meet a later pass's generated name (iir-to-llvm's end in a digit). An unspellable *character* was ruled out because LLVM already uses `.` for its own derived names (`%x.slot`) and quotes `%`, `#`, `@`.
- Tests: `tests/reserved_names.rs` `generated_register_names_cannot_be_spelled` and `a_let_named_like_an_old_temporary_keeps_its_value`; the prefix-table test covers the namespace.

## Unreleased — reserved `__lambda_` and `__twig_` prefixes

- `RESERVED_PREFIXES` adds `__lambda_` and `__twig_` (now `["__lisp_", "__dyn_", "__lambda_", "__twig_"]`). Two programs found by security review compiled and then misbehaved on native x86-64. In `(define (__twig_print_i64 n) 0) (begin (print 5) 0)`, `print`'s runtime call was linked to the program's function, so nothing was printed. In `(define (__lambda_0 y) (+ y 50)) … (g (lambda (y) (+ y 1)))`, the lifted lambda became a second `__lambda_0` and the closure called the program's function: exit 120 instead of 57. Both are now a `TwigCompileError` at the name.
- Lifted lambdas keep the `__lambda_N` names. Reserving the prefix was chosen over a generated name with a character `NAME` cannot contain, because no such character is legal unquoted in every backend's symbols (JVM method names, LLVM identifiers, ilasm). The reasoning is in `reserved_names.rs`.
- `tests/reserved_names.rs`: `runtime_and_lambda_names_are_reserved` (both repros, plus a bare reference to `__lambda_0`) and `a_lifted_lambda_is_the_only_function_with_its_name`; the prefix-table test is updated.

## Unreleased — LANG83 PR7f-2 security review — reserved name prefixes

- A program may no longer define, bind or reference a name beginning with `__lisp_` or `__dyn_` (ASCII case ignored, each `/`-separated segment checked): `Compiler::compile` refuses it with a `TwigCompileError` at the name's position, right after `check_cst`. Those prefixes name the functions the lowering passes add to the module (`__lisp_equal`, `__lisp_exit_code`, the inline-rule markers `__lisp_truthy` / `__lisp_not`, `__dyn_list_*`, `__dyn_call_closure`) and the C runtime's `__dyn_*` symbols, which the passes recognise by name: `(define (__lisp_equal a b) 42)` used to stand in for `equal?`, and `(define (__lisp_not x) 0) (__lisp_not 5)` was silently compiled as Lisp's `not`. Quoted symbols (`'__lisp_x`) are data and stay allowed.
- New `src/reserved_names.rs`; `RESERVED_PREFIXES` and `reserved_prefix` are exported. New `tests/reserved_names.rs` covers both repros, the `__dyn_` prefix, every binding position, case, symbols and look-alike names.

## Unreleased — LANG83 PR7f-1 — the dynamic-value primitives, under neutral names

- Tests that pin that a quote literal emits no runtime symbol call and that an empty program emits no nil call check the LANG83 PR7f names (`dyn_symbol`, `dyn_nil`) as well as the old ones. The compiler is unchanged.

## Unreleased — LANG84 phase 4b — `IIRModule::release`

- Every `IIRModule { .. }` struct literal (code, tests and doc examples)
  names the new `release: None` field from interpreter-ir (LANG84 phase 4b). No
  behaviour change: backends do not read the field.

## 0.46.0 - Unreleased - LANG84 decision 6: the compiler walks the `GrammarASTNode` CST

LANG84's rule is that the IIR compiler walks the parse tree: no hand-written
code may lift the CST into an owned, typed AST before IIR compilation. Up to
0.45 this crate lowered `twig_parser::Program`, which `twig_parser::parse`
builds by running `ast_extract.rs` over the `GrammarParser` output. The
compiler's only input is now the `GrammarASTNode` from
`twig_parser::parse_to_ast`.

### Fixed (security review)

- **A wide `(and …)` or `(or …)` no longer overflows the stack.**
  - `compile_and` and `compile_or` used to call themselves once per argument.
  - The number of arguments is not limited by the parser's nesting limit or by `MAX_COMPILE_DEPTH`.
  - So a 40 KB `(and 1 1 … 1)` with about 20,000 arguments aborted the process.
  - Both are now a two-pass loop over the arguments, collected once.
  - Stack use stays constant however many arguments there are, and the work grows linearly. Under the borrowed `Exprs` cursor this rewrite introduced, it would otherwise have grown quadratically.
  - The emitted IIR is byte-identical to the recursive lowering.
  - The stale comment claiming the depth counter bounded this recursion is corrected.
  - New test `wide_and_or_compile_in_constant_stack`: 50,000 arguments on a 1 MiB thread.

### Changed (breaking)

- **New CST entry points.** `compile_ast(&GrammarASTNode, name)`,
  `compile_ast_with_externs(…, externs)` and
  `compile_ast_with_externs_and_globals(…, externs, globals)` replace
  `compile_program`, `compile_program_with_externs` and
  `compile_program_with_externs_and_globals`, which took a `&Program` and are
  removed. `Compiler::compile` now takes the CST too. `compile_source` is
  `parse_to_ast` + `compile_ast`. `compile_typed_source` keeps its signature.
  The only in-workspace caller, `twig-module-driver`, moves to
  `compile_ast_with_externs_and_globals` in the same change.
- **`free_vars` is crate-private.** It took a `&twig_parser::Lambda`; it now
  takes a CST lambda view. Nothing outside the crate used it.

### Added

- **`src/cst.rs` — borrowed views over the CST.** `ExprNode` is a `Copy`
  handle on an `expr` node. `ExprNode::kind` classifies it one level deep
  (`IntLit`, `If`, `Let`, `Apply`, `Match`, …) and returns its children as
  further unclassified handles. `Exprs` is a lazy cursor over a node's `expr`
  children. `LambdaView`, `DefineView`, `MatchView` and the others answer one
  question about one node. Nothing owns or builds a tree. The views also
  expand the sugar the extractor used to expand: `'x` and `(quote x)` are one
  `SymLit`, and `(define (f x) …)` and `(define f (lambda (x) …))` are one
  top-level lambda. Every view reports the same source position the typed AST
  stored, so source maps are unchanged.
- **`check_cst` (public) — `src/check_cst.rs`.** A validation pass that
  mirrors `ast_extract.rs` line for line, with construction stripped out.
  It rejects the same trees, with the same `TwigParseError` messages and
  positions, in the same depth-first order: non-`program` root, malformed
  nodes, i64 overflow (literals and type expressions), `(typed bogus)`,
  multi-expression value `define`, oversized `(Member …)` sets, `->` without an
  annotation, and nesting past `twig_parser::MAX_AST_DEPTH`. `compile_ast`
  reports these as `parse error: …`, exactly as `compile_source` did.
- **`tests/cst_walk.rs` (16 tests).** Source checks prove that no file under
  `src/` names the typed AST (`extract_program`, `ast_nodes`, `Program`,
  `Expr`, …). The only items the compiler may import from `twig_parser` are
  `parse_to_ast`, `TwigParseError`, `MAX_AST_DEPTH` and
  `check_membership_int_count`, and the only checker entry points it may use
  are `check_cst_with_globals`, `TwigKind` and `type_check_source`. The file
  also covers the `compile_ast*` entry points, checks that `check_cst` and
  `extract_program` give identical errors on hand-built malformed trees
  (including a tree 512 levels deep), and tests sugar equivalence and the
  type gate.

### Type information (the TW05-B gate)

The compiler never consumed type-checker output keyed to typed-AST nodes.
For `(typed lenient|strict)` modules it only read `TypeCheckResult::ok` and
the diagnostics, which are keyed by `(line, column)`. It now passes the
checker the CST through the new `twig_type_checker::check_cst_with_globals`
(twig-type-checker 0.10.0) and still reads back only those position-keyed
diagnostics. Strict errors stop compilation, lenient errors are printed as
warnings, and nothing the checker computes feeds IIR emission. The checker
still lifts the tree into its own typed AST internally. Whether TW05-B itself
should walk the CST is LANG84 open question 2, and that is outside this crate.
`compile_typed_source` (LANG50) already consumed the checker's span-keyed
`AnnotatedNode` hints and is unchanged.

### Verification: IIR identity

- **Corpus.** The old and new pipelines were run on 7,343 inputs, comparing
  the `Debug` dump of the result. The inputs were every Rust string literal in
  the twig crates, `lang-aot`, `jit-loader-macos` and `iir-coverage`, every
  `.tw` file in the repo, and about 50 hand-written edge cases. Each input went
  through `compile_source`, `compile_typed_source`, and the externs/globals
  entry point (with unbound names fed back as externs until the input
  compiled). All 22,029 results were byte-identical, compiled modules and
  error values alike, with one exception. In 4 inputs the old harness's
  `twig_parser::parse` step raised an extractor error, and `compile_ast` now
  raises the same message at the same position as a `parse error: …`.
  Successful compiles: 623 via `compile_source`, 613 via
  `compile_typed_source` and 3,573 via the externs path.
- **Mutation fuzz.** Every parseable input was mutated 40 times: nodes
  removed, duplicated, swapped or renamed, positions dropped, and token types
  and values changed. Across the resulting 143,480 hand-built trees,
  `check_cst` and `extract_program` returned the same `Result`. On the 42,704
  trees the extractor accepted, the old and new compilers produced
  byte-identical results (11,537 compiled; the rest errored with identical
  errors). There were no panics.

These harnesses were temporary and are not committed.

## [0.45.1] — 2026-09-15 (VM-041 follow-up — union-variant `box` no longer interleaves `alloc`/`field_store`)

`emit_union_def`'s per-field cons-cell construction now emits the field's
`box` op **before** the `alloc` that allocates its cons cell, instead of
after. Previously the order was `alloc`, `box`, `field_store`, `field_store`
— now it is `box`, `alloc`, `field_store`, `field_store`.

Why: `iir-to-beam`'s cons-cell fusion (`alloc` + `field_store` + `field_store`
→ one BEAM `put_list`) only recognizes the three instructions when they are
textually adjacent (a `[idx]`/`[idx+1]` look-ahead peek, not a general scan).
The interleaved `box` broke that adjacency, so every Twig `match`/`union`
program failed BEAM lowering with `UnsupportedOp { function: "Some", op:
"field_store: found outside of alloc+field_store+field_store pattern" }` —
confirmed by direct IIR inspection (dumping the synthesized `Some`
constructor's instruction list) to be the exact, and only, interleaved shape.

`box` reads only the field value passed to the constructor; it has no data
dependency on the freshly allocated cell register `alloc` produces, so
reordering the two instructions changes no semantics on any backend — this
mirrors the SAME function's tag/head cons cell a few lines below, which
already computed its `box` before its own `alloc`. Proven by a new test,
`union_constructor_alloc_immediately_followed_by_its_two_field_stores`
(`tests/backend_compat.rs`), which asserts every `alloc ref<LispyPair>` in
the `Some` constructor is immediately followed by its two matching
`field_store`s; the existing `union_constructor_boxes_tag_and_fields` test
(unaffected by the reorder) continues to pass. See `lang-aot`'s CHANGELOG for
the full-pipeline real-`erl` proof (`twig_beam_match_union`) and
`code/specs/LANG-VM-NON-ALGOL-BACKLOG.md`'s VM-041 section for the complete
investigation.

## [0.45.0] — 2026-07-14 (LANG-FULL E6d-6b — union `match` runs on the tagged backends)

`emit_union_def` now stores a variant's **tag and each field boxed** — a `box`
op on the tag const and on each field value before the `field_store` that writes
it into the variant's cons chain.

Why: `match` reads a variant's tag + fields back as **boxed** `DynValue`s (the
tag via the dynamic `=`, which unboxes; the bound field flows into an `any`
context that `unbox`es). The constructor previously stored them as **raw** words.
On the structural backends (Wasm/Jvm/Clr) the `int → any` call boundary boxes, so
the raw store still round-tripped; on the **tagged** backends (native/LLVM,
`any` = raw i64) nothing boxed, so `match (Some 42)` gave `unbox(42) = 5` and
`match (None)` gave `unbox(raw tag 1) = 0` — the second variant never matched
(segfault). Boxing in the constructor makes the stored word a proper `DynValue`
on the tagged backends (`n << 3`); on the structural backends `box` of an
already-boxed value is the identity, so their round-trip is unchanged.

Run-verified exit 42 on **NativeAot + Llvm + Wasm** (new `lang-aot`
`e6d6b_union_match_tagged` integration test); the two union matrix cells regain
`[NativeAot, Llvm, Wasm, Jvm]`. Records are untouched (their accessor returns the
field with the same rawness it was stored — no box/unbox mismatch). Clr is still
omitted from the union cells: the CIL backend rejects the predicate name `Some?`
as an illegal identifier — a separate name-quoting gap (E6d-6c, the CIL twin of
`iir-to-llvm`'s `llvm_fn_ident`).

## [0.44.0] — 2026-07-13 (LANG-FULL E6d-6 — `match` variant tag is a typed i64 const)

`compile_match` now emits each variant's discriminant tag constant with type_hint
`i64` instead of `"any"`. It is a raw compile-time integer, not a boxed lisp
value; typed `"any"`, the shared `lower_dynamic_arith` pass treated it as boxed
(`is_boxed("any")`) and emitted a bogus `unbox` on it, so the tag comparison in a
`(match …)` trapped on WASM (`i31.get_s` of a raw i64 → `expected i32, got I64`).
As `i64` it flows straight into the typed comparison; only the genuinely-boxed
`tag_reg` (a `field_load` of the scrutinee's car) is unboxed. This is one half of
the E6d-6 union/match fix (the other is in iir-builtin-lowering 0.29.0's
boxed-bool `jmp_if_false` handling). 103 lib tests still pass.

## [0.43.0] — 2026-07-13 (LANG-FULL E6d-4 — quote literals as interned symbol consts)

A Twig quote literal (`'a` / `(quote a)`, an `Expr::SymLit`) now lowers to
`const Var(name) : symbol` — the **same interned-const form McCarthy Lisp's
`emit_symbol` emits** — instead of the runtime `make_symbol` string path (`const
Var(name) : any` + `call_builtin "make_symbol"`).

Why: `make_symbol` needs data-section string-literal emission that the code-gen
backends (native/LLVM/WASM/JVM/CLR) don't have, so quoted symbols never ran there.
The interned-const form rides the already-wired `intern_symbols` (native) /
`intern_symbols_structural` (managed) passes, which assign each distinct name one
module-wide id in a reserved high range — so `equal?` on symbols is bit-equality
(`(equal? 'a 'a)` #t, `(equal? 'a 'b)` #f) on **all five code-gen backends**, with
no new value type. On twig-vm the `const Var(name)` dispatch already interns the
text to a symbol, so the VM is unaffected (176 twig-vm tests pass). Runtime symbol
*creation* (`string->symbol` over a runtime string) keeps `make_symbol`.

The `quoted_symbol_emits_make_symbol` unit test is updated to
`quoted_symbol_emits_interned_const`.

## [0.37.0] — 2026-06-28 (LANG-FULL E4 — direct-call string parameter inference)

Top-level Twig functions can now infer `str` for otherwise-unannotated
parameters from conservative `main`-level direct-call evidence:

```scheme
(define (strlen s) (string-length s)) (strlen "HELLO")
```

The prepass only considers direct top-level calls from `main` expressions or
non-lambda define RHSs. A parameter becomes `str` only when observed direct-call
arguments are static E4 string expressions with no conflicting evidence. The
callee body then emits `str_len [i64]`, the caller materialises the string
argument through E4 string ops, and no refinement annotations are synthesized.
Unobserved, conflicting, closure-derived, captured, or reassigned parameter
paths remain dynamic.

## [0.36.0] — 2026-06-28 (LANG-FULL E4 — annotated string parameters)

Bare `str` / `string` parameter annotations on top-level Twig functions now seed
the compiler's static IIR type map. A function body can therefore lower
parameter-derived string operations through E4:

```scheme
(define (strlen (s : str)) (string-length s)) (strlen "HELLO")
```

The callee parameter is `str`, the body emits `str_len [i64]`, and direct callers
with known string arguments materialise those arguments through E4 string ops
instead of raw `const [str]`.

## [0.35.0] — 2026-06-28 (LANG-FULL E4 — top-level string function returns)

Direct calls to top-level Twig functions now inherit the function's statically
known return type when the function body already lowers to typed IIR. This lets a
function-wrapped E4 string operation run through the code-gen backends:

```scheme
(define (strlen) (string-length "HELLO")) (strlen)
```

The function body emits `str_len [i64]`, its `ret` carries `i64`, and the caller's
`call` result is typed `i64` rather than `any`.

## [0.34.0] — 2026-06-28 (LANG-FULL E4 — lexical string ordering predicates)

Literal and known local `string<?` / `string>?` expressions now lower through
the shared `str_cmp` op followed by typed integer comparison against zero.

## [0.33.0] — 2026-06-28 (LANG-FULL E4 — substring feeds string-ref proof)

Lexical string bindings can now feed `substring`, and the resulting string can
feed `string-ref` through shared E4 ops:

```scheme
(let ((s "ABCDE")) (string-ref (substring s 1 4) 1))
```

The compiler emits `str_slice` for `substring` when the source is a known E4
string expression and both bounds are known E4 index expressions. The indexed
byte is `67` (`C` in `BCD`), with no dynamic string builtin fallback.

## [0.32.0] — 2026-06-28 (LANG-FULL E4 — computed string index proof)

Lexical string bindings can now compute a `string-ref` index with typed integer
arithmetic over `string-length`:

```scheme
(let ((s "ABCDE")) (string-ref s (- (string-length s) 1)))
```

The E4 recognizer accepts this statically-typed index expression, so the
compiler emits `str_len`, typed `sub`, and `str_index` without falling back to
dynamic `string-length`, `-`, or `string-ref` builtins. The indexed byte is
`69` (`E` in `ABCDE`).

## [0.31.0] — 2026-06-28 (LANG-FULL E4 — local concat indexing proof)

Lexical string bindings now have an explicit compiler proof that the result of
`string-append` can feed `string-ref` through E4 without falling back to dynamic
string builtins:

```scheme
(let ((a "AB") (b "CDE") (i 3)) (string-ref (string-append a b) i))
```

The compiler lowers the local strings to typed `str_const` registers, emits
`str_concat` for the append result, then consumes that temporary with
`str_index`. The indexed byte is `68` (`D` in `ABCDE`).

## [0.30.0] — 2026-06-27 (LANG-FULL E4 — lexical string equality branch proof)

Lexical string bindings now have an explicit compiler proof for `string=?`
driving control flow:

```scheme
(let ((s "OK") (t "OK")) (if (string=? s t) 42 0))
```

The compiler lowers both locals to typed `str_const` registers, feeds them to
E4 `str_eq`, and branches on the resulting i64 boolean without using the
dynamic `call_builtin` path.

## [0.29.0] — 2026-06-27 (LANG-FULL E4 — lexical string concat proof)

Lexical string bindings now have an explicit compiler proof for non-literal E4
concat: `(let ((a "AB") (b "CDE")) (string-length (string-append a b)))`
lowers to direct `str_const` locals, `str_concat`, and `str_len`, with no
dynamic `call_builtin` path.

This does not widen the representation boundary: captured/reassigned strings
and broader dynamic string values remain follow-up E4 work.

## [0.28.0] — 2026-06-27 (LANG-FULL E4 — lexical string locals)

Lexical `let` and `let*` string literal bindings now materialize as typed
`str_const` registers instead of legacy dynamic `const Operand::Str` values when
they feed the E4 string-op path. The E4 recognizer now accepts known local
typed `str` registers and local integer index registers, so `(let ((s "ABC")
(i 2)) (string-ref s i))` lowers to shared `str_index` without `call_builtin`.

This proves local string slots for the current literal-value foothold while still
leaving captured/reassigned strings and broader dynamic string values to the
future byte-string representation work.

## [0.27.0] — 2026-06-27 (LANG-FULL E4 — named string values)

Immutable top-level string value defines now lower to `str_const` registers when
they are not captured by a lambda or forced through a forward reference. Reads of
those names stay in `main`, so `string-length`, `string-append`, `string=?`, and
`string-ref` can lower to the shared E4 `str_len`/`str_concat`/`str_eq`/
`str_index` ops over named string values instead of falling back to dynamic
globals or `call_builtin`.

This deliberately does not claim full string variable semantics: `let`/reassignable
string slots, captured strings, and dynamic string values still stay on their
existing paths until the broader E4 string representation lands.

Verified by compiler tests for named string length, concat length, equality in a
branch, and indexing, plus new `lang-aot` matrix rows across all seven backends.

## [0.26.0] — 2026-06-27 (LANG-FULL E4 — literal string index)

Literal `(string-ref "..." i)` now lowers to the shared E4 `str_index` path:
`str_const` for the direct literal, an integer `const` for the index, then
`str_index` for the typed byte result. This adds the direct ASCII indexing
foothold to the existing literal string metadata paths while preserving the
dynamic `call_builtin` path for non-literal string values.

Verified by a compiler test asserting the exact `str_const` + `const` +
`str_index` + `ret` shape and by the cross-backend `lang-aot` matrix row.

## [0.25.0] — 2026-06-27 (LANG-FULL E4 — literal string metadata)

Literal `(string-length "...")`, `(string=? "..." "...")`, and
`(string-length (string-append "..." "..."))` now lower to the shared E4 VM
string ops: `str_const` for each direct literal, then `str_len`, `str_eq`, or
`str_concat` for the typed result path. This gives the code-gen backends typed,
language-neutral string-length, string-equality, and literal-append-length proofs
while preserving the existing dynamic `call_builtin` paths for non-literal
string values.

Verified by compiler tests asserting the exact `str_const` +
`str_len`/`str_eq`/`str_concat` + `ret` shapes and by the cross-backend
`lang-aot` matrix rows.

## [0.24.0] — 2026-06-14 (Path A increment 4 — top-level value `define`, LANG-FULL TW2)

### Added — a `main`-only value `define` lowers to a typed local

A top-level value `define` previously lowered to `call_builtin "global_set" name
value`, and every read to `call_builtin "global_get" name` — both carrying
`type_hint = "any"`, which every IIR-to-{llvm,wasm,jvm,clr} backend validator
rejects.  So a program as simple as `(define x 40) (define y 2) (+ x y)` ran only
on the VM.

This increment adds a small **escape analysis** (`free_vars::lambda_captured_globals`):
a value `define` that is **not captured by any lambda** is read only from `main`,
so the compiler keeps its statically-typed (`i64` / `bool`) value in a `main`
register and resolves reads to that register directly.  No `global_set` /
`global_get` is emitted, so `main` stays fully typed and clears every backend
validator.  Verified by RUNNING: `lang-aot`'s `lang_matrix.rs` executes
`(define x 40) (define y 2) (+ x y)` ⇒ exit 42 across native / LLVM / WASM / JVM
/ CLR / VM / JIT.

A value captured by a closure (read inside a lambda body) still compiles to a
separate function with no access to `main`'s registers, so it stays on the host
global table (`global_set` / `global_get`) exactly as before.  A top-level
forward reference (a read before the matching `define`) likewise stays on the
global table, keeping behaviour byte-identical to the pre-TW2 dynamic path.

## [0.23.0] — 2026-06-14 (Path A increment 3 — typed variadic arithmetic, LANG-FULL TW1)

### Added — n-ary `(+ a b c …)` folds to a typed binary chain

Scheme arithmetic is variadic, but only the binary form `(+ a b)` lowered to a
typed CIR `add`; a three-or-more-argument call (`(+ 10 20 12)`) fell back to the
legacy `call_builtin "+"` path with `type_hint = "any"`, which every
IIR-to-{llvm,wasm,jvm,clr} backend validator rejects — so variadic Twig
arithmetic ran only on the dynamic VM path.

This increment folds an all-`i64` arithmetic call (`+`, `-`, `*`, `/`) into a
**left-associated chain of typed binary mnemonics**:

```text
(+ 10 20 12)   →   r1 = add 10, 20  [i64]
                   r2 = add r1, 12  [i64]      ⇒ result r2
```

so the call now clears every backend validator. Verified by RUNNING:
`lang-aot`'s `lang_matrix.rs` executes `(+ 10 20 12)` ⇒ exit 42 across
native / LLVM / WASM / JVM / CLR / VM / JIT.

Comparisons are deliberately excluded: variadic `(< a b c)` is a chained
predicate (`a<b ∧ b<c`), not a fold, so it stays on the dynamic path. Unary /
nullary forms (`(+)`, `(- a)`) also stay on the fallback; this increment targets
the `n ≥ 2` arithmetic fold (the `n == 2` case was already typed). A call with
any dynamically-typed argument continues to use `call_builtin`.

## [0.22.0] — 2026-05-26 (Path A increment 6c — typed `car` / `cdr`)

### Added — `car` / `cdr` emit `field_load [ref<any>]`

Increment 6c — the closing piece of Twig's list-handling vocabulary.
Replaces every `call_builtin "car" pair [any]` / `call_builtin "cdr" pair [any]`
with the typed Phase 2 form `field_load dest, pair, idx [ref<any>]`
(idx 0 = car, idx 1 = cdr).

After this PR, **zero `call_builtin "car"` / `"cdr"` emission sites**
remain in twig-ir-compiler.  Combined with 6a (typed `make_nil`) and
6b (typed `cons`), the entire cons-cell vocabulary is now typed and
Twig record / union constructors + accessors flow through every
backend.

#### Sites converted (8 total)

| Site | Function context |
|------|------------------|
| `(car matched)` for variant tag extraction | `compile_match` |
| `(cdr cur_cdr)` step in variant field binding | `compile_match` |
| `(car cur_cdr)` to extract field after cdr chain | `compile_match` |
| `(cdr cur)` step in record accessor body | `compile_record_constructor` (record accessor) |
| `(car cur)` to extract field in record accessor | `compile_record_constructor` (record accessor) |
| `(car v)` for union variant tag extraction | `compile_record_constructor` (variant predicate) |
| `(cdr cur)` step in union variant accessor | `compile_record_constructor` (variant accessor) |
| `(car cur)` to extract field in variant accessor | `compile_record_constructor` (variant accessor) |

#### Companion changes

- **twig-vm 0.22.0**: new `exec_field_load` dispatch arm.  Reads
  `car` (idx 0) or `cdr` (idx 1) from a cons cell via
  `lispy_runtime::heap::car` / `cdr`.  Surfaces non-cons input as
  `RuntimeError::TypeError`.
- **iir-to-wasm 0.6.0**: validator accepts `ref<any>` in addition to
  `ref<LispyPair>` for `field_load` results.  WasmGC lowering already
  uses `anyref` for cons-cell fields, so this matches the actual code
  shape.
- **iir-to-jvm-class-file 0.6.0**: validator accepts `ref<any>` for
  `field_load` results (lowers to `Object`).
- **iir-to-cil-bytecode 0.6.0**: validator accepts `ref<any>` (lowers
  to `System.Object`) and adds `mov` to the supported-ops list for
  reference types.

#### What this unlocks

- Record programs like `(record Point (x : int) (y : int))` now flow
  end-to-end through wasm/jvm/clr/beam (constructor + accessors).
- Union variant programs (constructor + accessor + variant predicate
  body) similarly accept-after-6c (the `pair?` predicate still uses
  `call_builtin "pair?"`, which is out of scope for Path A).

#### Tests

- 1 new backend acceptance test
  (`twig_full_record_program_accepted_by_every_backend`) — asserts
  the constructor + both accessors validate cleanly on every backend.
- All 73 lib + 14 backend e2e + 179 twig-vm + 88 iir-to-wasm +
  86 iir-to-jvm + 83 iir-to-cil + 65 iir-to-beam tests pass.

## [0.21.0] — 2026-05-24 (Path A increment 6b — typed `cons`)

### Added — `cons` cells emit `alloc` + `field_store` triples

Increment 6b of the Twig → IIR-to-* end-to-end story.  Replaces every
`call_builtin "cons" head tail [any]` emission site with the typed
three-instruction triple:

```
alloc cell [ref<LispyPair>]
field_store cell, 0, head [void]   -- car
field_store cell, 1, tail [void]   -- cdr
```

matching the Phase 2 heap-lowering convention used by every IIR-to-*
backend and the iir-builtin-lowering pass.  Record and union
constructors — which build cons chains internally — now emit IR that
every backend accepts.

#### Sites converted (3 total)

| Site                                | Function context             |
|-------------------------------------|------------------------------|
| Record constructor cons-chain       | `compile_record_constructor` (record) |
| Union variant cons-chain            | `compile_record_constructor` (union variant) |
| Union variant tag prepend           | `compile_record_constructor` (variant tag head) |

#### Companion changes

- **twig-vm 0.21.0**: new `exec_alloc` and `exec_field_store` dispatch
  arms that allocate a fresh `(NIL,NIL)` cons cell and mutate fields
  in place via `lispy_runtime::heap::set_field_unchecked`.
- **lispy-runtime 0.5.0**: new `unsafe fn set_field_unchecked(pair,
  index, value)` that mutates `car` or `cdr` of a live ConsCell.  The
  function re-validates the class id internally so misuse on
  non-cons heap values surfaces as Err rather than memory corruption.
- **iir-to-wasm validator**: now accepts `field_store [void]` (the
  canonical Phase 2 form) in addition to `field_store [ref<*>]`.  CLR,
  JVM, BEAM already accepted the void form.

#### What this unlocks

- Twig record constructors (e.g. `(record Point (x : int) (y : int))`)
  now emit backend-valid IR (new test
  `twig_record_constructor_emits_typed_alloc_and_field_store`).
- Full-module backend acceptance for record / union programs is still
  bottlenecked on `car`/`cdr` accessors — that's increment 6c.

#### What's not in this PR

- `car` / `cdr` → typed `field_load [ref<any>]` (increment 6c, 8 sites)
- `pair?` predicate (later)

After 6c, no list-handling op in twig-ir-compiler emits an untyped
`call_builtin`, and Twig programs that build / traverse lists flow
end-to-end through every backend.

#### Tests

- 1 new backend acceptance test
  (`twig_record_constructor_emits_typed_alloc_and_field_store`).
- All 73 lib + 13 backend e2e + 179 twig-vm tests pass.

## [0.20.0] — 2026-05-23 (Path A increment 6a — typed `make_nil`)

### Added — `nil` literal emits `const 0 [ref<LispyPair>]`

Increment 6a of the Twig → IIR-to-* end-to-end story.  Replaces
every `call_builtin "make_nil" [any]` emission site with a typed
`const 0 [ref<LispyPair>]`, matching the Phase 2 heap-lowering
convention used by the IIR-to-{wasm,jvm,clr,beam} backends.

Nil is encoded as the null `LispyPair` reference — represented as
`0` — which is exactly how `iir-builtin-lowering/src/heap.rs:288`
produces it from the legacy `call_builtin "make_nil"` form.  Every
backend already accepts the typed const for `ref<*>` types.

#### Sites converted (5 total)

| Site                                | Function                       | Where                                |
|-------------------------------------|--------------------------------|--------------------------------------|
| Empty program return-nil            | `compile_program`              | Implicit `nil` when no final expr    |
| `nil` literal                       | `compile_expr_inner`           | `Expr::NilLit` match arm             |
| `match` fallthrough init            | `compile_match`                | Initial `result` register value      |
| Record constructor cons-chain tail  | `compile_record_constructor`   | Fold-right base for record fields    |
| Union variant cons-chain tail       | `compile_record_constructor`   | Fold-right base for variant fields   |

#### What this unlocks

- `nil` literal flows through every backend (new test
  `twig_nil_literal_accepted_by_every_backend`).
- Empty Twig program flows through every backend (new test
  `twig_empty_program_accepted_by_every_backend`).
- `match` programs whose arms all have known types now have a
  typed fallthrough register, removing the last untyped `mov`
  source in `compile_match`.

#### twig-vm dispatch wrapper (companion change)

twig-vm's `exec_const` now special-cases `const … [ref<LispyPair>]`
with `Operand::Int(0)` to produce `LispyValue::NIL` (instead of the
plain `LispyValue::int(0)` it would otherwise emit).  Without this,
HOF builtins like `map` / `filter` / `fold-*` would see `Int(0)`
where they expect the NIL sentinel and bail out with
`"list tail 0 is not a cons cell"`.

This is the symmetric companion to the increment 2 dispatch wrapper
that synthesised `call_builtin "+"` from typed `add`.

#### What's not in this PR

Still pending for increment 6:

- `cons` → typed `alloc` + `field_store` (increment 6b, 3 sites)
- `car` / `cdr` → typed `field_load` (increment 6c, 8 sites)

After 6b and 6c, no list-handling op in twig-ir-compiler emits an
untyped `call_builtin`, and Twig programs that build / traverse
lists flow end-to-end through every backend.

#### Tests

- 2 new backend acceptance tests (`nil`, empty program).
- Lib test `nil_literal_emits_make_nil_builtin` renamed to
  `nil_literal_emits_typed_const_ref_lispy_pair` and updated.
- Lib test `empty_program_returns_nil` renamed to
  `empty_program_returns_typed_nil_const` and updated.
- All 73 lib + 12 backend e2e + 179 twig-vm tests pass.

## [0.19.0] — 2026-05-22 (Path A — typed `match` arm merges)

### Added — Typed `mov` for the 7 remaining `compile_match` sites

Increment 5 of the Twig → IIR-to-* end-to-end story.  Converts all
remaining `call_builtin "_move"` emission sites in `compile_match`
to typed `mov` via `FnCtx::emit_move`.

After this PR, **zero `call_builtin "_move"` emission sites** remain
in twig-ir-compiler.  Every value-copy goes through the typed `mov`
opcode.

#### Sites converted

| Site                           | Description                                      |
|--------------------------------|--------------------------------------------------|
| Scrutinee → matched (initial)  | Bind scrutinee to a stable register              |
| nil_init → result              | Default fallthrough value                         |
| arm_result → result (unknown variant) | Bare-binding arm result merge               |
| field_reg → binding            | Field extraction in variant arms                  |
| body_v → result (variant arm)  | Variant-arm body result merge                     |
| arm_result → result (binding arm) | Binding-arm result merge                       |
| body_v → result (wildcard arm) | Wildcard-arm body result merge                    |
| matched_reg → name (helper)    | Binding-arm helper's name binding                 |

#### What's not in this PR

Match arms produce mixed types in general (variant constructors vs.
raw values), so the match expression's result type stays `"any"` —
no consensus pass across arms.  Adding that is a separate increment
(would need a Hindley–Milner-style unifier over the arm types).

#### What this unlocks

The IR is now structurally valid for the backends: no
`call_builtin "_move"` survives in compile_match's output.
Backend acceptance of full match programs is bottlenecked on
`make_nil`, `car`, `cdr`, `=` over reference types — which all
still emit `call_builtin "<op>"` with `type_hint "any"`.  Those are
the next increments.

#### Tests

- New e2e test `twig_typed_match_wildcard_accepted_by_every_backend`
  asserts the IR no longer contains `call_builtin "_move"` and
  contains at least one typed `mov`.  Full backend acceptance for
  `(match 1 (_ 42))` is deferred — the `make_nil` initialiser still
  emits an untyped `call_builtin`.
- 73 lib + 10 backend e2e tests pass (was 73 + 9).
- 179 twig-vm tests pass.

## [0.18.0] — 2026-05-22 (Path A — typed `let` / `let*` / `and` / `or`)

### Added — Typed `mov` at the remaining branch-merge sites

Increment 4 of the Twig → IIR-to-* end-to-end story.  Extends the
`FnCtx::emit_move` helper from increment 3 to the four other
control-flow sites that previously emitted `call_builtin "_move"`:
`compile_let`, `compile_let_star`, `compile_and`, `compile_or`.

#### What changed

- `compile_let` — each binding's RHS-to-name copy uses `emit_move`.
  Type propagates from RHS to binding.
- `compile_let_star` — same.  Each subsequent RHS sees the previous
  binding's type, so chains like `(let* ((a 1) (b (+ a 1))) b)` end
  up fully typed.
- `compile_and` — both the then-merge and the constant-`#f` else-merge
  use `emit_move`.  The `#f` literal is emitted with `type_hint "bool"`
  (matching `Expr::BoolLit`'s increment-1 behaviour).
- `compile_or` — both the truthy-merge and the falsy-merge use
  `emit_move`.

`compile_match` (variant arms, binding arms, wildcard arms) still
uses `call_builtin "_move"` at 7 sites.  Match programs are deferred
to increment 5+ — the lowering is more complex (variant tag checks,
field extraction, fallthrough) and needs separate review.

#### What this unlocks

| Program                              | wasm | jvm | clr | beam |
|--------------------------------------|------|-----|-----|------|
| `(let ((x 5)) x)`                    | ✅ (was ❌) | ✅ | ✅ | ✅ |
| `(let* ((a 1) (b (+ a 1))) b)`       | ✅ (was ❌) | ✅ | ✅ | ✅ |
| `(let ((x 5) (y 10)) (+ x y))`       | ✅ (was ❌) | ✅ | ✅ | ✅ |
| `(and #t #t)`                        | ✅ (was ❌) | ✅ | ✅ | ✅ |
| `(or #f 42)`                         | ✅ (was ❌) | ✅ | ✅ | ✅ |
| `(match x ((Some v) v))`             | ❌ still rejected — match arm `_move`s | ❌ | ❌ | ❌ |

#### Tests

- Existing `let_binds_via_move` test renamed → `let_binds_via_typed_mov`
  and updated to assert `mov x [i64]`, not `call_builtin "_move"`.
- 2 new e2e tests in `tests/backend_compat.rs`:
  - `twig_typed_let_accepted_by_every_backend` — `(let ((x 5)) x)`
  - `twig_typed_let_star_with_arithmetic` — `(let* ((a 1) (b (+ a 1))) b)`
- 73 lib + 9 backend e2e tests pass (was 73 + 7).

## [0.17.0] — 2026-05-22 (Path A — typed `if` + typed `mov`)

### Added — Typed `mov` for branch-merge sites

Increment 3 of the Twig → IIR-to-* end-to-end story.  Replaces the
legacy `call_builtin "_move"` emission pattern with the **typed `mov`
IR opcode** at branch-merge sites in `compile_if`.  When both arms
of an `(if cond then else)` expression produce a value of the same
statically-known type, the if's result type is recorded so
downstream `ret` instructions propagate it cleanly.

#### What changed

- New `FnCtx::emit_move(dst, src, loc)` helper that emits a typed
  `mov dst = src [type]` instruction.  Type is sourced from
  `var_types[src]` (or `"any"` when unknown).  When the type is
  concrete, the destination is also recorded.
- `compile_if` now uses `emit_move` for both then-branch and
  else-branch merge sites.  After both arms are emitted, the
  compiler computes a *consensus type*: if both arms produce the
  same concrete type, that becomes the if's result type; otherwise
  the result stays `"any"` (matching the existing dynamic semantics).
- `compile_if` no longer emits any `call_builtin "_move"` form.

#### What this unlocks

| Program                          | wasm | jvm | clr | beam |
|----------------------------------|------|-----|-----|------|
| `(if #t 1 2)`                    | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) |
| `(if (< 1 2) (+ 10 20) (- 10 20))` | ✅ (combined typed cmp+arith+if) | ✅ | ✅ | ✅ |
| `(if cond 1 "hello")`            | ❌ still rejected — disagreeing arm types (any) | ❌ | ❌ | ❌ |

Programs where both arms produce the same concrete type now flow
through every backend.  Programs whose if branches return different
types still hit the dynamic fallback.

#### twig-vm regression fix

Path-A increments 2 (PR #3949) and this PR break twig-vm runtime
execution by emitting typed CIR mnemonics that twig-vm's dispatch
table doesn't recognise.  PR #3949 includes the corresponding
twig-vm patch (`twig-vm` 0.19.0) — typed CIR mnemonics now
synthesise the equivalent `call_builtin "<runtime_name>"` form and
delegate to the existing builtin dispatch.

#### Tests

- Existing `if_emits_jmp_if_false_and_two_labels` test renamed
  and updated to assert two typed `mov` instructions (zero legacy
  `_move`).
- 2 new e2e tests in `tests/backend_compat.rs`:
  - `twig_typed_if_accepted_by_every_backend` — `(if #t 1 2)`
  - `twig_typed_arithmetic_in_if_accepted_by_every_backend` —
    `(if (< 1 2) (+ 10 20) (- 10 20))`
- 73 lib + 7 backend e2e tests pass.

#### Compatibility

- Non-Twig callers unaffected.
- twig-vm 0.19.0 (this stack, base #3949) handles the typed `mov`
  natively — no Twig program changes runtime behaviour.

## [0.16.0] — 2026-05-22 (Path A — typed binary arithmetic + comparison)

### Added — Typed CIR mnemonics for binary arithmetic / comparison

Increment 2 of the Twig → IIR-to-* end-to-end story.  Builds on
0.15.0's typed-literals work to lower **binary arithmetic** (`+ - * /`)
and **comparisons** (`= < > <= >=`) on i64 arguments to typed CIR
mnemonics (`add`, `sub`, `mul`, `div`, `cmp_eq`, `cmp_lt`, `cmp_gt`,
`cmp_le`, `cmp_ge`) instead of the legacy `call_builtin "<op>"`
dispatch.

Mirrors the same pattern PR #3903 used for Nib
(`compile_binary_chain` → typed CIR mnemonics).

#### What changed

- New `typed_arith_op_for(name) -> Option<&'static str>` table maps
  Twig builtin names to the typed-CIR mnemonic.  9 entries:
  `+ - * /` → `add sub mul div`; `= < > <= >=` → `cmp_eq cmp_lt
  cmp_gt cmp_le cmp_ge`.
- `compile_apply`'s `is_builtin` branch now:
  1. Resolves all argument expressions first (existing behaviour).
  2. For binary forms (n=2) where both args have statically-known
     `i64` type, emits the typed mnemonic with `type_hint = "i64"`
     (arithmetic) or `"bool"` (comparison), records the dest's type,
     and short-circuits the legacy `call_builtin` path.
  3. Otherwise falls back to the existing `call_builtin "<op>"`
     dispatch.
- Result types:
  - `add` / `sub` / `mul` / `div` over `i64` → `i64`.  Recorded so a
    chained expression like `(+ (* 2 3) 4)` flows through the typed
    path for the outer `+` too (the `*` dest is `i64`).
  - `cmp_*` → `bool`.

#### What this unlocks

| Program             | wasm | jvm | clr | beam |
|---------------------|------|-----|-----|------|
| `(+ 1 2)`           | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) |
| `(< 1 2)`           | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) |
| `(+ (* 2 3) 4)`     | ✅ (typed chain) | ✅ | ✅ | ✅ |
| `(+ (car (cons 1 2)) 3)` | ❌ still rejected (left arg is `any`) | ❌ | ❌ | ❌ |

Variadic forms (`(+ a b c)`, n>2) and arithmetic over dynamically-typed
sources (results of `car` / `length` / user-defined functions) still
flow through `call_builtin`.  Subsequent increments will lower
variadic folds and inject runtime type guards.

#### Tests

- Existing `builtin_call_uses_call_builtin_directly` test renamed
  → `builtin_call_uses_typed_add_for_i64_args` and updated to assert
  the typed path.
- New `builtin_call_falls_back_to_call_builtin_for_dynamic_args`
  asserts the fallback path still fires when an arg is `any`.
- `builtins_recognised` narrowed to non-typed builtins (cons / car /
  cdr / predicates / print) — typed arithmetic moved to its own
  dedicated test.
- 2 new e2e tests in `tests/backend_compat.rs`:
  - `twig_typed_arithmetic_accepted_by_every_backend` — `(+ 1 2)`
  - `twig_typed_comparison_accepted_by_every_backend` — `(< 1 2)`
- The "still rejected" boundary marker from increment 1 has flipped
  to `twig_arithmetic_over_dynamic_args_still_rejected`, pinning the
  current boundary one step further along.
- 73 lib + 5 backend e2e tests pass.

## [0.15.0] — 2026-05-22 (Path A — typed literals + typed return)

### Added — Local type inference for integer / boolean literals

Increment 1 of the Twig → IIR-to-* end-to-end story (the LANG VM
"any frontend, any backend" promise).  A probe against
`iir-to-{wasm,jvm,clr,beam}` validators on the simplest possible Twig
program (`42`) showed every backend rejected it — every instruction
carried `type_hint = "any"`, which the validators all reject with
`UntypedInstruction`.

This release narrows the gap by stamping concrete `type_hint`s on
integer / boolean literals and propagating those types through `ret`
emission sites.

#### What changed

- New `var_types: HashMap<String, String>` on `FnCtx`, populated only
  at sites where the type is statically obvious — literal-defining
  expressions (`IntLit`, `BoolLit`).  Dynamic / `call_builtin`
  destinations are intentionally not recorded; absence means
  "genuinely `any`".
- `Expr::IntLit` now emits `const Int(n)` with `type_hint = "i64"`
  (was `"any"`) and records `var_types[dest] = "i64"`.
- `Expr::BoolLit` now emits `const Bool(b)` with `type_hint = "bool"`.
- `ret` emission sites propagate the source var's inferred type via
  `FnCtx::type_of`.  Dynamic returns still emit `"any"` correctly.
- `main`'s `return_type` is now derived from the last `ret`
  instruction's `type_hint` rather than hard-coded to `"any"`.

#### What this unlocks

The simplest Twig programs flow through every IIR-to-* backend:

| Program   | wasm | jvm | clr | beam |
|-----------|------|-----|-----|------|
| `42`      | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) |
| `#t`      | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) | ✅ (was ❌) |
| `(+ 1 2)` | ❌ still rejected — `call_builtin "any"` | ❌ | ❌ | ❌ |

Arithmetic / list / closure programs still emit `call_builtin` with
`type_hint = "any"` and stay rejected.  Subsequent path-A increments
will lower `(+ 1 2)` to typed `add_i64`, then `cmp_*`, then non-trivial
control flow.

#### Tests

- 3 new e2e tests in `tests/backend_compat.rs`:
  - `twig_int_literal_accepted_by_every_backend` — `42` validates on
    all four backends; `main.return_type == "i64"`.
  - `twig_bool_literal_accepted_by_every_backend` — same for `#t`.
  - `twig_arithmetic_still_rejected_in_increment_1` — pins down the
    current boundary; a future increment that types arithmetic must
    explicitly update this test.
- The existing `every_instruction_has_any_or_void_type_hint` test
  renamed to `every_instruction_has_known_type_hint` and updated to
  accept `"i64"` / `"bool"` / `"str"` in addition to `"any"` / `"void"`.
- 72 unit tests pass (was 71).

#### Compatibility

- Non-Twig callers unaffected.
- Downstream Twig tooling (twig-aot, twig-vm) all continue to pass —
  the new type hints are *stricter* than the old `"any"`, never
  broader.
- Pre-existing twig-module-driver `tw05*` self-compile tests fail on
  this branch *and* on `main` (a Windows file-path issue in the test
  fixture, unrelated to this PR).

## [0.14.0] — 2026-05-17

### Added (LANG72 — TW05-Q cross-module strict type checking)

- **`compile_program_with_externs_and_globals`** — new public function that
  accepts a `&HashMap<String, TwigKind>` of cross-module globals in addition
  to the existing extern-fn list.  When a `(typed strict)` module is compiled
  this function forwards the globals map to `check_program_with_globals` so
  that imported names from peer modules are visible during the type-check pass.

  This fixes a pre-existing regression where `compile_program_with_externs`
  called `check_program(program, None)` internally, which caused strict modules
  that imported names from other modules to always fail type checking with
  "unresolved variable" errors — even when the imports were correct.

  Called by `twig-module-driver` Phase 4 instead of `compile_program_with_externs`;
  the driver now passes each module's accumulated export globals from Phase 3.5.

## [0.13.0] — 2026-05-15

### Added (LANG58 — TW05-E string/char builtins)

- **13 string and character builtins added to `BUILTINS`** — these operations
  have been in `lispy-runtime` since LANG47 but were missing from the
  compiler's `BUILTINS` constant, so calls from Twig source were treated as
  user-function calls and failed with "unbound name" at runtime:
  - `string-length`, `string-ref`, `substring`, `string-append`
  - `string->number`, `string=?`, `string<?`, `string>?`
  - `char->integer`, `integer->char`
  - `char-alphabetic?`, `char-numeric?`, `char-whitespace?`

  These are required by `compiler/lexer.tw` (TW05-E) for scanning source text
  character-by-character using ASCII integer comparison.

## [0.12.0] — 2026-05-15

### Added (LANG57 — TW05-D string/symbol conversion builtins)

- **`"number->string"`, `"string->symbol"`, `"symbol->string"` added to
  `BUILTINS`** — these three conversions have been in `lispy-runtime` since
  LANG47 but were accidentally omitted from the compiler's `BUILTINS`
  constant.  Without this entry the compiler treated calls like
  `(number->string 42)` as user-function calls, which then failed with
  "unbound name" when no top-level define existed.  Adding them makes
  string↔number↔symbol conversions usable from any Twig source file,
  including the new `code/packages/twig/compiler/` data model modules.

- **`extern_fns` in `compile_module_tree` now covers record/union generated
  names** — the `twig-module-driver` Phase 3 pre-pass was extended to
  collect constructor, predicate, and accessor names from `Form::RecordDef`
  and `Form::UnionDef`.  This fixes "unbound name" errors when one Twig
  module calls record/union functions defined in another module.

---

## [0.11.0] — 2026-05-15

### Fixed (LANG57 — TW05-D prerequisite)

- **`compile_match`: `jmpif` → `jmp_if_false`** — The variant-arm lowering in
  `compile_match` previously emitted a non-standard three-operand opcode `"jmpif"`
  (`jmpif cond arm_label skip_label`).  This opcode was never registered in the VM
  dispatch table, causing every `(match …)` expression to fail at runtime with
  `UnsupportedOpcode("jmpif")`.
  
  Fixed by replacing it with the standard two-operand `jmp_if_false` pattern
  (identical to `compile_if`): when the tag comparison is false, jump to
  `skip_label`; when true, fall through to the arm body.  The now-redundant
  `label arm_label` instruction is also removed.

---

## [0.10.0] — 2026-05-14

### Added (LANG56 — Multi-File Module Driver)

- **`Compiler::with_extern_fns(&[&str]) -> Self`** — builder method that pre-registers
  extern function names in `fn_globals` before the compiler's own pre-pass runs.  Allows
  cross-module calls (`(double 21)` calling `double` from another `.tw` file) to compile
  to `call` instructions rather than failing with "unbound name".  The linker resolves the
  actual call targets.

- **`compile_program_with_externs(program, module_name, extern_fns)`** — public entry point
  for the module driver.  Equivalent to `compile_program` but pre-populates `fn_globals`
  with `extern_fns` before compiling.  Applies the same LANG49 type-check pre-pass as
  `compile_program`.

- **IIRExport population from `module_info`** — when a program carries a
  `(module name (export f1 f2 ...))` clause, the compiler now populates `IIRModule.exports`
  from `info.exports`, filtered to names that were actually compiled as top-level functions.
  Previously `exports` was always `vec![]`.

---

## [0.9.0] — 2026-05-14

### Added (LANG55 — Higher-Order List Operations)

- **BUILTINS expansion** — `"map"`, `"filter"`, `"fold-left"`, `"fold-right"` added
  to the `BUILTINS` constant.  The compiler now emits `call_builtin "map" fn_reg list_reg`
  (etc.) for these names rather than treating them as user-defined functions.
  The actual execution is handled by the new special-cased `exec_hof_*` handlers in
  `twig-vm` which can recurse into `dispatch` to call the supplied closure.

---

## [0.8.0] — 2026-05-14

### Added (LANG52 — stdlib completeness + LANG51 string literals)

#### LANG51: string literal lowering

- **`Expr::StrLit` → `const(Operand::Str(value)) : "str"`** — string literals compile to a
  `const` instruction with `Operand::Str` payload and `type_hint = "str"`.  The VM's
  `exec_const` handler (introduced in LANG47) materialises this as a `LangString` heap object.
- `Expr::StrLit` added to the leaf-atom arm of `free_vars.rs` (never a free variable).

#### LANG52: `let*` sequential bindings

- **`Expr::LetStar` → `compile_let_star`** — sequential bindings: each RHS is compiled in a
  scope extended by all prior names.  Each binding gets a fresh register allocated via
  `_move`; the body is compiled after all bindings are live.
- **`free_vars.rs` Expr::LetStar walk** — incremental bound-set extension mirrors the
  compiler's sequential scoping exactly (each name bound before the next RHS).

#### LANG52: `and` / `or` special forms (short-circuit)

- **`(and e₁ e₂ …)`** — intercepted in `compile_apply` before the builtin-resolution path.
  Lowered to: evaluate `e₁`, branch on `jmp_if_false`, evaluate tail with
  recursive `compile_and`, merge into shared result register via `_move`.
  `(and)` → `#t`; `(and e)` → `e`.
- **`(or e₁ e₂ …)`** — similar pattern.  `(or)` → `#f`; `(or e)` → `e`.
- Neither `and` nor `or` is in the `BUILTINS` constant — they never reach the
  `resolve_builtin` path.

#### LANG52: expanded BUILTINS constant

Added to the `BUILTINS: &[&str]` array (used for higher-order closure wrapping):
`<=`, `>=`, `modulo`, `remainder`, `quotient`, `not`, `boolean?`, `equal?`,
`list`, `list?`, `length`, `append`, `reverse`, `list-ref`, `assoc`,
`symbol-append`, `host/write_string`, `host/read_line`, `host/read_file`.

## [0.7.0] — 2026-05-14 (LANG51 — string literal lowering, included here)

*Note: 0.7.0 was the planned standalone LANG51 release; changes are rolled into 0.8.0
above since LANG52 depends on LANG51 and both land together.*

## [0.6.0] — 2026-05-14

### Added (LANG50 — Annotation-aware IIR emission)

- `compile_typed_source(source, module_name) -> Result<IIRModule, TwigCompileError>`
  — new compilation entry point that runs the LANG50 grammar-type-checker pass
  first and post-processes the resulting IIR to propagate concrete `type_hint`
  values (`"i64"`, `"bool"`, `"str"`, `"closure"`) on instructions whose source
  positions map to concretely-typed `AnnotatedNode`s.
- `build_hint_map` — traverses the `AnnotatedNode` tree to build a
  `HashMap<(line, col), &'static str>` of concrete hints.
- `apply_hints` — post-processes an `IIRFunction`'s instructions using the
  hint map and the function's `source_map` for position correlation.
- `set_function_type_status` — sets `IIRFunction::type_status` to
  `FullyTyped` / `PartiallyTyped` / `Untyped` based on the fraction of
  non-void instructions carrying a concrete type hint.
- 7 new unit tests in `tests` module:
  `typed_source_int_literal_hint`, `typed_source_bool_literal_hint`,
  `typed_source_nil_literal_hint`, `typed_source_untyped_fallback`,
  `typed_source_function_status_fully_typed`,
  `typed_source_strict_mode_type_error_returns_err`,
  `typed_source_off_mode_no_errors`.

### Dependencies added

- `type-declarations = { path = "../type-declarations" }`

### Backward compatibility

- `compile_source` and `compile_program` are **unchanged**.
- `FunctionTypeStatus` set by `set_function_type_status` only affects
  functions compiled via `compile_typed_source`; the existing path still
  emits `Untyped` everywhere.

---

## [0.5.0] — 2026-05-14

### Added (LANG49 — TW05-B type-check pre-pass)

Wires the new `twig-type-checker` crate as an optional pre-pass in
`compile_program`.

#### Behaviour

- `TypedMode::Strict`: if `check_program` returns `ok: false`, the first
  `TypeErrorDiagnostic` is wrapped in a `TwigCompileError` and returned
  as `Err` before any IIR is emitted.
- `TypedMode::Lenient`: type errors are printed as warnings to `stderr`
  (prefix `twig type warning (line:col): …`), then compilation proceeds.
- `TypedMode::Off` / no `module_info`: pre-pass skipped entirely —
  zero performance overhead for dynamic Twig programs.

#### Dependency added

- `twig-type-checker = { path = "../twig-type-checker" }` — the new
  TW05-B base type checker crate.

---

## [0.4.0] — 2026-05-14

### Added (LANG48 — TW05-A annotation erasure)

Implements the TW05-A bootstrap stage: typed Twig source compiles to
dynamic IIR by erasing all type annotations.  No type checker yet (that's
TW05-B/C); the compiler accepts typed programs and lowers them faithfully.

#### New `Compiler` field

- `variant_tags: HashMap<String, usize>` — populated during the pre-pass
  from every `Form::UnionDef`; consulted when lowering `Expr::Match` arms
  to determine variant integer tags for dispatch.

#### New form lowering

- `Form::TypeAlias` — erased (no-op, type aliases are compile-time only).
- `Form::RecordDef` — lowered via `emit_record_def`:
  - Constructor function `Name(f0, f1, …)` using a right-fold `cons` chain.
  - Positional accessor `name-field-i(r)` using `car` of `cdr^i`.
  - Type predicate `name?(v)` using `pair?`.
- `Form::UnionDef` — lowered via `emit_union_def`:
  - Per-variant constructor `Variant(f0, …)` — prepends the zero-based
    integer tag via `cons`.
  - Per-variant predicate `Variant?(v)` — checks `(= (car v) tag)`.
  - Per-variant field accessor `variant-field-k(v)` using `car` of
    `cdr^(k+1)` (skip the tag slot).

#### New expression lowering

- `Expr::Match` — lowered via `compile_match` to a `jmpif`/`label`/`jmp`
  chain:
  - Scrutinee evaluated once into a fresh register.
  - `Variant` arm: test `(= (car scrutinee) tag)`, bind fields via
    `car`/`cdr` chains, evaluate body.
  - `Binding` arm: bind scrutinee to name, evaluate body.
  - `Wildcard` arm: evaluate body directly.
  - After all arms: fall through to `nil`.

#### Annotation erasure extension

- `TypeAnnotation::Opaque(_)` → `TypeAnnotation::Any` in the annotation
  map.  Any type expression that isn't a LANG23 shape is silently erased
  to the `Any` (untyped) refinement, preserving backward compat.

### Tests

- Regression tests confirm `alloc_closure` / `call_closure` emission is
  unchanged by LANG48 changes.
- New compiler tests for record def erasure (constructor + accessor +
  predicate IIR shapes), union def erasure (tagged variants), and match
  expression lowering (variant/binding/wildcard dispatch chains).

---

## [0.3.0] — 2026-05-12

### Changed (LANG34 — Emit alloc_closure / call_closure)

Three emission sites updated to use the LANG34 first-class closure opcodes:

#### Lambda allocation (`compile_anonymous_lambda`)

```
BEFORE:
  %s0 = const("__lambda_N")          ← string_arg indirection
  %c0 = call_builtin("make_closure", %s0, caps...) : "any"

AFTER:
  %c0 = alloc_closure(Str("__lambda_N"), caps...) : "closure"
```

No preceding `const` instruction is emitted; `fn_name` is now an inline
`Operand::Str` in `srcs[0]`.

#### Top-level function as value (`compile_var_ref` / fn_globals)

```
BEFORE:
  %s0 = const("fn_name")
  %fnref = call_builtin("make_closure", %s0) : "any"

AFTER:
  %fnref = alloc_closure(Str("fn_name")) : "closure"
```

#### Indirect call (`compile_apply`, indirect path)

```
BEFORE:
  %r = call_builtin("apply_closure", %handle, args...) : "any"

AFTER:
  %r = call_closure(%handle, args...) : "any"
```

The `string_arg` helper is retained for `global_set`/`global_get`/`make_symbol`
which still use the const-via-Var register convention.

#### Tests updated

Three tests renamed/updated to assert the new opcode forms:
- `anonymous_lambda_emits_make_closure` → `anonymous_lambda_emits_alloc_closure`
- `closure_call_uses_apply_closure` → `closure_call_uses_call_closure`
- `fn_globals_can_be_passed_as_values` (assertion updated)

---

## [0.2.1] — 2026-05-11

### Fixed (LANG33 — Module System)

- Added `exports: Vec::new(), imports: Vec::new()` to the `IIRModule { ... }`
  struct literal in `compiler.rs` (`compile_module`).  Required by the new
  LANG33 fields on `IIRModule`; the workspace `cargo build` enforces this.

---

## [0.2.0] — 2026-05-04

### Added (LANG23 PR 23-E — emit RefinedType annotations into IIR)

- `type_annotation_to_refined_type(ann: &TypeAnnotation) -> RefinedType`:
  conversion function that bridges the parser's `TypeAnnotation` enum to
  `lang-refined-types::RefinedType`.  Matches all five `TypeAnnotation` variants:
  - `UnrefinedInt` → `RefinedType::unrefined(Kind::Int)`
  - `UnrefinedBool` → `RefinedType::unrefined(Kind::Bool)`
  - `Any` → `RefinedType::unrefined(Kind::Any)`
  - `RangeInt { lo, hi }` → `RefinedType::refined(Kind::Int, Predicate::Range { lo, hi, inclusive_hi: false })`
  - `MembershipInt { values }` → `RefinedType::refined(Kind::Int, Predicate::Membership { values })`
- `compile_top_level_lambda` now populates `IIRFunction::param_refinements` and
  `IIRFunction::return_refinement` from the `Lambda` node's annotation fields.
- `lang-refined-types` added as a dependency.
- Round-trip tests in `lib.rs` (PR 23-E section, 7 new tests):
  - `ranged_int_param_annotation_round_trips_to_iir`
  - `unrefined_int_param_annotation_round_trips`
  - `return_annotation_round_trips_to_iir`
  - `multiple_annotated_params_lockstep`
  - `unannotated_function_has_no_refinement_fields`
  - `annotation_does_not_change_existing_type_hints`
  - `source_map_lockstep_holds_for_annotated_functions`

## [0.1.0] — 2026-04-29

### Added

- Initial Rust implementation of the Twig → InterpreterIR compiler
  (TW00).  Mirrors the Python reference at
  `code/packages/python/twig/src/twig/compiler.py`.
- `compile_source(source, module_name)` — lex + parse + compile in one
  call.
- `compile_program(program, module_name)` — compile a parsed
  `twig_parser::Program` into an `IIRModule`.
- `Compiler` struct — one-program, mutable lowering driver.
- Pre-pass classification of top-level defines into
  `fn_globals` (lambda RHS) and `value_globals` (non-lambda RHS) so
  the main pass can resolve names before walking any bodies.
- Per-function compilation context (`FnCtx`) tracking accumulated
  instructions, in-scope locals, and fresh-name counters for
  registers and labels.
- Free-variable analysis (`free_vars` module) — Scheme-`let`-aware
  walk that returns captures in stable insertion order.
- Apply-site dispatch decided at compile time:
  - top-level user function → `call <name>, ...args`
  - builtin → `call_builtin <name>, ...args`
  - everything else → `call_builtin "apply_closure", h, ...args`
- Lambda handling: each anonymous lambda becomes a synthesised
  top-level `IIRFunction` named `__lambda_N`; captured variables
  appear as the *leading* parameters in the order produced by
  `free_vars`; the call site emits `call_builtin "make_closure"
  <fn_name> <captures...>`.
- `if` lowering to `jmp_if_false` + two-branch `_move`s + final
  `label`s — preserves value type across branches (booleans are not
  coerced to integers).
- `let` lowering with mutually-independent bindings, copied into
  named registers via `_move`.
- `begin` returns the value of the last expression.
- Top-level value defines lower to `call_builtin "global_set" name
  value`; references to value globals lower to
  `call_builtin "global_get" name`.
- Top-level function names in non-call position wrap in a 0-capture
  `make_closure`; builtin names wrap in `make_builtin_closure`.
- Synthesised `main` function holds top-level value defines and bare
  expressions in source order.  Programs with no bare expression
  return `nil` via `call_builtin "make_nil"`.
- Every emitted instruction carries `type_hint = "any"` (or
  `"void"` for control-flow ops); functions are tagged
  `FunctionTypeStatus::Untyped`.
- `TwigCompileError { message, line, column }` with
  `From<TwigParseError>` so callers handle a single error type at
  the public entry point.
- `MAX_COMPILE_DEPTH = 256` cap in `compile_expr` — defence-in-depth
  against stack overflow on hand-built ASTs (the parser already
  caps source-paren-depth at 64 before reaching the compiler).
- 45 unit tests verifying instruction shape, dispatch decisions,
  closure layout, recursion, and error paths.
