# moslayout-compiler

Compiles `.mll` (Mosaic Layout Language) files into a typed layout IR and a part-map JSON.

## Role in the Mosaic stack

```
.mil  ──▶  mosmodel-compiler ──▶  interface descriptor JSON
                                       │
.mll  ──▶  moslayout-compiler ◀────────┘  ──▶  part-map JSON (→ mosstyle)
```

A `.mll` file answers exactly one question: *how are a component's primitives
arranged in space, and how do they wire to the component's slots?*

## Primitives

Node tags and prop names form a closed roster (`NODE_ROSTER`, quoted and
pinned by UI29 §2.5). It lists only what an emitter reads.

- A tag that is not on the roster must be `pkg::P::C` or a sibling component
  passed to `compile_with_components` / `validate_with_components`;
  otherwise `ErrorKind::UnknownPrimitive`.
- A prop a tag does not list is `ErrorKind::UnknownProp`. Visual nodes also
  take the UI36 size props, `background` and `state-when-<state>` (on a named
  part; the artifact builder checks the state against the `.msl`). A generic
  container whose `onClick` / `onTap` is an emit also takes that emit's
  parameter names (UI37).
- Both suggest the nearest valid name. Neither needs an interface.
- A bare tag that is both a kernel name and a sibling component is an error;
  write `pkg::P::Name` for the component.
- Call-site props of `pkg::P::C` are checked by `mosaic-package-resolver`.

| Name     | Children? | Common props                                |
|----------|-----------|---------------------------------------------|
| `Box`    | yes       | `onClick`, `onTap`, `width`, `height`, …    |
| `Row`    | yes       | same                                        |
| `Column` | yes       | same                                        |
| `Text`   | no        | `content:`                                  |
| `Image`  | no        | `source:`                                   |
| `Spacer` | no        |                                             |

## Syntax

```mll
layout Card {
  Column [ root ] {
    Text [ title ] ( content: slot: title )
  }
}
```

**Default authored children** — A reusable component with a `node` or
`list<node>` slot mounts caller-authored child subtrees in child position:

```mll
layout Surface {
  Column [ surface-root ] {
    slot: children
  }
}
```

The package resolver replaces this typed mount when a consumer writes
`Surface { ... }`. One default child mount is supported per layout; named child
regions are tracked separately by UI29-2.

## API

```rust
use moslayout_compiler::{compile, CompileOutput};

let src = r#"layout Button { Box [ root ] { Text [ label ] ( slot: label ) } }"#;
let out: CompileOutput = compile(src, None).expect("compile failed");

println!("{}", out.part_map_json);
// {"component":"Button","parts":[{"name":"root","primitive":"Box"},{"name":"label","primitive":"Text"}]}
```

`compile(source, interface_json)`:
- `source` — raw `.mll` source text
- `interface_json` — optional descriptor JSON from `mosmodel-compiler`; when
  supplied, all slot/emit references are validated against the declared interface,
  and every bare name in a name-reference position (`Text ( content: hello )`)
  must be an enclosing `For`'s `as:`/`index:` or a declared slot, spelt
  exactly (kebab or camelCase, never case-folded), else
  `ErrorKind::UnboundName` (UI29 §3.4). Literal positions (`true`/`false`,
  `KEYWORD_LITERAL_PROPS`), `For`/`If`/`Else` props and component call sites
  are exempt. Without an interface the check is skipped.
- With an interface, every identifier inside an expression
  (`( bodies[i] )`) must be `true`, `false`, or a slot or enclosing `For`
  binding **as emitters bind it**, camelCase-first-lower: `selectedIndex`,
  not `selected-index` (which would be copied out as a subtraction). `slot:` /
  `emit:` operands, `.name` and a string literal inside `[ … ]` are refused.
  The error says what to write, or suggests the nearest name (UI29 §3.4).
- A `For` takes `each:`, `as:` and `index:` at most once each. A repeat is
  `ErrorKind::InvalidPrimitiveUsage`, reported once per prop with its count
  (UI29 §3.1, #22424).
- A loop's `as:` and `index:` must bind different names as emitted:
  `as: note-type , index: noteType` is refused, naming both (UI29 §3.1).

## Running tests

```sh
cargo test -p moslayout-compiler -- --nocapture
```

After editing the canonical grammar, regenerate its embedded Rust form with:

```sh
cargo run -p moslayout-compiler --bin regen_grammar
```
