# @coding-adventures/forme-render-terminal

The first product-integrated non-web Forme backend. The default pure stage
turns routed `ContentNode` values into `TerminalBuffer` values; the named
`packageTerminal` pure stage collects them into an in-memory `DeployArtifact`.

```text
Stream<ContentNode> → render-terminal → Stream<TerminalBuffer>
                                        → package-terminal → DeployArtifact
```

The renderer consumes the same resolved Style IR and per-route Interactivity
IR as the HTML renderer. It applies supported color and text-emphasis rules as
renderer-owned ANSI SGR, strips authored terminal control bytes, preserves
portable text and HTML fallback text, and reports every unsupported style
property, raw node, asset reference, and dropped island in deterministic
`TerminalDegradation` data. It never resolves or executes island modules.
Hostile inputs fail closed: bounded descriptor snapshots reject proxies,
accessors, sparse arrays, cycles, and malformed AST/buffer shapes without
traversing symbol metadata; AST and raw-HTML traversal is bounded, with the raw
HTML limits enforced while parse5 builds the tree and shared by all of one
document's raw HTML: 20,000 nodes (`HtmlNodeBudgetExceededError`), and 100,000
attributes holding 2,097,152 code units of names and values
(`HtmlAttributeBudgetExceededError`); authored
control and Unicode-format characters are removed; and terminal text is capped
at 8 MiB per route.

The packager emits `<root>/<route>.ansi` and
`<root>/<route>.degradations.json` entries. It performs no I/O and declares no
capabilities; an emitter or deploy runner decides whether to persist or publish
the artifact. Routes and roots are checked as portable filesystem paths,
including Windows device names, segment limits, traversal, prototype-pollution
sink names, and case-insensitive file/ancestor collisions. Per-file, buffer,
file-count, and 64 MiB aggregate limits bound packaging. Buffer provenance
retains the canonical source-contributor hash, while a separate buffer revision
hashes source identity plus backend configuration and rendered evidence. The
packager accepts only printable text, tabs/newlines, and renderer-shaped ANSI
SGR; its artifact build ID hashes canonical ordered file paths and exact UTF-8
contents after malformed Unicode is rejected.

The Coding Adventures blog fans the router stream into both HTML and terminal
renderers with the same classless theme. Its clean and warm product acceptance
proves deterministic multi-backend output and fallback preservation.

## Validation

```bash
npm run build
npm run test:coverage
```

Coverage exceeds 85% for statements and branches and 90% for functions and
lines.

## TE04 fenced-block compatibility

Accepts exact canonical fenced fields through existing bounded snapshots. Info/name must agree, nonempty payload must end with LF, and terminal text uses the existing escape/control filtering. Metadata is never executed or printed.

See [TE04](../../../specs/TE04-gfm-extensions.md) for normalization,
source retention, compatibility and validation boundaries. Run package-local
`npm run build` when supplied and `npm test -- --coverage` after installing
local dependencies; BUILD fronts also install required sibling packages.
