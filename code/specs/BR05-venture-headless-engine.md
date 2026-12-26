# BR05 — Venture: headless engine, layering and package map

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
library) that consumes nearly every layer". **BR05 supersedes that sentence.**
Venture is a set of libraries. A browser window is one program assembled from
them; a command-line dumper and an embedded app view are others. Editing BR01's
text is #23141's job.

The reason is concrete. Today one crate, `venture-browser-core` (about 8,800
non-test lines in `lib.rs` and `contenteditable.rs`), does all of this:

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
        │                        │
   venture-app-kit          venture-shell        chrome, bookmarks, effects
        │                        │
        └────────►  venture-view ◄┘              one embeddable painted surface
                         │
                  render (optional)              style, layout, text, paint,
                         │                       viewport, hit test, overlays
                  engine (headless)              fetch, parse, DOM, forms,
                         │                       history, script, storage
                    contracts                    traits and plain data only
                         │
                    leaf rules                   pure, bounded, solver-checked
```

Implementations hang off the side. They point at contracts, and only
composition roots (§7) point at them:

```text
   fetch-http ──► fetch-contract ◄── engine
   html-parser ─► html-contract  ◄── engine
   cascade ─────► style-contract ◄── render
```

Why each boundary is where it is:

- **Engine / render.** The test is: *can the answer be given with no viewport,
  font or pixel?* "What does this link point to?" is engine. "Which link is at
  (120, 40)?" is render.
- **Render / view.** The renderer turns a committed document into a paint
  scene. The view adds what a surface needs: a frame buffer, input events and
  input-method state (UI94).
- **View / shell.** The shell is the browser *chrome*. An app embedding a page
  must not inherit an address bar or bookmarks.
- **App kit beside the shell, not above it.** A packaged app uses the view and
  the engine. It does not use the browser shell. BR07 defines it.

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
| **contract** (`*-contract`, plus `layout-ir`, `text-interfaces`, `paint-instructions`) | traits, plain data, `CONTRACT_VERSION`, fault enum | contract, vocabulary, leaf |
| **model** | deterministic state with no I/O and nothing to swap (history, form entry lists) | contract, vocabulary, leaf, model |
| **layer** | the libraries of the engine, renderer and chrome: they drive collaborators through contracts | contract, vocabulary, leaf, model, layer (same or lower) |
| **implementation** | one implementation of one contract | contract, vocabulary, leaf, model, helpers of its *own* subsystem |
| **testkit** (`*-testkit`) | recording fake, fault fake, conformance suite | its contract and that contract's dependencies, other testkits |
| **composition root** | constructs implementations and passes them in | anything |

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
layer and swap nothing.

**Size.** About 1,500 lines of non-test source and one responsibility per
package; over 3,000 lines a split is required when the package is touched.
Every package does one meaningful job: no package that is a single trivial
function or only re-exports another. Generated tables live in data packages and
are exempt.

**Platforms.** No `cfg(target_os)` outside adapter implementation crates. A
composition root picks adapters through capability-named Cargo features (BR09).

**Capabilities.** `required_capabilities.json` is empty for leaf, vocabulary,
contract, model, layer and testkit packages. An
implementation declares the authority it *accepts* (VER00 §8.6.4). Only
composition roots hold and hand out authority, attenuated to what the
collaborator needs: the storage adapter gets one profile directory, not the
filesystem.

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
- **Budgets** (bytes, counts, steps, deadline) as parameters. Exceeding one is
  a typed fault, never a crash or a silent truncation. A consumer may lower a
  budget when delegating, never raise it.
- **No blocking and no async runtime.** Long work is a handle plus a `poll`.
  The caller decides which thread runs it, so the same engine works on a UI
  thread, a worker, wasm, or a port with no threads at all.
- No `unsafe` and no panic across the boundary.
- A `-testkit` crate (§4.3).

The Rust below **sketches the trait surface**. Each contract's own PR fixes the
final names, and that PR updates this section.

### 4.2 The contracts

| subsystem | contract crate | first implementation | issue |
|---|---|---|---|
| transport (bytes, names, TLS) | `venture-transport-contract` | `venture-transport-tcp` (over `tcp-client`), `venture-transport-tls` (over `tls-platform`) | #23148, #23209 |
| fetch | `venture-fetch-contract` | `venture-fetch-http` | #23147 |
| URL | `venture-url-contract` | `url-parser` | #23164 |
| HTML parser and sink | `venture-html-contract` | `html-parser`, later `html-tree-builder` (BR03) | #23164 |
| DOM | `venture-dom-contract` | `dom-core` | #23150 |
| forms | `venture-forms-contract` | `browser-form-controls` group | #23149 |
| CSS and style | `venture-style-contract` | `venture-style-cascade` | #23151 |
| layout | `layout-ir` | `layout-block` and its sibling `layout-*` crates | #23152 |
| text | `text-interfaces` | `text-native*`, bundled fallback | #23152 |
| paint | `paint-instructions` | `paint-vm-*` | #23152 |
| image decoders | `venture-image-contract` | `image-codec-gif`, `image-codec-jpeg` | #23164 |
| script engine and page bindings | `venture-script-contract` | V8C engine, `venture-dom-bindings` | #23155 |
| storage and IndexedDB | `venture-storage-contract` | `venture-storage-memory`, one durable adapter | #23153 |
| clock and scheduler | `venture-scheduler-contract` | `venture-scheduler-loop` | #23154 |
| randomness | `venture-entropy-contract` | `venture-entropy-os` | this spec |
| persistence (profile) | `venture-persistence-contract` | `browser-bookmarks-file` | this spec |
| page view (renderer as seen by chrome and apps) | `venture-view-contract` | `venture-render` | this spec |

`layout-ir`, `text-interfaces` and `paint-instructions` already act as
boundaries, so they keep their names and gain a version, a guarantee table and
a test kit instead of a new crate in front of them.

A test kit is named after its subsystem: `venture-fetch-testkit`,
`venture-dom-testkit`, and so on; the three existing crates use
`layout-testkit`, `text-testkit` and `paint-testkit`.

#### Transport

The fetcher needs a socket, and a socket is where most network faults happen.
Putting a contract *under* HTTP lets the fault fake split, stall and cut the
byte stream that the real framing code reads.

```rust
pub trait Connector {
    fn connect(&mut self, to: &Authority, budget: &NetBudget) -> Result<Box<dyn Stream>, NetFault>;
}
pub trait Stream {
    fn read(&mut self, into: &mut [u8]) -> Poll<Result<usize, NetFault>>;
    fn write(&mut self, from: &[u8]) -> Poll<Result<usize, NetFault>>;
    fn close(&mut self);
}
```

A TLS adapter is a `Connector` that wraps another `Connector`. No TLS provider
means HTTPS fails; it never falls back to plain HTTP.

#### Fetch

```rust
pub trait Fetcher {
    fn start(&mut self, request: FetchRequest) -> Result<FetchId, FetchFault>;
    fn poll(&mut self, id: FetchId) -> Poll<FetchEvent>;   // Head, Chunk, End, Fault
    fn cancel(&mut self, id: FetchId);
}
pub fn redirect_step(status: u16, method: Method, hops: u8, limit: u8) -> RedirectStep;
```

One `start` is **one exchange**. A `Fetcher` does not follow redirects. The
engine does, using `redirect_step`, a total decision table that is part of the
contract. Two reasons: the engine's resource policy must see every hop (a
redirect must not escape an allowed origin), and the method and body rules get
checked once instead of once per implementation. Every request carries a
deadline.

The same trait serves `app://` assets (BR07): a routing `Fetcher` composed of
others, default deny.

