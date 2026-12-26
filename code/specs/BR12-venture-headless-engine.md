# BR12 — Venture: headless engine, layering and package map

> Renumbered from BR05 on 2026-12-26: BR05 is BR05-react-testing-dom.md.

**Status:** proposed (2026-12-26). Spec only: nothing described here as a
"target" package exists yet.

**Tracked by:** [#23134](https://github.com/adhithyan15/coding-adventures/issues/23134)
(this spec), epic [#23133](https://github.com/adhithyan15/coding-adventures/issues/23133)
(specs first) and epic [#23143](https://github.com/adhithyan15/coding-adventures/issues/23143)
(the split). Order of work: [#23268](https://github.com/adhithyan15/coding-adventures/issues/23268).

**Owner direction:**

- *"Venture should be available as a headless as well with no UI. The core of
  Venture shouldn't have UI assumptions to begin with for example. Rendering is
  one of many different options it comes with."*
- *"Code doesn't rely on concrete implementations. Instead things are written
  against interfaces. And each interface is injected."*
- *"The CSS engine should be swappable tomorrow. The same goes for the JS
  engine or the IndexedDB engine for example."*
- *"Each part should be a package or a combination of packages that can be
  tested and developed on its own without needing the whole app."*

**Builds on:** [BR01](BR01-venture-browser.md) (the browser),
[BR02](BR02-venture-completion-roadmap.md) (roadmap),
[BR03](BR03-html-tree-builder.md) (tree builder),
[BR04](BR04-repo-owned-dom.md) (the DOM port),
[spec 13](13-capability-security.md) (capabilities),
[VER00](VER00-verified-shipping-program.md) §8 (capabilities as arguments).

**Sibling specs, not yet written:** BR07 app kit (#23137), BR08 contracts,
fakes and fault matrix (#23138), BR09 platform port (#23139), the V8C amendment
(#23140), UI94 app-painted surfaces (#23136).

**Rules applied:** `CLAUDE.md` rules 14 and 16 to 20.

---

## 1. What this replaces

BR01 says: "Venture sits at the top of the stack. It is a **program** (not a
library) that consumes nearly every layer". **BR12 supersedes that sentence.**
Venture is a set of libraries. A browser window is one program assembled from
them; a command-line dumper and an embedded app view are others. Editing BR01's
text is #23141's job.

The reason is concrete. Today one crate, `venture-browser-core` (about 8,800
non-test lines: the lines before the first `#[cfg(test)]` in `lib.rs` and in
`contenteditable.rs` at `4c1b6f2aac`), does all of this:

- it cannot load a page without a viewport and four text traits
  (`BrowserPagePipeline`, `lib.rs:7257`);
- it builds a concrete HTTP client (`lib.rs:968-1000`);
- it holds the names of 52 Mosaic slots and 36 events (`lib.rs:550-660`).

So there is no way to run Venture without a UI, no way to inject a network
fault below the fetcher, and no way to replace one subsystem without editing
the core.

## 2. Layers

Each layer may use the layers below it and never the ones above.

```text
   apps (browser, VisiCalc, Engram, demo)
   venture-app-kit                        chrome: controllers, effects, bridge
        │                                        │
   venture-surface (painted surface)             │
        │                                        │
   render (optional)   ◄── page, view contracts ─┤   style, layout, text, paint,
        │                                        │   viewport, hit test, overlays
   engine (headless)   ◄─────────────────────────┘   fetch, parse, DOM, forms,
        │                                            history, script, storage
   contracts                                         traits and plain data only
        │
   leaf rules                                        pure, bounded, solver-checked
```

The lines show what uses what, not every Cargo edge. In particular the
renderer does not depend on the engine crate, and chrome does not depend on the
renderer: they meet in `venture-page-contract` and `venture-view-contract`
(§4.2).

Beside the layers stand the **composition roots** (§7), thin assemblies such as
`venture-headless`, `venture-view` and `venture-shell`. Implementations hang
off the side too. They point at contracts, and only composition roots point at
them:

```text
   fetch-http ──► fetch-contract ◄── engine
   html-parser ─► html-contract  ◄── engine
   cascade ─────► style-contract ◄── render
```

Why each boundary is where it is:

- **Engine / render.** The test is: *can the answer be given with no viewport,
  font or pixel?* "What does this link point to?" is engine. "Which link is at
  (120, 40)?" is render.
- **Render / surface.** The renderer turns a committed document into a paint
  scene. The surface adds what a host needs: a frame buffer, input events and
  input-method state (UI94).
- **Surface / chrome.** The chrome is the browser's own user interface. An app
  embedding a page must not inherit an address bar or bookmarks.
- **App kit beside the chrome, not above it.** A packaged app uses the surface
  and the engine. It does not use the browser chrome. BR07 defines it.

Headless is the default build: the engine's dependency closure contains no
layout, paint, text-shaping, image-decoder or UI crate, and a CI check (#23146)
enforces it.

## 3. Package kinds and dependency rules

Every package in Venture's closure declares one kind. The dependency gate
(#23146) compares each package's `cargo metadata` edges with its kind.

| kind | contains | may depend on |
|---|---|---|
| **leaf** | pure rules and bounded arithmetic, fixed-width types, no I/O | leaf |
| **vocabulary** | shared plain data (`pixel-container`) | vocabulary, leaf |
| **data package** | generated tables only | nothing |
| **contract** (`*-contract`, plus `layout-ir`, `text-interfaces`, `paint-instructions`) | traits, plain data, `CONTRACT_VERSION`, fault enum | contract, vocabulary, leaf |
| **model** | deterministic state with no I/O and nothing to swap (history, form entry lists) | contract, vocabulary, data, leaf, model |
| **layer** | the libraries of the engine, renderer and chrome: they drive collaborators through contracts | contract, vocabulary, data, leaf, model, layer (same or lower) |
| **implementation** | one implementation of one contract | contract, vocabulary, data, leaf, model, helpers of its *own* subsystem |
| **adapter** | an implementation that accepts host authority (sockets, files, entropy, clock, fonts) | as implementation |
| **testkit** (`*-testkit`, and `venture-sim`) | recording fake, fault fake, conformance suite | its contract and that contract's dependencies, other testkits |
| **composition root** | constructs implementations and passes them in; test-only roots are marked | anything except another root |

A **layer** package also declares which layer it is in:
`layer = engine | render | chrome`. The gate allows engine < render < chrome,
so an engine package can never gain a render edge.

Some existing crates are general-purpose and are not part of any Venture
subsystem (`http1`, `http-core`, `tcp-client`, `tls-platform`, `storage-fs`,
`csprng`, `dsp-dct`, `css-parser`, the state-machine crates, `text-flow`, the
Mosaic app runtime). "Helpers of its own subsystem" does not cover them. The
gate file holds a **per-package allow-list of named non-Venture crates**, and
adding to it is a reviewed change.

Two rules carry the design:

1. **An implementation never depends on an implementation of another
   subsystem.** `html-parser` may use `html-lexer` (same subsystem). It may not
   use `dom-core`: tree operations go to a sink.
2. **Only composition roots name implementations.** A library that needs a
   collaborator takes it as a constructor or function parameter. There are no
   defaults, globals or service locators.

The **layer** and **model** kinds exist because not everything needs a
contract. There is one engine, and tests reach it by giving it fakes. A
history list has one right behaviour, so a trait in front of it would add a
layer and swap nothing. A layer package may still implement a contract: the
renderer implements the view contract so that chrome can be tested without it.

**Size.** About 1,500 lines of non-test source and one responsibility per
package; over 3,000 lines a split is required when the package is touched.
Every package does one meaningful job: no package that is a single trivial
function or only re-exports another. Generated tables live in data packages and
are exempt.

**Platforms.** No `cfg(target_os)` outside adapter packages. A composition root
picks adapters through capability-named Cargo features (BR09).

**Capabilities.** `required_capabilities.json` is empty for leaf, vocabulary,
data, contract, model, layer and testkit packages. An adapter declares the
authority it *accepts* (VER00 §8.6.4). Only composition roots hold and hand out
authority, attenuated to what the collaborator needs: the storage adapter gets
one profile directory, not the filesystem.

## 4. Contracts

### 4.1 What every contract has

- A `CONTRACT_VERSION` constant.
- **No implementation types** in any signature. Objects cross as plain data or
  as opaque, unforgeable handles.
- A table of what is **guaranteed**, what is **unspecified**, and every
  **fault**. It comes from the contract's Warrant spec (BR08). Anything not
  listed as guaranteed is unspecified, and the test harness is free to vary it.
  This is the defence against Hyrum's Law: behaviour nobody promised cannot
  quietly become behaviour somebody relies on.
- **Budgets** (bytes, counts, steps, deadline) as parameters, given per call or
  fixed when the object is built. Exceeding one is a typed fault, never a crash
  or a silent truncation. A consumer may lower a budget when delegating, never
  raise it.
- **No call waits on the network, on a timer or on another party.** Such work
  is a handle plus `poll`. This covers transport and fetch, and the scheduler's
  `next`.
- **CPU-bound and local-storage calls are synchronous and bounded by a budget;
  exceeding it is a typed fault.** This covers storage, persistence, entropy,
  image, style, layout, raster, URL and forms, and likewise the HTML parser,
  DOM, text, script, page view and clock. There is no async runtime, and the
  caller decides which thread runs a call, so the same engine works on a UI
  thread, a worker, wasm, or a port with no threads at all.
- **A wake-up.** Every pollable contract's implementation accepts a `Notifier`
  (one method, `notify()`, callable from any thread) at construction, and calls
  it when a pending handle may make progress. Without it a host must busy-poll
  or can hang. `Notifier` lives in the port contract.
- No `unsafe` in signatures and no panic across the boundary (§10).
- A `-testkit` crate (§4.3).

Hot paths stay coarse: style and layout take the whole document in one call,
not one call per node, so dynamic dispatch is not paid per node. The style
contract's PR adds a microbenchmark (VER07) to check that.

The Rust below **sketches the trait surface**. Each contract's own PR fixes the
final names, and that PR updates this section.

### 4.2 The contracts

| subsystem | contract crate | first implementation | issue |
|---|---|---|---|
| port: clock, randomness, wake-up | `venture-port-contract` | `venture-clock-os`, `venture-entropy-os` | this spec |
| transport (bytes, names, TLS) | `venture-transport-contract` | `venture-transport-tcp`, `venture-transport-tls` | #23148, #23209 |
| fetch | `venture-fetch-contract` | `venture-fetch-http` | #23147 |
| URL | `venture-url-contract` | `url-parser` | #23164 |
| byte decoding, HTML parser and sink | `venture-html-contract` | `venture-text-decoder`; `html-parser`, later `html-tree-builder` (BR03) | #23192, #23164 |
| DOM | `venture-dom-contract` | `dom-core` | #23150 |
| forms | `venture-forms-contract` | `browser-form-controls` group | #23149 |
| CSS and style | `venture-style-contract` | `venture-style-cascade` | #23151 |
| layout | `layout-ir` | `layout-block` and its sibling `layout-*` crates | #23152 |
| text | `text-interfaces` | `text-native*`, bundled fallback | #23152 |
| paint and raster | `paint-instructions` | `paint-vm-*` | #23152 |
| image decoders | `venture-image-contract` | `image-codec-gif`, `image-codec-jpeg` | #23164 |
| script engine and page bindings | `venture-script-contract` | the V8C engine, `venture-dom-bindings` | #23155 |
| storage | `venture-storage-contract` | `venture-storage-memory`, then `venture-storage-fs` | #23153 |
| scheduler | `venture-scheduler-contract` | `venture-scheduler-loop` | #23154 |
| persistence (profile) | `venture-persistence-contract` | `venture-persistence-store`, `browser-bookmarks-file` | this spec |
| page (what an observer of the engine sees) | `venture-page-contract` | plain data, lent by `venture-engine` | this spec |
| page view (the renderer as others see it) | `venture-view-contract` | `venture-render` | this spec |

`layout-ir`, `text-interfaces` and `paint-instructions` already act as
boundaries, so they keep their names and gain a version, a guarantee table and
a test kit instead of a new crate in front of them.

A test kit is named after its subsystem: `venture-fetch-testkit`,
`venture-dom-testkit`, and so on; the three existing crates use
`layout-testkit`, `text-testkit` and `paint-testkit`.

#### Port

The two things every platform port supplies besides pixels and input (BR09),
plus the wake-up.

```rust
pub trait Clock {
    fn monotonic(&self) -> Monotonic;          // never goes backwards
    fn wall(&self) -> WallTime;                // may jump either way
}
pub trait Entropy { fn fill(&mut self, into: &mut [u8]) -> Result<(), EntropyFault>; }
pub trait Notifier: Send + Sync { fn notify(&self); }
```

They share one small crate because together they are what a port must supply.
Entropy is used for boundaries, identifiers, `Math.random` seeds and anything
security needs. TLS takes it through the TLS adapter. A failure is a fault; no
caller substitutes the clock or a constant.

#### Transport

The fetcher needs a socket, and a socket is where most network faults happen.
Putting a contract *under* HTTP lets the fault fake split, stall and cut the
byte stream that the real framing code reads.

```rust
pub trait Connector {
    fn connect(&mut self, to: &Authority, budget: &NetBudget) -> Result<ConnectId, NetFault>;
    fn poll_connect(&mut self, id: ConnectId) -> Poll<Result<Box<dyn Stream>, NetFault>>;
    fn cancel(&mut self, id: ConnectId);
}
pub trait Stream {
    fn read(&mut self, into: &mut [u8]) -> Poll<Result<usize, NetFault>>;
    fn write(&mut self, from: &[u8]) -> Poll<Result<usize, NetFault>>;
    fn close(&mut self);
}
```

Name lookup happens inside the pending connect. A TLS adapter is a `Connector`
that wraps another `Connector`. No TLS provider means HTTPS fails; it never
falls back to plain HTTP.

#### Fetch

```rust
pub trait Fetcher {
    fn start(&mut self, request: FetchRequest) -> Result<FetchId, FetchFault>;
    fn poll(&mut self, id: FetchId) -> Poll<FetchEvent>;   // Head, Chunk, End, Fault
    fn cancel(&mut self, id: FetchId);
}
```

One `start` is **one exchange**. A `Fetcher` does not follow redirects. The
engine does, using `redirect_step`, a total decision table in the leaf package
`venture-redirect-rules`; the contract depends on that package and names the
function as the rule a consumer applies. `http1-client` follows redirects today
and stops doing so; its only consumer in the workspace is
`venture-browser-core`.

Three things are fixed here so that implementations cannot each decide them:

- **The fetcher removes content encodings** (gzip and the like). Consumers see
  decoded bytes.
- **The engine applies cookies on every hop,** because it follows redirects.
- **`redirect_step` decides method and body only.** Whether the hop is
  *allowed* (origin, or `https` to `http`) is the `OriginPolicy`, checked
  separately on every hop.

`FetchEvent::Head` carries plain `SecurityInfo` (the scheme used and a
certificate summary). Without it the chrome cannot show a lock indicator and
the no-downgrade rule cannot be tested at the engine. Every request carries a
deadline.

The same trait serves `app://` assets (BR07): a routing `Fetcher` composed of
others, default deny.

#### URL

```rust
pub trait UrlResolver {
    fn resolve(&self, base: Option<&UrlRecord>, input: &str, budget: UrlBudget)
        -> Result<UrlRecord, UrlFault>;
}
```

`UrlRecord` is plain data owned by the contract, so fetch requests, history,
bookmarks and form submissions can hold URLs without naming a parser. That is
why this contract comes before all others (§9).

#### Byte decoding, HTML parser and sink

```rust
pub trait TextDecoder {
    fn decode(&mut self, bytes: &[u8], hints: &CharsetHints, last: bool, budget: DecodeBudget)
        -> Result<String, DecodeFault>;
}
pub trait HtmlParser {
    fn begin(&self, context: ParseContext, budget: ParseBudget) -> Box<dyn ParseSession>;
}
pub trait ParseSession {
    fn feed(&mut self, text: &str, sink: &mut dyn TreeSink) -> Result<ParseStep, ParseFault>;
    fn insert(&mut self, text: &str) -> Result<(), ParseFault>;          // document.write
    fn finish(&mut self, sink: &mut dyn TreeSink) -> Result<(), ParseFault>;
}
pub trait TreeSink { /* create, append, insert_before, reparent, set_attribute, queries */ }
```

`TextDecoder` covers BOM, HTTP charset and the `<meta>` prescan (#23192). Which
of them wins is a precedence rule in the leaf package `venture-charset-rules`.

`TreeSink` is not write-only. `create` returns an opaque handle, and the sink
answers a small fixed set of queries that tree construction needs for the
adoption agency and foster parenting (same node, element name, parent of,
template contents). #23164 lists the exact set.

`ParseStep` includes "a script element is complete": the parser stops, the
engine runs the script, and `insert` feeds `document.write` back in.

#### DOM

One contract with BR04's `DomPort`, not a second one. #23150 writes the Rust
trait by hand now and shares the conformance corpus with `DomPort`. When BR04's
contract-as-data (#22477) lands, generation replaces the hand-written trait.
Waiting for it would hold the whole split behind BR04.

```rust
pub trait Dom {
    fn root(&self) -> NodeKey;
    fn name(&self, key: NodeKey) -> Result<&str, DomFault>;
    fn attribute(&self, key: NodeKey, name: &str) -> Result<Option<&str>, DomFault>;
    fn text(&self, key: NodeKey) -> Result<Option<&str>, DomFault>;
    fn parent(&self, key: NodeKey) -> Result<Option<NodeKey>, DomFault>;
    fn child_count(&self, key: NodeKey) -> Result<u32, DomFault>;
    fn child_at(&self, key: NodeKey, index: u32) -> Result<NodeKey, DomFault>;
    fn apply(&mut self, mutation: Mutation) -> Result<(), DomFault>;   // whole or not at all
    fn retain(&mut self, key: NodeKey) -> Result<(), DomFault>;
    fn release(&mut self, key: NodeKey) -> Result<(), DomFault>;
    fn take_records(&mut self) -> Vec<MutationRecord>;                  // engine only
}
pub trait DomFactory { fn create(&self, budget: DomBudget) -> Box<dyn Dom>; }
```

Accessor methods, not a borrowed node struct, so that no implementation's
storage layout becomes part of the contract.

`NodeKey` is opaque and bound to one document. It is the engine's currency for
everything a pixel coordinate identifies today.

**A removed node is not a dead node.** Script keeps references to detached
nodes and inserts them again, so a detached node stays valid. A key becomes
invalid only when its node is unreachable from the document and has no retains;
using it after that, or with another document, is a fault. Script node wrappers
hold only keys and retain them. The node budget counts detached nodes that are
retained.

BR04's event and observer surface joins the trait in #23150.

#### Forms

`ControlKind`, `ControlState` and the other model types move here from
`layout-controls`, so form code builds without `layout-ir`. `ControlAppearance`
(how a control looks) stays on the render side.

```rust
pub trait FormModel {
    fn sync(&mut self, dom: &dyn Dom) -> Result<Vec<FormEvent>, FormFault>;
    fn state(&self, control: NodeKey) -> Result<ControlState, FormFault>;
    fn apply(&mut self, input: ControlInput) -> Result<Vec<FormEvent>, FormFault>;
    fn submission(&self, form: NodeKey, by: Option<NodeKey>) -> Result<FetchRequest, FormFault>;
}
pub trait FormModelFactory { fn create(&self, budget: FormBudget) -> Box<dyn FormModel>; }
```

A factory, because form state belongs to one document, and a new document is
built before the old one is replaced.

A chosen file reaches the form as a **read handle attenuated to that one file**
(`CLAUDE.md` rule 18), never as a path. The handle trait is part of this
contract and the host's file dialog supplies it.

#### CSS and style

```rust
pub trait SheetInspector {                       // what a headless engine needs
    fn imports(&self, sheet: &str, budget: StyleBudget) -> Result<Vec<Import>, StyleFault>;
    fn media_matches(&self, query: &str, media: &MediaContext, budget: StyleBudget)
        -> Result<bool, StyleFault>;
}
pub trait StyleEngine {                          // what a renderer needs
    fn compute(&mut self, dom: &dyn Dom, sheets: &[SheetSource], media: &MediaContext,
               states: &ElementStates, budget: StyleBudget) -> Result<StyleTable, StyleFault>;
}
```

The trait is split so the engine can discover `@import` and evaluate media
queries without pulling in a cascade. `MediaContext` is a parameter, never read
from a window. **Guaranteed:** an unparseable query, or one with an unknown
feature, does not match (#23121).

#### Layout, text, paint

`TextMeasurer` (in `layout-ir`), `FontResolver`, `FontMetrics`, `TextShaper`
(in `text-interfaces`) and `PaintScene` with its backends already have this
shape. #23152 adds versions, budgets, guarantee tables, fakes and conformance
suites.

Two entry points are missing and are needed before layout or a raster backend
can be swapped or faked:

```rust
pub trait LayoutEngine {   // in layout-ir
    fn layout(&self, boxes: &LayoutNode, constraints: Constraints, measurer: &dyn TextMeasurer,
              budget: LayoutBudget) -> Result<PositionedNode, LayoutFault>;
}
pub trait Rasteriser {     // in paint-instructions
    fn render(&mut self, scene: &PaintScene, budget: RasterBudget)
        -> Result<PixelContainer, RasterFault>;
}
```

#### Page

The engine and its observers meet here, in a crate with no engine code. A
renderer depends on it and not on `venture-engine`.

```rust
pub struct DocumentRef<'a> {           // lent, never owned
    pub revision: Revision,
    pub base_url: &'a UrlRecord,
    pub dom: &'a dyn Dom,
    pub forms: &'a dyn FormModel,
    pub resources: &'a dyn Resources,  // sheet texts and image bytes fetched so far
}
pub trait Resources {
    fn sheets(&self) -> &[SheetSource];
    fn image_bytes(&self, node: NodeKey) -> Option<&[u8]>;
}
pub enum EngineEvent {
    DocumentCommitted { navigation: NavigationId, revision: Revision },
    Mutated { revision: Revision, records: Vec<MutationRecord> },
    ScrollIntoView(NodeKey),
    // ... load outcomes, resource arrivals, window and clipboard effects
}
```

`TextRange` (node keys and offsets) lives here too. **The engine is the only
caller of `Dom::take_records`.** It republishes the records as `Mutated`, so
the renderer and script mutation observers both see them and neither drains the
other's.

#### Page view

Chrome and embedding apps need to scroll, zoom and highlight without naming the
renderer or linking a text backend. A host surface needs more. So the contract
crate has two traits, and one small one for delivering commits.

```rust
pub trait PageView {                                  // all that chrome uses
    fn configure(&mut self, size: Size, scale: f64) -> Result<(), ViewFault>;
    fn scroll(&mut self, command: ScrollCommand) -> Result<ScrollState, ViewFault>;
    fn scroll_state(&self) -> ScrollState;
    fn set_zoom(&mut self, percent: u16) -> Result<(), ViewFault>;
    fn hit_test(&self, at: Point) -> Option<Hit>;     // a NodeKey and a cursor
    fn highlight(&mut self, ranges: &[TextRange]) -> Result<(), ViewFault>;
}
pub trait CommitObserver {
    fn apply(&mut self, document: DocumentRef<'_>, events: &[EngineEvent]) -> Result<(), ViewFault>;
}
pub trait FrameSource { /* used only by venture-surface; defined with UI94 */ }
```

`FrameSource` is a named placeholder. UI94 fixes its signatures; it covers the
frame, damage or `needs_frame()`, cursor, input-method state (enabled, caret
rectangle), the accessibility tree delta, and pointer and selection input. If
its frame type needs `paint-instructions`, it moves to a crate of its own so
that chrome's dependency closure stays free of paint.

#### Image decoders

```rust
pub trait ImageDecoder {
    fn accepts(&self, media_type: Option<&str>, prefix: &[u8]) -> bool;
    fn decode(&self, bytes: &[u8], budget: DecodeBudget) -> Result<Frames, DecodeFault>;
}
```

The decoded-byte budget is checked **before** allocating. The engine fetches
image bytes under its policy; the renderer decodes them. A headless build links
no decoder.

#### Script engine and page bindings

Two traits, so that neither the JavaScript engine nor the DOM implementation
knows the other.

```rust
pub trait ScriptEngine {
    fn create_realm(&mut self, budget: ScriptBudget) -> Result<RealmId, ScriptFault>;
    fn evaluate(&mut self, realm: RealmId, source: &SourceText, steps: StepBudget)
        -> Result<Value, ScriptFault>;
    fn call(&mut self, realm: RealmId, function: Value, args: &[Value], steps: StepBudget)
        -> Result<Value, ScriptFault>;
    fn define_host_object(&mut self, realm: RealmId, object: Box<dyn HostObject>)
        -> Result<Value, ScriptFault>;
    fn run_job(&mut self, realm: RealmId, steps: StepBudget) -> Result<JobStep, ScriptFault>;
    fn interrupt_handle(&self, realm: RealmId) -> Option<InterruptHandle>;   // Send + Sync
    fn destroy_realm(&mut self, realm: RealmId);
}
pub trait PageScripting {       // what the engine sees; absent means scripting off
    fn attach(&mut self, page: PageContext<'_>) -> Result<(), ScriptFault>;
    fn run(&mut self, page: PageContext<'_>, source: &SourceText) -> Result<(), ScriptFault>;
    fn dispatch(&mut self, page: PageContext<'_>, event: DomEvent)
        -> Result<Disposition, ScriptFault>;
    fn detach(&mut self);
}
```

The **guaranteed** way to stop a script is the step budget
(`ScriptFault::BudgetExhausted`). A method taking `&mut self` could not be
called while `evaluate` runs on a single thread, so interruption from outside
is an optional, cloneable handle.

`PageContext` lends the DOM, forms, scheduler and, when the caller has one, a
`LayoutQuery`, for one call. So the bindings hold no ambient grant and cannot
keep the document alive. They call `Dom::apply`, never `take_records`.
`venture-dom-bindings` implements `PageScripting` over a `ScriptEngine`.

Script can ask geometry questions and the engine must not depend on layout, so
the consumer owns the question:

```rust
pub trait LayoutQuery {   // defined in venture-script-contract
    fn box_of(&mut self, document: DocumentRef<'_>, node: NodeKey) -> Option<Rect>;
    fn scroll_position(&mut self, document: DocumentRef<'_>) -> Option<Point>;
}
```

The renderer implements it, which is why the renderer depends on
`venture-script-contract`. It takes `&mut self` and the document because a
script may read `offsetWidth` straight after a mutation, and the renderer must
reflow on demand. `None` means no layout exists, and the bindings must handle
it. A reflow that exceeds its budget also answers `None`, and the renderer
reports the typed fault from its next `apply` or `frame`, so it is not silent.

#### Storage

Cookies, `localStorage`, IndexedDB and the HTTP cache have different semantics
but need the same thing underneath: transactional bytes, partitioned by origin,
with a quota.

```rust
pub trait ByteStore {
    fn begin(&mut self, partition: &Partition, mode: Mode, budget: StoreBudget)
        -> Result<Box<dyn Transaction>, StoreFault>;
}
pub trait Transaction {
    fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreFault>;
    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreFault>;
    fn delete(&mut self, key: &[u8]) -> Result<(), StoreFault>;
    fn scan(&mut self, range: KeyRange, limit: u32) -> Result<Vec<Entry>, StoreFault>;
    fn commit(self: Box<Self>) -> Result<(), StoreFault>;   // all or nothing
}
```

A `Partition` is either a web origin or the reserved profile partition, which
no web origin can name. The engine chooses it, never page script. Each web
storage feature is its own crate over `ByteStore` (cookies first, #23196).

The **IndexedDB engine** is itself swappable. When its era starts it should get
a contract crate of its own (open, upgrade, object stores, indexes, cursors),
so that this one stays small (§13, O12).

The first store is in memory. The first durable one is over `storage-fs`;
`storage-sqlite` is read-only today and cannot be a durable `ByteStore`. The
durable adapter must pass the crash-point cases of the conformance suite.

The existing `storage-core` crate is a different contract (namespaced records,
JSON metadata, leases). Venture does not depend on it directly.

#### Scheduler

```rust
pub trait Scheduler: Clock {           // Clock from the port contract
    fn post(&mut self, source: TaskSource, task: TaskId) -> Result<(), ScheduleFault>;
    fn post_after(&mut self, delay: Duration, task: TaskId) -> Result<TimerId, ScheduleFault>;
    fn cancel(&mut self, timer: TimerId);
    fn next(&mut self) -> Option<TaskId>;                 // the host loop pulls
    fn next_deadline(&self) -> Option<Monotonic>;         // how long it may sleep
}
```

Tasks are identifiers, not closures, so a test can list, reorder and replay
them. **Guaranteed:** order within one task source; a timer does not fire
early. **Unspecified:** order between sources, how late a timer fires, order of
equal-deadline timers across sources. Where HTML fixes an order (microtasks),
the engine implements it and does not delegate it.

#### Persistence (profile)

State the *browser* keeps, as opposed to state *pages* keep: bookmarks,
settings, saved history. Today's `BookmarkRepository` grows into it.

```rust
pub trait ProfileStore {
    fn load(&mut self, record: Record, max_bytes: u32) -> Result<Option<Versioned>, PersistFault>;
    fn replace(&mut self, record: Record, expected: Option<Version>, bytes: &[u8])
        -> Result<Version, PersistFault>;      // atomic; conflicts are faults (#23171)
}
```

It is a separate trait because it deals in versioned whole records, not in an
origin's keys. The default implementation, `venture-persistence-store`, sits
over `ByteStore` in the reserved profile partition, so a port supplies one
storage capability and not two. `browser-bookmarks-file` is the second
implementation.

### 4.3 Test kits

Each contract has `<name>-testkit` with three things. For the page contract,
which is plain data, the "fake" is a set of builders for documents and event
sequences.

- **Recording fake.** A small in-memory implementation that records every call,
  so a test can assert that something did *not* happen ("`DocumentOnly` fetched
  no CSS").
- **Fault fake.** Wraps the recording fake with a fault plan chosen by the
  test. It can produce **every** variant of the contract's fault enum, plus the
  lies a signature permits: success with wrong data, partial data, a `poll`
  that stays pending past the deadline, an out-of-range handle, a panic (in
  unwinding builds only, §10). A new fault variant without a way to inject it
  fails the kit's own test.
- **Conformance suite.** A function taking a factory for the implementation
  under test. It runs against the recording fake and every real implementation.
  Swapping an implementation is safe exactly to the extent this suite says.

The suite needs a negative control: a deliberately broken implementation that
it must reject.

| contract | the fault fake must include at least |
|---|---|
| port | backwards and frozen wall clock, entropy failure, all zeros and repeats, spurious notify |
| transport | refused, name not found, reset mid-read, one-byte chunks, stall, lost wake-up, bad certificate |
| fetch | truncation, wrong media type, redirect loop, oversized body, deadline exceeded, lost wake-up, wrong security info |
| URL | rejection, over-long result, scheme change |
| decoding and HTML | unknown or wrong charset, invalid sequences, stop after any token, sink call rejected, script pause at any point |
| DOM | budget exhaustion on any mutation, stale or foreign key |
| forms | hostile values, state change between validate and submit, unreadable file handle |
| style | budget exhaustion, unknown values, `NaN` and infinite lengths |
| layout, text, paint | non-finite or negative geometry, missing font and glyph, raster refusal |
| image | refusal, short frame, dimensions that disagree with the data |
| script | throw, runs until the step budget ends, re-entrant DOM call, out of memory |
| storage | quota, short write, corruption, crash before and after commit, conflict |
| scheduler | late and reordered timers, lost wake-up |
| persistence | missing, corrupt, newer version, concurrent writer |
| page | stale revision, missing resource, mutation records out of date |
| page view | invalid size, frame refusal, stale hit |

## 5. The headless engine API

`venture-engine` has no viewport, text metrics or pixels in any signature.

Today consumers read `BrowserDocument` and `BrowserRenderTree`, which are types
of `html-parser`. In the end state they are implementation types that do not
cross any boundary: forms, style and the engine read the `Dom` contract. §9
states the one interim exception.

```rust
pub struct EngineDeps {
    pub fetch: Box<dyn Fetcher>,
    pub urls: Box<dyn UrlResolver>,
    pub decoder: Box<dyn TextDecoder>,
    pub html: Box<dyn HtmlParser>,
    pub dom: Box<dyn DomFactory>,
    pub forms: Box<dyn FormModelFactory>,
    pub sheets: Box<dyn SheetInspector>,
    pub scripting: Option<Box<dyn PageScripting>>,
    pub storage: Box<dyn ByteStore>,
    pub scheduler: Box<dyn Scheduler>,
    pub entropy: Box<dyn Entropy>,
}
pub struct EngineConfig {
    pub policy: ResourcePolicy,       // DocumentOnly | WithScripts | All
    pub origins: OriginPolicy,        // what may be fetched at all
    pub media: MediaContext,
    pub budgets: EngineBudgets,
}
pub struct Hosts<'a> {                // lent for one call
    pub layout: Option<&'a mut dyn LayoutQuery>,
}
pub enum Progress {
    More,                                        // call advance again
    Idle { next_timer: Option<Monotonic> },      // sleep until then, or until notify
}
```

| group | operations |
|---|---|
| load | `new(deps, config)`, `advance(budget, hosts) -> Progress`, `stop()`, `pending()` |
| navigate | `navigate(request) -> NavigationId`, `reload()` |
| history | `back()`, `forward()`, `go_to(entry)`, `history()`, `visited(url)` |
| activate | `activate(node, Activation, hosts)`, `focus(node, hosts)`, `key_command(command, hosts)`, `access_key(key, hosts)` |
| forms | `control(node)`, `input(ControlInput, hosts)`, `submit(form, by, hosts)`, `reset(form, hosts)`, `files_selected(node, handles, hosts)` |
| find | `find(query) -> Vec<TextRange>` |
| observe | `document() -> DocumentRef<'_>`, `snapshot() -> DocumentSnapshot`, `page_info()`, `source()`, `take_events()` |

`Hosts` is a struct so that a later host question adds a field and changes no
signature.

Four behaviours define the engine.

1. **Nothing happens except inside a call.** `navigate` records intent;
   `advance` does bounded work and returns. There is no hidden thread, so a
   test or a minimal platform drives the engine completely (#23160). `Progress`
   says whether to call again at once, sleep until a timer, or wait for the
   `Notifier`. Each load ends exactly once: committed, failed or cancelled.
2. **Commit is explicit and atomic.** A new document replaces the old one in
   one step and emits `DocumentCommitted`. A failure, a cancel or a fault from
   a collaborator leaves the previous document and history untouched. A
   renderer is just an observer of commits and mutations.
3. **Effects are values.** Opening a window, downloading, printing, sharing,
   writing the clipboard and scrolling to a fragment are events such as
   `ScrollIntoView(node)`. The engine performs none of them.
4. **The snapshot is owned data.** `DocumentSnapshot` is a plain, bounded tree
   (node key, name, attributes, text, form state) stamped with a revision. It
   is what `venture-headless dump` prints and what tests compare.

**The pump.** The data path from engine to renderer is three calls, made by
whoever assembled both:

```text
   engine.advance(budget, hosts)
   events = engine.take_events()
   render.apply(engine.document(), &events)
```

Without CSS the engine cannot know that an element is visually hidden. `find`
therefore skips only what HTML itself says is not shown (`script`, `style`,
`template`, `hidden`, closed `details`), and a renderer may filter further.

## 6. UI assumptions to remove

All line numbers are `venture-browser-core/src/lib.rs` as of `4c1b6f2aac`
(unchanged at the time of writing).

| lines | assumption | goes to |
|---|---|---|
| 1-6, 56-70 | crate charter composes paint; unconditional layout, paint and text imports | split engine / render |
| 75-85, 6346, 6515, 3505 | fixed 8x18 text metrics; editor, focus and find overlays drawn into paint | `venture-render-overlays`, metrics injected |
| 302, 6716+ | fragment navigation resolves through positioned layout | engine resolves a node, emits `ScrollIntoView`; render scrolls |
| 550-660 | 52 slot names, `content-surface`, 36 event names, scroll command names | `venture-chrome-bridge`; scroll commands to the view contract |
| 662-897, 1637-1796, 3236-3268, 3591-3610 | scroll, zoom, scale, resize | `venture-render` |
| 946-967 | fetch trait declared in core | `venture-fetch-contract` |
| 968-1000 | concrete `HttpBrowserFetcher` (breaks `CLAUDE.md` rule 17) | `venture-fetch-http` |
| 1008-1020 | `BrowserPage` holds `paint` beside the document | engine page has no paint; render keeps its own output |
| 1077 | access-key modifier chord is a platform convention | `venture-chrome` |
| 1396-1545 | window, print, share, page-info and clipboard effects | `venture-chrome-effects`; download and cancel stay engine events |
| 1797-2230 | chrome events, `from_mosaic_event`, props, JSON bridge | `venture-chrome-bridge` |
| 2232-2690, 2691-3167 | `BrowserChromeController`, `BrowserHostController` | `venture-chrome` |
| 3169-3270 | `BrowserSession::new` needs `viewport_height`; holds viewport, zoom, scroll, find, focus | engine session without geometry |
| 3172, 3299-3330 | bookmarks inside the session | `venture-chrome` |
| 3612, 7078-7135 | links and image maps activate by pixel hit test | render maps a point to a `NodeKey`; engine `activate(node)` (#23158) |
| 3957-4048, 5143-6340 | file selection, submit, reset and key handlers take the pipeline | engine operations with no pipeline |
| 5202-5375, 5551, 5560, 6274-6340 | pointer, caret blink, IME rectangle, selection drag | `venture-render-editing` |
| 6690, 6716, 6964 | `execute`, `begin_execute` and subresource completion combine navigation with composition | engine commit; render observes |
| 7257-7300 | every load needs `BrowserPagePipeline` (viewport and four text traits) | deleted from the engine |
| 7303-7345, 7345+, 7531-7600 | layout and paint run on every load; media queries read the viewport | render; `MediaContext` injected (#23159) |

Also `contenteditable.rs:7` imports `html_to_paint::FocusRegion`: the editing
model stays in the engine and its geometry moves to render.

## 7. Composition roots

A composition root is thin: it chooses implementations, constructs them, grants
each the smallest authority, and passes them to library constructors that take
contracts. **Logic never lives in a root.** Whatever needs a test lives in a
layer package that a test can assemble from fakes. A root never depends on
another root, because it could not then choose that root's backends.

| root | assembles | does not link |
|---|---|---|
| `venture-headless` (`main` only, #23161) | `venture-driver`, the engine and its implementations | layout, paint, text, image decoders, UI |
| `venture-view` (#23166) | engine, renderer, `venture-surface`, text and raster backends picked by feature, decoders; exports the one ABI | chrome |
| `venture-shell` (#23163, #23167) | engine, renderer, surface, backends, chrome, effects, bridge and profile store, as a `MosaicApp` | |
| apps (BR07) | the surface or the engine, app-kit pieces and granted capabilities | chrome |

The driver API in `venture-driver` takes `EngineDeps`; only `venture-headless`'s
`main` builds real ones. Its dump commands are `--text`, `--dom`, `--links` and
`--forms`, and it must run on a machine with no display and no font.

## 8. Package map

Line counts for new packages are estimates from the current line ranges, not
measurements. "Contracts" below includes vocabulary and leaf packages.
A package in 8.1 and 8.2 is a **layer** of the stated layer unless marked
"(model)", "(leaf)", "(implementation)" or "(root)".

### 8.1 Engine (from `venture-browser-core` and its neighbours)

| target | responsibility | from | may depend on | est. lines |
|---|---|---|---|---|
| `venture-engine` | facade, session, history state, commit | core 1008-1023, 3169-3350, 6666-7110 | contracts, models, and the engine layers `venture-loading`, `-subresources`, `-interaction`, `-editing` | 1,500 |
| `venture-loading` | drive fetches and parsing for one navigation, redirects, error pages | core 7194-7968 load half | contracts, load machine, redirect rules | 700 |
| `venture-load-machine` (leaf) | load state machine: events in, actions out, one terminal outcome | new (#23160) | leaf | 300 |
| `venture-redirect-rules` (leaf) | `redirect_step` decision table | `http1-client` | leaf | 150 |
| `venture-charset-rules` (leaf) | which charset source wins | new (#23192) | leaf | 150 |
| `venture-subresources` | resource policy, discovery, pending and cancelled requests | core 1179-1395, 3517-3590 | contracts | 800 |
| `venture-interaction` | focus order, activation, access keys, disclosure, top layer, semantic keys | core 1024-1167, 3612-3660, 4115-5142, parts of 5594-6143 | contracts | 1,500 |
| `venture-editing` | contenteditable and control editing by key and command | `contenteditable.rs`, core parts of 5594-6345 | contracts | 1,400 |
| `venture-driver` | the headless driver API and dump formats | new (#23161) | engine, contracts | 500 |
| `venture-headless` (root) | `main`: build real `EngineDeps` and run the driver | new (#23161) | anything but a root | 200 |
| `venture-find` (model) | bounded text matching over document order | core 86-550, 3342-3516 | contracts | 600 |
| `browser-navigation` (model) | history list and visited set | itself | url contract | 410 today |
| `browser-form-controls` (implementation) | the forms implementation; split when touched: control model, validation, text editing, pickers (#23149) | itself (7,621) | forms, dom, url, fetch contracts; form submission model | under 1,500 each |
| `browser-form-submission` (model) | entry list and encoding | itself | forms, url, fetch contracts | 2,010 today |

The estimates for `venture-engine` and `venture-interaction` sit at the
ceiling. If either passes it, split along a second responsibility rather than
accept the excess.

### 8.2 Render, surface, chrome and roots

| target | responsibility | from | may depend on | est. lines |
|---|---|---|---|---|
| `venture-render` | observe commits; style, layout, paint; viewport, zoom, scroll, hit test; implements `PageView`, `CommitObserver`, `LayoutQuery` | core 662-897, 1637-1796, 3236-3268, 3591-3611, 7078-7135, 7303-7600 | page, view, script, style, layout, text, paint, image contracts; box construction and scene composition; **not** `venture-engine` | 1,500 |
| `venture-render-overlays` | caret, selection, focus ring and find highlight | core 75-85, 3505, 6346-6665 | `venture-render`, contracts | 700 |
| `venture-render-editing` | pointer selection, IME rectangle, visual line movement; emits `ControlInput` | core 5202-5375, 5551-5593, 6274-6345 | `venture-render`, contracts | 600 |
| `venture-surface` (render) | the UI94 provider logic over `PageView`, `FrameSource` and `Rasteriser` | `venture-browser-cairo`, `-macos`, `-windows` surface code | page, view, paint, port contracts | 1,000 |
| `venture-view` (root) | choose backends, export the one ABI | the same crates' ABI layers | anything but a root | 300 |
| `venture-chrome` (chrome) | chrome state reducer and controllers, bookmarks | core 2232-3167 | engine; view, script, persistence contracts; `browser-bookmarks` | 1,000 |
| `venture-chrome-effects` (chrome) | carry out window, print, share, page-info and clipboard effects through injected host contracts | core 1396-1636 | chrome, page contract | 300 |
| `venture-chrome-bridge` (chrome) | the `MosaicApp`: slot and event names, props, JSON codec | core 550-660, 1797-2230 | chrome, chrome effects, Mosaic app runtime (allow-listed) | 600 |
| `venture-shell` (root) | browser assembly | new | anything but a root | 200 |
| `browser-bookmarks` (model) | catalog; repository trait moves to persistence | itself | url, persistence contracts | 371 today |

Chrome depends on the engine layer directly, on purpose. It uses the whole
engine API, and an engine built from fakes is headless and cheap. There is no
engine trait, and none should be added.

The host-effect traits used by `venture-chrome-effects` (window, print, share,
clipboard) are defined by the platform port and Mosaic's standard effects
(BR09, #23183).

### 8.3 Implementations, and existing crates

| crate | target and change | allowed dependencies after the change |
|---|---|---|
| `venture-clock-os` (new, adapter) | real `Clock` | port contract |
| `venture-entropy-os` (new, adapter) | OS random source | port contract; `csprng` (allow-listed) |
| `venture-fetch-http` (new) | HTTP exchange over a `Connector`; decodes content encodings; no redirects | fetch, transport, url, port contracts; `http1`, `http-core` (allow-listed) |
| `http1-client` | folded into `venture-fetch-http`; framing arithmetic to a leaf package | as above |
| `venture-fetch-file` (new, adapter) | serve `file:` reads within one granted scope; present only when a root grants it | fetch and url contracts; a scoped file read handle, injected |
| `venture-transport-tcp` (new, adapter) | sockets and name lookup | transport and port contracts; `tcp-client` (allow-listed) |
| `venture-transport-tls` (new, adapter) | TLS over another `Connector` (#23209) | transport and port contracts; `tls-platform` (allow-listed) |
| `url-parser` | implements the URL contract | url contract |
| `venture-text-decoder` (new) | implements `TextDecoder` | html contract, charset rules |
| `html-parser`, `html-lexer` | emit to a `TreeSink`; drop `dom-core` | html contract, own lexer; state-machine crates (allow-listed) |
| `dom-core` | implements the DOM contract | dom contract |
| `venture-style-cascade` (new) | selectors, cascade, computed values, extracted from `html-to-layout` (#23151) | style, dom contracts; `css-parser` and its lexer (allow-listed) |
| `html-to-layout` (rest of 5,577) | box construction from computed style; render layer | style, dom, forms, layout contracts |
| `html-to-paint` (3,147) | scene composition; render layer; no fetch, concrete layout or concrete decoder | layout, text, paint, image contracts; box construction |
| `layout-*` | implement `LayoutEngine` | `layout-ir`, `text-interfaces`, own subsystem |
| `paint-vm-*` | implement `Rasteriser` | `paint-instructions`, `pixel-container`, own `paint-vm-runtime` |
| `text-native*` (adapters), bundled fallback | implement the text traits | `text-interfaces`; platform bindings (allow-listed) |
| `image-codec-gif`, `-jpeg` | implement the image contract | image contract, `pixel-container`; `dsp-dct` (allow-listed) |
| `venture-dom-bindings` (new) | `PageScripting` over a `ScriptEngine` | script, page, dom, forms, scheduler contracts |
| script engine (named by the V8C amendment, #23140) | implements `ScriptEngine` | script contract, own compiler and runtime crates |
| `venture-storage-memory` (new) | in-memory `ByteStore` | storage contract |
| `venture-storage-fs` (new, adapter) | durable `ByteStore` | storage contract; `storage-fs` (allow-listed) |
| `venture-scheduler-loop` (new) | task queues and timers over an injected `Clock` | scheduler and port contracts |
| `venture-persistence-store` (new) | `ProfileStore` over an injected `ByteStore` | persistence and storage contracts |
| `browser-bookmarks-file` (adapter) | second `ProfileStore` | persistence contract |

`venture-browser-visual-fixtures` stays as a test-only composition root.

### 8.4 Deletion list

| item | replaced by | when |
|---|---|---|
| `HttpBrowserFetcher` in core | `venture-fetch-http` | #23148 |
| `venture-browser-core` | the packages above; a temporary wrapper first | after #23163 |
| `venture-browser-qt` (8 lines re-exporting Cairo) | `venture-view` | epic #23165 |
| three name families of the Cairo ABI and the macOS and Windows ABIs | one ABI | #23166 |
| standalone AppKit app in `venture-browser-macos` (`lib.rs:193-555`, `main.rs`) | the Mosaic host | #23180 |
| hand-written `host/*/MosaicHost.*` and their five interaction test copies | generated runtime hosts and one scenario corpus | #23175, #23179-#23182 |
| hard-coded library names in `mosaic-emit-qt/src/pipeline.rs:458` | manifest-declared native libraries | #23168 |

Code scheduled for deletion gets P1 fixes only.

## 9. Migration order: contracts first

Extraction before contracts would move today's assumptions into new crate
names. So the order is:

1. **Make room.** Split `lib.rs` into modules with no behaviour change (#23144).
   Turn on the dependency gate (#23146), shrink-only from today's edges.
2. **Pin behaviour.** A characterisation suite drives the core through scripted
   fetch responses and faults (#23156). It must pass unchanged across the
   split and later becomes the engine's conformance suite. Its redirect cases
   must survive the fetcher ceasing to follow redirects, so the server is
   scripted as an **exchange table** (URL and method to response, including
   3xx), with a shim that follows redirects for today's core. It is not a fake
   fetcher that returns a final URL.
3. **Contracts and test kits**, each in its own PR with its Warrant spec, in
   this order:
   1. **URL** (the URL part of #23164). `UrlRecord` is carried by fetch
      requests, history, bookmarks and form submission.
   2. fetch (#23147); transport with the HTTP adapter moved out (#23148)
   3. forms (#23149)
   4. DOM (#23150, hand-written)
   5. scheduler (#23154)
   6. style (#23151)
   7. layout, text and paint (#23152)
   8. image decoders (from #23164), before render extraction
   9. storage (#23153)
   10. script (#23155)
   11. HTML parser sink (from #23164)

   #23164 is to be split into URL, image and HTML-sink issues to match. The
   port contract lands with its first consumer (#23148); persistence with its
   first consumer; the page and view contracts with #23157 and #23162.
4. **Extract the engine** (#23157), which may start once URL, fetch and forms
   exist, then activation by node key (#23158), resource policy and media
   context (#23159), pollable loading (#23160) and the headless program
   (#23161). A dependency is added to `EngineDeps` when its contract lands.
   `venture-browser-core` becomes a temporary render-layer wrapper that observes
   commits and composes paint, so hosts keep working.
5. **Extract render** (#23162), one concern per PR, then **chrome** (#23163),
   then the surface, view and ABI (#23166, #23167). Delete the wrapper.

No JavaScript, storage or scheduler implementation starts before its contract.

**The one temporary exception.** Waiting for the HTML sink before extracting
the engine would stall the whole split behind a parser rework. So #23157
extracts the engine while the document is still `html-parser`'s types:

- exactly one module in the engine layer, `legacy_document`, names
  `html-parser` types; everything else in the engine reads through it;
- the edge is a written exception in the dependency gate and the VER matrix,
  naming the HTML sink issue;
- §5's statement that `BrowserDocument` and `BrowserRenderTree` cross no
  boundary is the end state, not the interim;
- the exception is removed by, in order: the DOM contract (#23150), the arena
  DOM (#22468), the HTML sink, then forms, find and interaction switching to
  the `Dom` contract.

Render extraction reads `DocumentRef`, so it needs at least the read side of
the `Dom` contract. Whether `legacy_document` provides that or #23162 waits for
the sink is decided in #23157.

Each step updates this spec if the code disagrees with it (`CLAUDE.md` rule 9).

## 10. Testability requirements

These are properties of the design, tested in every package. BR08 specifies
the harness (`venture-sim`, #23232).

- **Each package builds and tests alone**, against contract crates, test kits
  and the leaf, model and layer packages its kind allows, with no app, host or
  implementation of another subsystem.
- **Every consumed fault is handled.** For each contract a package consumes, a
  test per fault (#23234). Handled means: no crash, hang or unbounded growth;
  state is either unchanged or a documented result; the user-visible outcome
  says it failed.
- **Correctness never depends on catching a panic.** The defences are no-panic
  discipline in every package (lints against `unwrap`, `expect`, `panic!` and
  unchecked indexing and arithmetic; fuzzing), atomic commit, and
  whole-or-nothing mutation. `catch_unwind` at the ABI is an extra layer for
  ports that unwind. Under `panic = "abort"` the process ends; no corrupted
  state survives because none survives at all. The fault fake's panic case runs
  only in unwinding builds and is reported as not run elsewhere.
- **Seeded perturbation.** Through the injected contracts only: wall clock
  skew, jumps and freezes (monotonic stays monotonic); timer lateness and
  order between sources; chunk boundaries and latency; partial reads and
  writes; iteration order; font metrics; budget refusal. A failure prints its
  seed, the seed is a test argument rather than an environment variable, and a
  failing seed becomes a regression case.
- **No test depends on wall-clock time or hash order.** Output that can be
  observed uses ordered collections or says its order is unspecified, and then
  the harness shuffles it.
- **Solver-checked rules** sit in leaf or model packages, without I/O: redirect
  decisions, charset precedence, message framing lengths, history index bounds,
  the load state machine (one terminal outcome, no stuck state), image and
  stride arithmetic, specificity, cookie matching, origin and asset-path
  confinement.
- **The repository bar applies** to every new package: at least 95% line and
  branch coverage, property tests for stated invariants, a fuzz target for each
  entry point taking external bytes, literate source, README, BUILD, sharded
  changelog and a truthful `required_capabilities.json`.

## 11. Security notes

Page content is hostile. The boundaries above are also where authority stops.

- A page gets no capability by default: no filesystem, no script-to-host
  bridge, and no network beyond the `OriginPolicy`, checked on every request
  and every redirect hop.
- Storage is partitioned by an origin the engine computes. The profile
  partition cannot be named by any origin.
- A file a user picks reaches the page's form as a read handle for that file
  alone, never as a path.
- Node keys and host objects are unforgeable handles.
- **Private and loopback addresses.** Which addresses a page may reach is the
  owner's open decision (#23105), and this spec does not make it. Whatever it
  is, `OriginPolicy` enforces it on the **address actually connected to, after
  name resolution**, on every request and every redirect hop. A check on the
  host name alone is bypassed by DNS rebinding. So the address is checked at
  connect time: the root injects the address rule into the transport adapter,
  which applies it to each resolved address and connects only to one that
  passed, without resolving again.
- **Schemes.** Every scheme is routed by the fetch contract's router
  (a composed `Fetcher`, default deny) or handled by the engine, after the URL
  contract has parsed it:
  - `http`, `https`: `venture-fetch-http`, subject to `OriginPolicy`.
  - `app:`: the asset `Fetcher` of BR07.
  - `file:`: `venture-fetch-file`, a separate `Fetcher`, present only when
    a composition root grants it an explicit, scoped file capability. Without
    the grant it is a fault. A network page cannot reach it by link load,
    subresource or redirect.
  - `data:`: decoded by the engine from the URL record, within the same
    decoded-byte budget. No network, and it grants no origin.
  - `about:`: documents the engine synthesises (`about:blank`). No fetch.
  - `javascript:`: never a fetch. It belongs to the script contract
    (`PageScripting`), does nothing when scripting is off, and is refused as a
    redirect target.
  - Any other scheme: a typed fault. It is never passed to the operating
    system by the engine.
- **Credentials on redirects.** A credential the caller set (`Authorization`)
  is dropped on a cross-origin redirect and is not restored by a later hop back.
  Cookies are chosen afresh for each hop by their own domain, path and security
  rules, never copied from the previous request.
- **Decompression.** The body budget counts **decoded** bytes, not bytes on the
  wire. The fetcher stops with a typed fault as soon as decoding would pass it,
  so a small compressed body cannot expand without bound.
- A contract is not a sandbox (`CLAUDE.md` rule 17). An implementation is
  still trusted code in the same process; the dependency gate, capability
  analysis and observed checks of VER00 §8 are separate layers.
- On a port that only aborts on panic, a panic that slips through lets a
  hostile page terminate the process, including an app that embeds Venture.

## 12. Out of scope

- App scheme, request handler and host bridge (BR07).
- Harness design, seed policy and Warrant generation (BR08). The generator is
  owned elsewhere; Venture only writes specs.
- Platform port, portable rasteriser and fallback font (BR09).
- The surface protocol between view and host (UI94).
- Script engine internals and DOM binding coverage (V8C).
- Which web features arrive in which era (BR02 re-cut, #23135).
- Sandboxing by process or thread isolation, multiple tabs, and extensions.
- Ports of the engine to other languages.

## 13. Open questions

One question is the owner's:

| # | question | recommendation |
|---|---|---|
| O1 | Is one real implementation plus a fake enough to call a subsystem swappable? (#23264) | yes, if the conformance suite has a negative control |

Two engineering questions are deliberately left until their era. They are not
designed here.

| # | question | when |
|---|---|---|
| O11 | `alert` and `confirm` need a synchronous answer from the host inside `evaluate`, which "effects are values" (§5) cannot give. How does a host reply to script? | ERA2 |
| O12 | Does IndexedDB get its own contract crate? The recommendation is yes (§4.2 Storage). | the IndexedDB era |
