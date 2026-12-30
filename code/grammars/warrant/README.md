# Warrant canonical grammars

`warrant.tokens` and `warrant.grammar` implement the surface syntax of
[VER04](../../specs/VER04-warrant-language.md), including significant layout,
typed declarations, claims, assumptions, labels, input/bound contracts and
operator precedence. Parsing does not enforce names, types or contracts.

The `rust/warrant-grammar` artifact package embeds these inputs through the
existing grammar-tools compiler. Regenerate from the Rust workspace with:

```sh
cargo run -p coding_adventures_warrant_grammar --example regenerate
cargo run -p coding_adventures_warrant_grammar --example regenerate -- --check
```

The [syntax corpus](../../specs/fixtures/warrant-syntax-v1/README.md) supplies
authored positive/negative outcomes and whole subtree witnesses. Source
admission, original-byte spans and parser-stack safety remain P006b work.

## v1 additions (VER04j WX-B and WX-C)

The files also carry the v1 surface additively: the optional second header word
(`warrant NAME [ NAME ]`) and the literal tokens `U16_LITERAL U32_LITERAL
I8_LITERAL I16_LITERAL I32_LITERAL I64_LITERAL HEX_LITERAL`. The grammar cannot
see which word a header carries, so *which* second word is allowed (`v1` only,
else `W0101`) and *which* literals a v0 document may use are enforced by the
hand-written parser in `rust/warrant-grammar`. Every v0 lexeme is unchanged and
the `warrant-syntax-v1` corpus is untouched.

## The profile header (VER33 section 4.9, ADL-001a)

The header is now `warrant NAME [ v1 ] [ profile NAME ]`: one more optional
clause, `profile_clause = "profile" NAME`, and one more reserved word,
`profile`.  A document that opts in says

```text
warrant logic_gates_model v1 profile algorithm
```

and the algorithm profile is a **restriction plus additions** that also tightens
meaning (owner decision Q8): the guarded parser refuses `measure` (`W0802`),
unbounded loops and recursion (`W0803`), floats (`W0804`) and effects or state
(`W0805`), each with its own code, and a bad clause is `W0801`.  As with the
version word, the grammar cannot see which profile names are legal, so the
guarded parser in `rust/warrant-grammar` enforces them; `profile` is read only
in the header, so no document body changes.  A document without the clause
parses and checks byte for byte as before.  The syntax corpus has the
grammar-level cases; the diagnostics corpus is
[`warrant-profile-algorithm-v1`](../../specs/fixtures/warrant-profile-algorithm-v1/README.md).

Edits to these files move the pins in `rust/warrant-grammar/tests/wxd_syntax.rs`
and the embedded `_tokens.rs` / `_parser.rs` (`regenerate --check`).

## v2 interface ports (VER37 W1)