#### URL

```rust
pub trait UrlResolver {
    fn resolve(&self, base: Option<&UrlRecord>, input: &str) -> Result<UrlRecord, UrlFault>;
}
```

`UrlRecord` is plain data owned by the contract, so history, bookmarks and
forms can hold URLs without naming a parser.

#### HTML parser and sink

```rust
pub trait HtmlParser {
    fn begin(&self, context: ParseContext, budget: ParseBudget) -> Box<dyn ParseSession>;
}
pub trait ParseSession {
    fn feed(&mut self, text: &str, sink: &mut dyn TreeSink) -> Result<ParseStep, ParseFault>;
    fn insert(&mut self, text: &str);                 // document.write
    fn finish(&mut self, sink: &mut dyn TreeSink) -> Result<(), ParseFault>;
}
pub trait TreeSink { /* create, append, insert_before, reparent, set_attribute, ... */ }
```

`ParseStep` includes "a script element is complete": the parser stops, the
engine runs the script, and `insert` feeds `document.write` back in. Byte
decoding (BOM, HTTP charset, `<meta>` prescan) happens before `feed` (#23192).

#### DOM

One contract with BR04's `DomPort`, not a second one. BR04's contract-as-data
(#22477) generates both the TypeScript port and this Rust trait.

```rust
pub trait Dom {
    fn root(&self) -> NodeKey;
    fn node(&self, key: NodeKey) -> Result<NodeView<'_>, DomFault>;
    fn apply(&mut self, mutation: Mutation) -> Result<(), DomFault>;   // whole or not at all
    fn take_records(&mut self) -> Vec<MutationRecord>;
}
pub trait DomFactory { fn create(&self, budget: DomBudget) -> Box<dyn Dom>; }
```

`NodeKey` is opaque and bound to one document: a key from another document, or
from a removed node, is a fault. It is the engine's currency for everything a
pixel coordinate identifies today. BR04's event and observer surface joins the
trait in #23150.

#### Forms

`ControlKind`, `ControlState` and the other model types move here from
`layout-controls`, so form code builds without `layout-ir`. `ControlAppearance`
(how a control looks) stays on the render side.

```rust
pub trait FormModel {
    fn sync(&mut self, dom: &dyn Dom) -> Vec<FormEvent>;
    fn state(&self, control: NodeKey) -> Result<ControlState, FormFault>;
    fn apply(&mut self, input: ControlInput) -> Result<Vec<FormEvent>, FormFault>;
    fn submission(&self, form: NodeKey, by: Option<NodeKey>) -> Result<FetchRequest, FormFault>;
}
```

#### CSS and style

```rust
pub trait SheetInspector {                       // what a headless engine needs
    fn imports(&self, sheet: &str, budget: StyleBudget) -> Result<Vec<Import>, StyleFault>;
    fn media_matches(&self, query: &str, media: &MediaContext) -> bool;
}
pub trait StyleEngine {                          // what a renderer needs
    fn compute(&mut self, dom: &dyn Dom, sheets: &[SheetSource],
               media: &MediaContext, states: &ElementStates) -> Result<StyleTable, StyleFault>;
}
```

The trait is split so the engine can discover `@import` and evaluate media
queries without pulling in a cascade. `MediaContext` is a parameter, never read
from a window.

#### Layout, text, paint

`TextMeasurer` (in `layout-ir`), `FontResolver`, `FontMetrics`, `TextShaper`
(in `text-interfaces`) and `PaintScene` with its backends already have this
shape. #23152 adds versions, guarantee tables, fakes and conformance suites.

Two entry points are missing and are needed before layout or a raster backend
can be swapped or faked:

```rust
pub trait LayoutEngine {   // in layout-ir
    fn layout(&self, boxes: &LayoutNode, constraints: Constraints,
              measurer: &dyn TextMeasurer) -> Result<PositionedNode, LayoutFault>;
}
pub trait Rasteriser {     // beside paint-instructions
    fn render(&mut self, scene: &PaintScene, budget: RasterBudget) -> Result<PixelContainer, RasterFault>;
}
```

One addition, because script can ask geometry questions and the engine must not
depend on layout:

```rust
pub trait LayoutQuery {   // defined in venture-script-contract
    fn box_of(&self, node: NodeKey) -> Option<Rect>;   // None: no layout exists
    fn scroll_position(&self) -> Option<Point>;
}
```

The renderer implements it. Headless runs return `None`, which the bindings
must handle.

#### Page view

The chrome and embedding apps need to scroll, zoom, highlight and take frames
without naming the renderer or linking a text backend.

```rust
pub trait PageView {
    fn configure(&mut self, size: Size, scale: f64) -> Result<(), ViewFault>;
    fn scroll(&mut self, command: ScrollCommand) -> ScrollState;
    fn set_zoom(&mut self, percent: u16) -> Result<(), ViewFault>;
    fn hit_test(&self, at: Point) -> Option<Hit>;          // a NodeKey and a cursor
    fn highlight(&mut self, ranges: &[TextRange]);
    fn frame(&mut self) -> Result<PaintScene, ViewFault>;
}
```

UI94 defines the protocol from this view to a native host.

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
    fn evaluate(&mut self, realm: RealmId, source: &SourceText) -> Result<Value, ScriptFault>;
    fn call(&mut self, realm: RealmId, function: Value, args: &[Value]) -> Result<Value, ScriptFault>;
    fn define_host_object(&mut self, realm: RealmId, object: Box<dyn HostObject>) -> Result<Value, ScriptFault>;
    fn run_job(&mut self, realm: RealmId) -> Result<JobStep, ScriptFault>;
    fn interrupt(&mut self, realm: RealmId);
    fn destroy_realm(&mut self, realm: RealmId);
}
pub trait PageScripting {       // what the engine sees; absent means scripting off
    fn attach(&mut self, page: PageContext<'_>) -> Result<(), ScriptFault>;
    fn run(&mut self, page: PageContext<'_>, source: &SourceText) -> Result<(), ScriptFault>;
    fn dispatch(&mut self, page: PageContext<'_>, event: DomEvent) -> Result<Disposition, ScriptFault>;
    fn detach(&mut self);
}
```

`PageContext` lends the DOM, forms, scheduler and `LayoutQuery` for one call,
so the bindings hold no ambient grant and cannot keep the document alive.
`venture-dom-bindings` implements `PageScripting` over a `ScriptEngine`.

#### Storage and IndexedDB

Cookies, `localStorage`, IndexedDB and the HTTP cache have different semantics
but need the same thing underneath: transactional bytes, partitioned by origin,
with a quota.

```rust
pub trait ByteStore {
    fn begin(&mut self, origin: &Origin, mode: Mode) -> Result<Box<dyn Transaction>, StoreFault>;
}
pub trait Transaction {
    fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreFault>;
    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreFault>;
    fn delete(&mut self, key: &[u8]) -> Result<(), StoreFault>;
    fn scan(&mut self, range: KeyRange, limit: u32) -> Result<Vec<Entry>, StoreFault>;
    fn commit(self: Box<Self>) -> Result<(), StoreFault>;   // all or nothing
}
```

The `Origin` is chosen by the engine, never by page script. Each web storage
feature is its own crate over `ByteStore` (cookies first, #23196). The
**IndexedDB engine** is itself swappable, so when it arrives it gets a trait in
this crate (open database, upgrade, object stores, indexes, cursors) with one
implementation over `ByteStore`; another may bring its own database. That
surface is specified when its era starts.

The existing `storage-core` crate is a different contract (namespaced records,
JSON metadata, leases). An adapter over it is possible; Venture does not
depend on it directly.

#### Clock and scheduler

```rust
pub trait Clock {
    fn monotonic(&self) -> Monotonic;          // never goes backwards
    fn wall(&self) -> WallTime;                // may jump either way
}
pub trait Scheduler: Clock {
    fn post(&mut self, source: TaskSource, task: TaskId);
    fn post_after(&mut self, delay: Duration, task: TaskId) -> TimerId;
    fn cancel(&mut self, timer: TimerId);
    fn next(&mut self) -> Option<TaskId>;      // the host loop pulls
}
```

Tasks are identifiers, not closures, so a test can list, reorder and replay
them. **Guaranteed:** order within one task source; a timer does not fire
early. **Unspecified:** order between sources, how late a timer fires, order of
equal-deadline timers across sources. Where HTML fixes an order (microtasks),
the engine implements it and does not delegate it.

#### Randomness

```rust
pub trait Entropy { fn fill(&mut self, into: &mut [u8]) -> Result<(), EntropyFault>; }
```

Used for boundaries, identifiers, `Math.random` seeds and anything security
needs. TLS takes it through the TLS adapter. A failure is a fault; no caller
substitutes the clock or a constant. It is a separate crate because a port can
have a clock and no entropy source.

#### Persistence (profile)

State the *browser* keeps, as opposed to state *pages* keep: bookmarks,
settings, saved history. Today's `BookmarkRepository` grows into it.

```rust
pub trait ProfileStore {
    fn load(&mut self, record: Record) -> Result<Option<Versioned>, PersistFault>;
    fn replace(&mut self, record: Record, expected: Option<Version>, bytes: &[u8])
        -> Result<Version, PersistFault>;      // atomic; conflicts are faults (#23171)
}
```

### 4.3 Test kits

Each contract has `<name>-testkit` with three things.

- **Recording fake.** A small in-memory implementation that records every call,
  so a test can assert that something did *not* happen ("`DocumentOnly` fetched
  no CSS").
- **Fault fake.** Wraps the recording fake with a fault plan chosen by the
  test. It can produce **every** variant of the contract's fault enum, plus the
  lies a signature permits: success with wrong data, partial data, a `poll`
  that stays pending past the deadline, an out-of-range handle, a panic.
  A new fault variant without a way to inject it fails the kit's own test.
- **Conformance suite.** A function taking a factory for the implementation
  under test. It runs against the recording fake and every real implementation.
  Swapping an implementation is safe exactly to the extent this suite says.

The suite needs a negative control: a deliberately broken implementation that
it must reject.

| contract | the fault fake must include at least |
|---|---|
| transport | refused, name not found, reset mid-read, one-byte chunks, stall, bad certificate |
| fetch | truncation, wrong media type, redirect loop, oversized body, deadline exceeded |
| URL | rejection, over-long result, scheme change |
| HTML | stop after any token, sink call rejected, script pause at any point |
| DOM | budget exhaustion on any mutation, stale or foreign key |
| forms | hostile values, state change between validate and submit |
| style | budget exhaustion, unknown values, `NaN` and infinite lengths |
| layout, text, paint | non-finite or negative geometry, missing font and glyph, raster refusal |
| image | refusal, short frame, dimensions that disagree with the data |
| script | throw, never returns until interrupted, re-entrant DOM call, out of memory |
| page view | invalid size, frame refusal, stale hit |
| storage | quota, short write, corruption, crash before and after commit, conflict |
| scheduler | backwards and frozen wall clock, late and reordered timers, lost wake-up |
| entropy | failure, all zeros, repeats |
| persistence | missing, corrupt, newer version, concurrent writer |

## 5. The headless engine API

`venture-engine` has no viewport, text metrics or pixels in any signature.

Today consumers read `BrowserDocument` and `BrowserRenderTree`, which are types
of `html-parser`. They are implementation types, so they do not cross the new
boundaries: forms, style and the engine read the `Dom` contract instead.

```rust
pub struct EngineDeps {
    pub fetch: Box<dyn Fetcher>,
    pub urls: Box<dyn UrlResolver>,
    pub html: Box<dyn HtmlParser>,
    pub dom: Box<dyn DomFactory>,
    pub forms: Box<dyn FormModel>,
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
```

| group | operations |
|---|---|
| load | `new(deps, config)`, `advance(budget) -> Progress`, `stop()`, `pending()` |
| navigate | `navigate(request) -> NavigationId`, `reload()` |
| history | `back()`, `forward()`, `go_to(entry)`, `history()`, `visited(url)` |
| activate | `activate(node, Activation)`, `focus(node)`, `key_command(command)`, `access_key(key)` |
| forms | `control(node)`, `input(ControlInput)`, `submit(form, by)`, `reset(form)`, `files_selected(node, files)` |
| find | `find(query) -> Vec<TextRange>` where a range is node keys and offsets |
| observe | `snapshot() -> DocumentSnapshot`, `page_info()`, `source()`, `take_events()` |

Four behaviours define it.

1. **Nothing happens except inside a call.** `navigate` records intent;
   `advance` does bounded work and returns. There is no hidden thread, so a
   test or a minimal platform drives the engine completely (#23160). Each load
   ends exactly once: committed, failed or cancelled.
2. **Commit is explicit and atomic.** A new document replaces the old one in
   one step and emits `DocumentCommitted { navigation, revision }`. A failure,
   a cancel or a fault from a collaborator leaves the previous document and
   history untouched. A renderer is just an observer of commits and mutations.
3. **Effects are values.** Opening a window, downloading, printing, sharing,
   writing the clipboard and scrolling to a fragment are events such as
   `ScrollIntoView(node)`. The engine performs none of them.
4. **The snapshot is owned data.** `DocumentSnapshot` is a plain, bounded tree
   (node key, name, attributes, text, form state) stamped with a revision. It
   is what `venture-headless dump` prints and what tests compare.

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
| 550-660 | 52 slot names, `content-surface`, 36 event names, scroll command names | `venture-chrome-bridge`; scroll commands to render |
| 662-897, 1637-1796, 3236-3268, 3591-3610 | scroll, zoom, scale, resize | `venture-render` |
| 946-967 | fetch trait declared in core | `venture-fetch-contract` |
| 968-1000 | concrete `HttpBrowserFetcher` (breaks `CLAUDE.md` rule 17) | `venture-fetch-http` |
| 1008-1020 | `BrowserPage` holds `paint` beside the document | engine page has no paint; render keeps its own output |
| 1077 | access-key modifier chord is a platform convention | shell |
| 1396-1545 | window, print, share, page-info and clipboard effects | shell; download and cancel stay engine events |
| 1797-2230 | chrome events, `from_mosaic_event`, props, JSON bridge | `venture-chrome-bridge` |
| 2232-2690, 2691-3167 | `BrowserChromeController`, `BrowserHostController` | `venture-chrome` |
| 3169-3270 | `BrowserSession::new` needs `viewport_height`; holds viewport, zoom, scroll, find, focus | engine session without geometry |
| 3172, 3299-3330 | bookmarks inside the session | shell |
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
contracts. Logic never lives in the assembling code, so a test can assemble the
same library from fakes.

| root | assembles | does not link |
|---|---|---|
| `venture-headless` (CLI and driver API, #23161) | engine and its implementations | layout, paint, text, decoders, UI |
| `venture-view` (#23166) | engine, renderer, text and raster backends, decoders; one surface provider and one ABI | chrome |
| `venture-shell` (#23163, #23167) | the engine and view plus chrome, profile store and effects, as a `MosaicApp` | |
| apps (BR07) | the view or engine plus app-kit pieces and granted capabilities | chrome |

The headless driver API takes `EngineDeps`; only its `main` builds real ones.
Its dump commands are `--text`, `--dom`, `--links` and `--forms`, and it must
run on a machine with no display and no font.

## 8. Package map

Line counts for new packages are estimates from the current line ranges, not
measurements. "Contracts" below includes vocabulary and leaf packages.
Every package in 8.1 and 8.2 is of the **layer** kind unless marked
"(model)", "(leaf)" or "composition root".

### 8.1 Engine (from `venture-browser-core` and its neighbours)

| target | responsibility | from | may depend on | est. lines |
|---|---|---|---|---|
| `venture-engine` | facade, session, history state, commit | core 1008-1023, 3169-3350, 6666-7110 | contracts, models below | 1,500 |
| `venture-loading` | drive fetches and parsing for one navigation, redirects, error pages | core 7194-7968 load half | contracts, load machine | 700 |
| `venture-load-machine` (leaf) | load state machine: events in, actions out, one terminal outcome | new (#23160) | leaf | 300 |
| `venture-subresources` | resource policy, discovery, pending and cancelled requests | core 1179-1395, 3517-3590 | contracts | 800 |
| `venture-interaction` | focus order, activation, access keys, disclosure, top layer, semantic keys | core 1024-1167, 3612-3660, 4115-5142, parts of 5594-6143 | contracts | 1,500 |
| `venture-editing` | contenteditable and control editing by key and command | `contenteditable.rs`, core parts of 5594-6345 | contracts, forms | 1,400 |
| `venture-find` (model) | bounded text matching over document order | core 86-550, 3342-3516 | contracts | 600 |
| `browser-navigation` | history list and visited set (model) | itself | url contract | 410 today |
| `browser-form-controls` | forms implementation; split when touched: control model, validation, text editing, pickers (#23149) | itself (7,621) | forms, dom contracts | under 1,500 each |
| `browser-form-submission` | entry list and encoding (model) | itself | forms, url, fetch contracts | 2,010 today |

The estimates for `venture-engine` and `venture-interaction` sit at the
ceiling. If either passes it, split along a second responsibility rather than
accept the excess.

### 8.2 Render, view and shell

| target | responsibility | from | may depend on | est. lines |
|---|---|---|---|---|
| `venture-render` | observe commits; style, layout, paint; viewport, zoom, scroll, hit test; implements `PageView` | core 662-897, 1637-1796, 3236-3268, 3591-3611, 7078-7135, 7303-7600 | engine; style, layout, text, paint, image, view contracts | 1,500 |
| `venture-render-overlays` | caret, selection, focus ring and find highlight | core 75-85, 3505, 6346-6665 | render, contracts | 700 |
| `venture-render-editing` | pointer selection, IME rectangle, visual line movement | core 5202-5375, 5551-5593, 6274-6345 | render, editing, contracts | 600 |
| `venture-view` | surface provider and one ABI (composition root) | `venture-browser-cairo`, `-macos`, `-windows` ABI layers | anything | 1,200 |
| `venture-chrome` | chrome state reducer and controllers | core 2232-3167 | engine; view and persistence contracts | 1,000 |
| `venture-chrome-bridge` | Mosaic slot and event names, props, JSON codec | core 550-660, 1797-2230 | chrome, mosaic app contracts | 600 |
| `venture-shell` | browser composition root, window effects | core 1396-1636 | anything | 800 |
| `browser-bookmarks` | catalog (model); repository trait moves to persistence | itself | url, persistence contracts | 371 today |

### 8.3 Implementations, and existing crates

| crate | target and change | allowed dependencies after the change |
|---|---|---|
| `venture-fetch-http` (new) | HTTP exchange over a `Connector`; no redirects | fetch, transport, url contracts; `http1`, `http-core` (leaf) |
| `http1-client` | folded into `venture-fetch-http`; framing arithmetic to a leaf package | as above |
| `venture-transport-tcp` (new) | sockets and name lookup over `tcp-client` | transport contract; `tcp-client` (same subsystem) |
| `venture-transport-tls` (new) | TLS over another `Connector` (#23209) | transport and entropy contracts; `tls-platform` (same subsystem) |
| `url-parser` | implements the URL contract | url contract |
| `html-parser`, `html-lexer` | emit to a `TreeSink`; drop `dom-core` | html contract, own state-machine helpers |
| `dom-core` | implements the DOM contract | dom contract |
| `venture-style-cascade` (new) | selectors, cascade, computed values, extracted from `html-to-layout` (#23151) | style, dom contracts; `css-parser` and its lexer (same subsystem) |
| `html-to-layout` (rest of 5,577) | box construction from computed style; layer | style, dom, forms, layout contracts |
| `html-to-paint` (3,147) | scene composition; layer; no fetch, concrete layout or concrete decoder | layout, text, paint, image contracts; box construction |
| `layout-*` | implement `LayoutEngine` | `layout-ir`, `text-interfaces`, own subsystem |
| `paint-vm-*` | implement `Rasteriser` | `paint-instructions`, `pixel-container`, `paint-vm-runtime` |
| `text-native*`, bundled fallback | implement the text traits | `text-interfaces`, platform bindings |
| `image-codec-gif`, `-jpeg` | implement the image contract | image contract, `pixel-container`, `dsp-dct` |
| `venture-dom-bindings` (new) | `PageScripting` over a `ScriptEngine` | script, dom, forms, scheduler contracts |
| script engine (named by the V8C amendment, #23140) | implements `ScriptEngine` | script contract, own compiler and runtime crates |
| `venture-storage-memory` (new) | in-memory `ByteStore` | storage contract |
| `venture-storage-fs` (new) | durable `ByteStore` | storage contract; `storage-fs` (same subsystem) |
| `venture-scheduler-loop` (new) | task queues and timers over an injected `Clock` | scheduler contract |
| `venture-entropy-os` (new) | OS random source | entropy contract; `csprng` |
| `browser-bookmarks-file` | implements the persistence contract | persistence contract |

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
   split and later becomes the engine's conformance suite.
3. **Contracts and test kits**, each in its own PR with its Warrant spec:
   fetch (#23147), HTTP adapter moved out (#23148), forms (#23149), DOM
   (#23150), style (#23151), layout/text/paint (#23152), storage (#23153),
   scheduler (#23154), script (#23155), URL/HTML/image (#23164). Transport
   lands with #23148; entropy and persistence with their first consumer.
4. **Extract the engine** (#23157), then activation by node key (#23158),
   resource policy and media context (#23159), pollable loading (#23160) and
   the headless program (#23161). `venture-browser-core` becomes a wrapper that
   observes commits and composes paint, so hosts keep working.
5. **Extract render** (#23162), one concern per PR, then **shell** (#23163),
   then the view and ABI (#23166, #23167). Delete the wrapper.

No JavaScript, storage or scheduler implementation starts before its contract.

While a contract is missing, the engine may name the implementation directly
(likely for URL and HTML, whose contracts are lower priority than the engine).
Each such edge is a written exception in the dependency gate and the VER matrix
naming the issue that removes it.

Each step updates this spec if the code disagrees with it (`CLAUDE.md` rule 9).

## 10. Testability requirements

These are properties of the design, tested in every package. BR08 specifies
the harness (`venture-sim`, #23232).

- **Each package builds and tests alone**, against contract crates and test
  kits only, with no app, host or other subsystem's implementation.
- **Every consumed fault is handled.** For each contract a package consumes, a
  test per fault (#23234). Handled means: no crash, hang or unbounded growth;
  state is either unchanged or a documented result; the user-visible outcome
  says it failed.
- **Panics are contained.** A panic from an implementation must not corrupt
  engine state; atomic commit and whole-or-nothing mutation are what make this
  possible. Catching happens at composition and ABI boundaries and around calls
  on untrusted bytes.
- **Seeded perturbation.** Through the injected contracts only: wall clock
  skew, jumps and freezes (monotonic stays monotonic); timer lateness and
  order between sources; chunk boundaries and latency; partial reads and
  writes; iteration order; font metrics; budget refusal. A failure prints its
  seed, the seed is a test argument rather than an environment variable, and a
  failing seed becomes a regression case.
- **No test depends on wall-clock time or hash order.** Output that can be
  observed uses ordered collections or says its order is unspecified, and then
  the harness shuffles it.
- **Solver-checked rules** sit in leaf or model packages, or in a contract
  crate when the rule is part of the contract, always without I/O: redirect decisions, message
  framing lengths, history index bounds, the load state machine (one terminal
  outcome, no stuck state), image and stride arithmetic, specificity, cookie
  matching, origin and asset-path confinement.
- **The repository bar applies** to every new package: at least 95% line and
  branch coverage, property tests for stated invariants, a fuzz target for each
  entry point taking external bytes, literate source, README, BUILD, sharded
  changelog and a truthful `required_capabilities.json`.

## 11. Security notes

Page content is hostile. The boundaries above are also where authority stops.

- A page gets no capability by default: no filesystem, no script-to-host
  bridge, and no network beyond the `OriginPolicy`, checked on every request
  and every redirect hop.
- Storage is partitioned by an origin the engine computes.
- Node keys and host objects are unforgeable handles.
- A contract is not a sandbox (`CLAUDE.md` rule 17). An implementation is
  still trusted code in the same process; the dependency gate, capability
  analysis and observed checks of VER00 §8 are separate layers.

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

| # | question | current assumption |
|---|---|---|
| O1 | Is one real implementation plus a fake enough to call a subsystem swappable? (#23264) | yes, if the conformance suite has a negative control |
| O2 | `http1-client` follows redirects today. Does it stop, with the engine following them? | yes (§4.2, fetch) |
| O3 | Should persistence be a crate over `ByteStore` instead of its own contract? | separate: versioned whole records, no origin |
| O4 | Is a one-trait contract such as entropy within the package floor? | yes, its test kit and faults are a job of their own |
| O5 | How is a panic contained if a port builds with `panic = "abort"`? | unsolved; such a port loses that guarantee |
| O6 | Are `dyn` contracts fast enough on per-node DOM and style paths? | yes until measured; generics are allowed behind the same trait |
| O7 | May page bindings borrow the DOM per call, given that script holds node wrappers across calls? | wrappers hold `NodeKey`s only |
| O8 | Is `venture-view-contract` needed, or should chrome depend on the `venture-render` layer directly? | a contract, so chrome tests need no layout or text |
| O9 | Script geometry reads (`offsetWidth`) need layout brought up to date in the middle of engine work. How does the renderer get called? | the caller passes `&mut dyn LayoutQuery` into `advance` and `activate`, and it reflows on demand; the signature changes when bindings arrive |
| O10 | Which durable `ByteStore` first: over `storage-fs` or `storage-sqlite`? (#23153 allows either) | `storage-fs` |
