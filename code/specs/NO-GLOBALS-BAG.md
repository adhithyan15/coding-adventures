# NO-GLOBALS-BAG — every dependency behind an interface, injected by the composer

## The rule in one paragraph

Reusable code must never reach outside itself for anything: no stdin, stdout,
stderr, filesystem, environment, network, clock, randomness, processes,
platform FFI, thread spawning, statics, singletons, lazily-initialized
globals, and no direct calls into a stdlib facility or a concrete library
that provides any of those. Every need is declared as a narrow interface
(a trait, a callback record, a capability handle) owned by the core crate;
test doubles (fake, spy, fault-injecting) live next to the interface; concrete
implementations live in *other* crates that only the composing program knows
about. The composer creates the concretes and passes them in. The core never
names them.

## What counts as the globals bag

Anything the code obtains without being given it:

- standard streams (stdin/stdout/stderr) and any process-global handle;
- filesystem, environment variables, command-line arguments;
- network, sockets, DNS;
- wall-clock time, monotonic time, dates, timezones;
- randomness (OS RNG, seeded-global PRNGs);
- process control (spawn, exit, signals, pid);
- platform FFI and syscalls;
- `static` / `lazy_static` / `OnceLock` / single-threaded `RefCell` globals
  that smuggle shared state;
- a direct dependency on a concrete library for any of the above (importing
  the library *is* reaching into the bag — the interface must sit between).

Pure computation on given inputs is not in the bag. Data structures, math,
parsing, and deterministic algorithms need no seam.

## The pattern

1. **Interface in the core crate.** A small trait shaped around what the core
   actually needs — not what the provider offers. Methods take plain data and
   return plain data or a core-owned error; no provider types leak through.
2. **Doubles in the core crate.** At minimum: a null/no-op implementation (the
   default — the core assumes *nothing* is present) and a capture/spy
   implementation for tests. A failing implementation for fault injection
   where failure is meaningful.
3. **Concretes elsewhere.** The stdout writer, the file reader, the clock,
   the OS RNG each live in their own crate (or the composer's crate), known
   only to the composer. The core's dependency list must not name them.
4. **Composer wires.** Construction takes the implementations as parameters
   (constructor, builder, or setter — never a global registry, service
   locator, or ambient default the core reaches for on its own).
5. **Defaults assume absence.** If the composer passes nothing, the core runs
   with the null implementation. Existing behavior is preserved by updating
   each composer call site to pass what it used to get implicitly — a
   mechanical, auditable migration, never a silent ambient fallback.

## Why: the testing ladder this buys

Each rung is only possible because the rung below is seam-controlled:

1. **Unit** — call the core with doubles; deterministic, no environment.
2. **Property** — generate inputs against the interface contract.
3. **Fuzz** — hostile bytes through the same interfaces the core trusts.
4. **Fault injection** — failing doubles for every fallible operation (null
   alloc, broken pipe, clock jump, short read). Every failure surfaces as the
   core's typed error, never a panic, never UB.
5. **Chaos** — combine faults (fail the 3rd alloc *while* the sink errors)
   to prove error paths compose.
6. **SAT / model-check where possible** — the interface contract is small
   enough to state formally (see VER00); prove the core correct against the
   contract rather than against any one implementation.

A core that reaches into the bag can only ever be tested at rung 1, and only
in the environment it grabs. That is the definition of crappy code this rule
exists to prevent.

## Portability is the same rule, restated

A browser tab has no stdout, no filesystem, no processes. Bare metal may have
no OS at all. If the core only touches traits, a new target means new
concretes (console bridge, UART sink, fixed-buffer allocator) plus swapping
the platform rows — never surgery on the core. Every `std`-only item in a
core crate must be inventoried in one place (module docs) with its port
replacement named, so a future port is a checklist, not an excavation. See
the port table in `vm-core`'s `io` module for the worked form.

## Anti-patterns (all block review)

- `println!` / `eprint!` / `io::stdout()` anywhere but the stdout concrete.
- `std::time`, `rand`, `std::env`, `std::fs`, `std::process`, `std::net`
  outside a concrete implementation crate.
- `static` mutable state, global registries, `thread_local!` smuggling.
- Importing a provider crate directly into core code instead of through the
  core-owned interface.
- A "default" that secretly reaches the outside world when the composer
  passes nothing. Defaults are null, always.
- Test-only choices without production defaults, or production behavior that
  tests cannot observe (if the test can't see it, the seam is missing).

## Migrating incrementally

1. Inventory: grep the core for the bag (stdlib I/O, time, env, statics).
2. Cut one seam per change: trait + doubles + one concrete + composer
   wiring, keeping behavior identical (the old implicit behavior becomes the
   composer's explicit default, call site by call site).
3. Prove it: unit + fault tests through the new seam in the same change.
4. Record what is left: the remaining bag items stay listed in the port
   inventory until their seam lands. A missing seam is tracked work, not a
   quiet exception.

## Worked example

`vm-core`'s output path: the `OutputSink` trait, `NullSink` (default —
assumes nothing) and `VecSink` (capture) doubles, and `StdoutSink` in the
host-side crate; `VMCore::set_output_sink` is the composer's wiring point.
All five output builtins write through the injected sink; programs that
never install one emit nothing rather than touching a stream that may not
exist. Fault injection (failing sink → typed `write failed` error), capture
tests, and the browser/bare-metal ports all fall out of the one seam.