The first [W1 grammar slice](../../specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#11-small-slices-in-order)
adds the interface header and port signatures. Write ports at the left
margin and indent the operation signatures under their port.

```text
warrant tally v2 profile interface

port Counter
  op current() -> Nat
  op add(amount: Nat) -> Result<Nat, Error> async

port CounterFactory
  op create() -> Counter
```

The interface productions match the version, profile, port, and async
marker by spelling in their grammar positions. The
[v2 syntax corpus](../../specs/fixtures/warrant-syntax-v2/cases.json) checks
authored verdicts and subtree shapes against both the loaded grammar and the
Rust embedding. The
[generated front-end plan](../../specs/VER04za-warrant-generated-parsers.md)
covers the later code generation and consumer checks.

### Numbered interface errors

Declare numbered codes in an `error` block with optional typed payload
fields. A line can contain multiple codes. An operation's `errors` list
sits one indentation level below its signature.

```text
warrant tally v2 profile interface

error CountError
  MISSING = 1   LIMIT = 2 (limited: Bool, retryable: Bool)
  INVALID = 3

port Counter
  op change(amount: Nat) -> Result<Nat, CountError> async
    errors MISSING, LIMIT, INVALID
  op current() -> Nat
```

The [interface checker rules](../../specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#35-checker-rules-for-the-interface-profile)
cover ordinal uniqueness, references to declared error codes, and allowed
payload types.

### Records and variants

Write one indented `name: Type` row per record field. Separate at least
two variant cases with `|`. A case can carry named, typed fields in
parentheses.

```text
warrant inventory v2 profile interface

variant Kind = file | directory

record Entry
  kind: Kind
  metadata: Option<List<Bytes>>

variant Lookup = found(entry: Entry, exact: Bool) | absent

port Inventory
  op read() -> Lookup
```

### Integer ranges and finite membership

Use `refine` to name an integer range or a subset of a variant's cases.
The lower bound of `Int lo hi` is inclusive and the upper bound is
exclusive. An underscore leaves that endpoint open. Use a named refinement
as a field, parameter, or result type. Integer ranges also work directly in
those positions and inside a generic type.

```text
warrant inventory v2 profile interface

variant Kind = file | directory | symlink

refine FileBytes = Int 0 268435457
refine SmallOffset = Int -8 8
refine Positive = Int 1 _
refine Negative = Int _ 0
refine Traversable = Member Kind file directory

record Limits
  bytes: FileBytes
  counts: List<Int 1 _>
  kind: Traversable

error InventoryError
  LIMIT = 1

port Inventory
  op read(limit: Int 1 _, kind: Traversable) -> Result<Option<Int -1 64>, InventoryError> async
    errors LIMIT
```

### Port and operation promises

Indent a port promise to match its operations. Indent an operation promise
one level farther, below the operation signature. Operation promises can
appear before or after its optional `errors` row. Omit a promise to leave
its dimension unspecified.

```text
warrant file_index v2 profile interface

error IndexError
  MISSING = 1
  LIMIT = 2

port FileIndex
  promise concurrency: linearizable
  op find() -> Result<List<Bytes>, IndexError> async
    errors MISSING, LIMIT
    promise order: ordered_by byte_order
    promise result: fresh
  op store(data: Bytes) -> Result<Unit, IndexError> async
    promise input data: copied_at_call
    errors LIMIT
    promise partial: all_or_nothing

port FileIndexFactory
  op create() -> FileIndex
    promise result: fresh
```

The [promise table](../../specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#53-the-shattering-table)
defines the permitted dimensions and values. The grammar reads an identifier
after `ordered_by` and between `input` and the colon. `deterministic` and
`display` are bare forms. For float tolerance, this grammar reads
`tolerance: exact`. The numeric bounds for `within` need their own syntax.

### Text predicates

Use `refine Name = Text where <predicate>` to name a text refinement.
`x` denotes the checked text. Predicates can include quoted text and calls
to pure model functions. A chain of ordering comparisons such as
`1 <= len_utf8(x) <= 255` stays within the v2 refinement predicate.
Continue a predicate on indented rows beginning with `and` or `or`.

```text
warrant filesystem v2 profile interface

refine Name = Text where 1 <= len_utf8(x) <= 255 and not contains(x, "/")
                         and x != "." and x != ".." and not contains(x, "\u0000")
refine Path = Text where len_utf8(x) <= 4096 and absolute_portable_path(x)

port FileSystem
  op read(path: Path) -> List<Name>
```

The scanner keeps the spelling of a quoted token, including its delimiters
and escapes. A quote must close before the physical line ends. See the
[refinement rules](../../specs/VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md#34-refinements-twig-style)
for the permitted model functions and how runtime guards use predicates.

### Examples and claims

Place named evidence at the left margin between other interface
declarations. Each body is one indented Warrant expression.

```text
warrant reachability v2 profile interface

port Search
  op reachable(start: Nat) -> List<Nat>

example one_node:
  reaches(0, [0]) == true

claim includes_start:
  forall node: Nat . reaches(node, [node]) == true
```

The grammar recognises the existing example and claim bodies. Resolution
and verification of their names and properties belong to the interface
checker and test kit.
