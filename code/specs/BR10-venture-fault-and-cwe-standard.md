# BR10 — Venture: fault-injection and CWE standard

**Status:** specification. Nothing in this document is implemented. In
particular the checker script, the declaration schema and the weakness profile
data file that §6 names are **to be built**: they are proposed, not existing.
**Parents:** `CLAUDE.md` rules 16–20; [Spec 13](13-capability-security.md);
[VER00 §8](VER00-verified-shipping-program.md); [VER15](VER15-weakness-registry.md)
and [VER15a](VER15a-weakness-registry-v2-and-lane-matrices.md) (the weakness
registry, [`data/weakness-registry-v2.json`](data/weakness-registry-v2.json));
[CI-S16](CI-S16-no-monkey-patching.md).
**Scope:** every Rust package in the dependency closure of a Venture
composition root. Other languages are out of scope until Venture is ported.

**BR12** (§4.3, §10, §11: contracts, test kits, seeded perturbation) is the
Venture headless-engine and layering spec,
`code/specs/BR12-venture-headless-engine.md`. The per-contract fault tables and
the seeded harness tracked in issue #23138 are meant to satisfy the rules here.

## Motivation

A browser reads attacker-controlled bytes, talks to untrusted servers and runs
on hosts that fail. Venture's evidence that it survives this is uneven. State of
`main` and the in-flight Venture pull requests on 2026-12-26:

| area | state today | what this standard requires |
|---|---|---|
| transport faults | `http1-client` fails every operation with every `TcpError`, on GET and POST, across a redirect | the same shape for every injected collaborator, plus random multi-fault schedules |
| pure decoders, CSS | hostile input only; no collaborator to fail | hostile input **is** their fault model, but it must be stated, bounded by a limits value, and cut at every boundary (§5) |
| allocation failure | nobody tests it; Rust aborts | size-derived allocations are limit-checked and fallible; a peak-heap test proves the bound (§4.3, §5) |
| clocks | a still or evenly stepping fake | a seeded clock that stalls, jumps, saturates and lies (§4.1, §4.6) |
| CWE coverage | each reviewer's judgement | a declared list per package, and at least one failing exploit test per declared class, checked by CI (§2, §6) |

Three hard rules follow. They are the repository owner's requirements, stated
so that a script can check them.

- **H1. Every package declares its CWE classes** in one file,
  `code/specs/<pkg>.hardening.json` (§6.1). The classes come from the matrix
  in §3 for the package's kinds; a package may add classes and may not omit one.
- **H2. Every declared class that is applicable has at least one exploit
  test**: a test that attempts a concrete attack of that class through the
  package's real public API and asserts that it fails safely (§2). A class
  that cannot occur is closed as `excluded` with a reason a machine verifies
  (§3.8); it is never left blank.
- **H3. Every injected collaborator has every fault injected at every call
  site**, and the component is shown to handle each gracefully (§4).

"No exceptions" means: a package whose source a PR touches must satisfy H1–H3
in that PR. Evidence that needs infrastructure which does not exist yet is
listed in §7.3 by name; nothing else may be deferred.

## 1. Terms

| term | meaning |
|---|---|
| kind | what a package does: `decoder`, `network`, `layout`, `engine`, `host`, `script`, `webpolicy`. A package may have several. Every package also has the `all` rows. |
| collaborator | anything a package receives through a parameter and calls: a trait object, a callback, a sink, a clock |
| pure package | a package with no collaborators and `"capabilities": []` |
| limits value | a plain-data struct of maximums (bytes, items, depth, work steps) passed by the caller, with safe defaults |
| exploit test | §2 |
| negative control | proof that the attack in an exploit test is real: it would have succeeded without the defence |
| fault plan | a deterministic description of which call fails, and how |

## 2. Exploit tests (H2)

### 2.1 Shape

An exploit test has four parts, in this order.

1. **Attack.** Build the canonical hostile input or call sequence for the
   class (the "exploit recipe" column of §3). Use the public API only. No
   `#[cfg(test)]` back door, no private function.
2. **Negative control.** Show the attack has teeth (§2.3).
3. **Safe failure.** Assert all that apply:
   - the call returns: no panic, abort, hang or stack overflow;
   - the result is a **specific** typed error variant, or a documented
     bounded result (`matches!(e, Error::TooLarge { .. })`, not `is_err()`);
   - no limit was exceeded: bytes allocated, items produced, calls made on a
     recording fake, work steps counted;
   - nothing forbidden left the package: no CR/LF in the request, no
     credential in the error text, no call to a collaborator after the refusal.
4. **Boundary.** Where the defence is a limit, test `limit - 1`, `limit` and
   `limit + 1`.

### 2.2 Naming, so a script can count

```
#[test] fn cwe_<id>_<what_the_attack_is>_<what_must_hold>()      // exploit
#[test] fn cwe_<id>_control_<what_it_shows>()                     // control, when separate
```

- `<id>` is the decimal CWE number, with no padding: `cwe_789_`, not `cwe789_`.
- One test, one CWE. A test that covers two classes is two tests sharing a helper.
- Tests live in `tests/cwe_*.rs`, or in `src/` under `#[cfg(test)]` when they
  need crate-private builders for the *input* (never to bypass the API).
- `#[ignore]`, `#[cfg(...)]` on a `cwe_` test, and an early `return` on a
  missing fixture are failures ([CI-S15](CI-S15-no-silent-test-skips.md)).
- Exploit tests run in **debug and release** (`cargo test` and
  `cargo test --release`). Overflow and `debug_assert!` differ between them,
  and release is what ships.

Example:

```rust
/// CWE-789: SOF0 declares 65535 x 65535; the decoder must refuse before
/// allocating, not after.
#[test]
fn cwe_789_declared_frame_size_is_refused_before_allocation() {
    let limits = DecodeLimits::default();
    let file = jpeg(&[dqt(0), sof0(65535, 65535, 0)], &[]);
    // Negative control: the declared size really is over the limit.
    assert!(65535usize * 65535 > limits.max_pixels);
    let before = peak_heap();
    let error = decode_jpeg_with_limits(&file, &limits).unwrap_err();
    assert!(matches!(error, JpegError::TooManyPixels { .. }));
    assert!(peak_heap() - before < 64 * 1024);
}
```

### 2.3 Negative controls

Required where practical. In order of preference:

| control | when | how |
|---|---|---|
| `unguarded-twin` | the defence is a check in front of a simple operation | the test holds a small deliberately unguarded copy of the operation and shows the attack succeeds against it: `(w as u16)` truncates; the naive matcher takes more than N steps; the naive request builder emits the CRLF |
| `limit-exceeded` | the defence is a limit | assert that the hostile input really exceeds the limit, and that the same input **succeeds** when the limit is raised |
| `reference-succeeds` | the defence rejects one malformed field | the same input with the one field made valid is accepted, so the rejection is for the stated reason |
| `none` | no control is possible | the declaration gives `control_reason` (§6.1); a reviewer accepts or rejects it |

The unguarded twin lives in the test file. It is never a feature flag, a
hidden parameter or a switch in the library.

## 3. The CWE matrix

How to read it. Each row is a class a package of that kind **must declare**.
"Exploit recipe" is the canonical attack the exploit test uses. "Further
evidence" is required **in addition to** the exploit test. Codes:

| code | evidence |
|---|---|
| **S-NP** | the no-panic lint set (§3.9) denied on non-test code |
| **S-NUM** | the numeric lint set (§3.9) denied |
| **S-UNSAFE** | `#![forbid(unsafe_code)]` in every library and binary crate root (the unsafe rule of §3.9), or the unsafe audit of §3.5 |
| **S-CAP** | `ca-capability-analyzer-rs` clean against `required_capabilities.json` (CAP001–003) |
| **S-DEP** | shipped dependency closure check (§3.9) |
| **F:** *property* | a fuzz target (VER06; until then a seeded mutation loop) asserting the property on every input |
| **P:** *property* | a property test (VER05) |
| **X:** *claim* | a SAT or constraint proof (`cdcl-sat`) of a bounded arithmetic or state claim |
| **A** | an allocator test binary (§4.3) |
| **FI** | fault injection per §4 |
| **R:** *question* | a question the reviewer must answer in the PR |

A class the VER15 registry already holds keeps its registry meaning; this
matrix adds the recipe and the Venture-specific evidence. Classes the
registry lacks are proposed as additions to it (§7.4), so there is one list.

### 3.0 All packages (`all`)

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **248** Uncaught Exception; **703/754/755** exceptional conditions; **617** Reachable Assertion | a panic is a denial of service, and an abort under `panic = "abort"`; one hostile page ends the embedding app | the shortest input reaching each `unwrap`, `expect`, index, slice, `assert!`, `RefCell` borrow and `unreachable!`: empty input, one byte, every proper prefix of a valid input, maximum-value fields | S-NP; F: never panics; R: is every remaining `#[expect]` of a no-panic lint backed by a named test or proof? |
| **190/191** Integer Overflow, Underflow | release builds wrap silently; sizes, offsets and specificity are attacker numbers | fields at `MAX`, `MAX-1`, 0; two factors whose product passes 2^32 and 2^64; `end - start` with `end < start`; counters incremented 2^16+1 and 2^32+1 times | S-NUM; X: the accepted range cannot overflow the type used; run in release |
| **197/681/195** Numeric Truncation, Conversion | `as` truncates and reinterprets silently | a value one above the target type's maximum (65536 into `u16`), a negative into unsigned, `NaN`/`inf`/`-0.0`/`1e308` into an integer | S-NUM (`as` is banned; `try_from` or a named saturating helper); P: conversion round-trips or errors |
| **1335** Incorrect Bitwise Shift | shift by ≥ width panics in debug, is masked in release | shift counts of width-1, width, 255 taken from input | S-NUM; exhaustive test over the count's domain |
| **369** Divide By Zero | integer `/` and `%` panic | every divisor from input set to 0: stride, block size, sampling factor, track count | S-NUM |
| **129/1285** Index, Position or Offset validation; **125** as a panic | safe Rust turns an out-of-range index into a panic, not a read, which is still CWE-248 | table ids, palette indices, back-references and offsets at `len`, `len+1`, `MAX` | S-NP (`indexing_slicing`, `string_slice`); F |
| **20/1284/1286** Input Validation, Quantity, Syntax | public fields and arguments are input too | zero, maximum and inconsistent arguments: `data.len() != w*h*4`, zero dimensions, `NaN` viewport, limits of 0 and `usize::MAX` | P: every public constructor and function is total over its argument types; R: are any invariant-bearing fields `pub`? |
| **400/770** Resource Consumption without limits | every size the input states is a request for memory or time | the largest input that fits each limit, and one unit more, for bytes, items, depth and work | limits value (§5); A: peak heap ≤ the declared bound; boundary tests |
| **789/1325** Allocation with Excessive Size; sequential allocation | a few header bytes can ask for gigabytes; many small allocations add up | declared size far larger than the data present; a count field of 2^32-1; a million tiny items | check before allocate; `try_reserve` for size-derived buffers; A |
| **834/835** Excessive Iteration, Infinite Loop | a loop whose progress depends on input | zero-length blocks, self-referencing offsets, a state that consumes nothing, a redirect or import cycle | every loop either consumes input or spends a counted budget; steps counted by a work meter (§4.7); F: steps ≤ f(input length, limits) |
| **674** Uncontrolled Recursion | stack overflow is an abort, and cannot be caught | nesting at depth limit-1, limit, limit+1, and 1,000,000, for every nestable construct | explicit depth limit or iteration; test on the smallest stack the port supports (wasm, 64 KiB thread) |
| **407** Algorithmic Complexity | quadratic work on linear input is a cheap attack | inputs of size n and 2n for the known bad shape; assert a counted-steps ratio ≤ 2.5, not wall time | injected work meter (§4.7); P over sizes |
| **252/392** Unchecked Return Value, Missing Report | `let _ =` and `Err(_) => break` turn damage into a silent success | truncate or corrupt at every position; the result must be an error or carry a damage report, never clean `Ok` | lints `let_underscore_must_use`, `unused_must_use`; F: truncation is never a clean success |
| **209/532** Sensitive Information in errors and logs | errors travel to pages, logs and bug reports | put a marker secret in every input that may carry one (URL userinfo, cookie, header, file path); assert no error `Display`/`Debug` contains it | R: does any error hold input bytes? lengths and offsets are preferred |
| **1104/1357/1395** Third-party components | Spec 13 Layer 0: what ships to customers is repo-owned | in a scratch copy, add a registry dependency to the shipped closure; S-DEP must fail. Add the same crate as a dev-dependency only; S-DEP must pass (both controls run in the checker's own tests, not per package) | S-DEP |
| **250/272/1220** Unnecessary privilege, coarse access control | a library that can open any socket is authority nobody granted | call every public entry point under a recording fake and assert no capability outside the declaration was used | S-CAP; no native default backend inside a reusable crate (rule 17) |
| **416/415/787/476/908** memory safety | only with `unsafe` or FFI | — | S-UNSAFE closes these as `excluded: forbid-unsafe`; otherwise §3.5 |

### 3.1 (a) Byte decoders and parsers (`decoder`)

Images, fonts, HTML/CSS lexers and parsers, compression, text decoding.

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **409/405** Data Amplification (decompression bomb) | LZW, DEFLATE, Brotli, run-length and `repeat()` expand small input | the highest-ratio stream for the format (LZW all-same-pixel, DEFLATE 1032:1, nested `repeat(1024, repeat(1024, …))`), sized to pass the output limit by one unit | output limit counts **decoded** units; stop at the limit, do not decode then check; X: product of nested counts is bounded |
| **130** Length Parameter Inconsistency | declared length disagrees with the data | length field larger than the remainder, smaller than the minimum, zero, and overlapping the next segment | F: bytes read ≤ input length; no read past a segment into the next |
| **131/193** Buffer Size Calculation, Off-by-one | stride, padding and MCU rounding | dimensions of 1, block-1, block, block+1; widths not divisible by the sampling factor | X: buffer size formula ≥ every index the loops produce, for all accepted dimensions |
| **1333** ReDoS; **185** Incorrect Regular Expression | grammar-driven lexers match with regexes | `a` repeated n then a non-match, for every token pattern with nested or overlapping repeats; n and 2n, counted steps | the engine is linear (automaton) or every pattern is proved free of nested ambiguous repeats; exhaustive pattern list in the test |
| **436** Interpretation Conflict | two readers of one file disagree, so a filter and the renderer see different content | files a reference decoder reads differently: duplicate tables, conflicting headers, trailing data, second frame | differential test against fixtures from an independent implementation; document which reading is chosen |
| **172/176/838** Encoding errors | text arrives in any charset, valid or not | overlong UTF-8, lone surrogates, truncated sequences at every chunk boundary, BOM that contradicts the label, NUL bytes | P: output is valid UTF-8 or a typed error; replacement is counted |
| **682** Incorrect Calculation (non-finite) | `NaN` and `inf` poison layout and compare unequal to themselves | `NaN`, `±inf`, `-0.0`, `1e308`, subnormals in every numeric field | P: every float leaving the package is finite; lint `float_cmp` |
| **776** Recursive Entity Expansion; **611** External Entity | only if XML/SVG is parsed | billion-laughs; an external entity naming `file:///` | entities are not expanded beyond a counted budget; external entities are never fetched |
| **1287/843** Type of input, type confusion | a tag or marker selects how later bytes are read | a tag that changes type mid-stream; a table used before it is defined or with the wrong class | P: state machine rejects out-of-order segments |

### 3.2 (b) Network and protocol (`network`)

HTTP, TLS, URL, cookies, redirects, name resolution policy.

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **93/113** CRLF Injection, HTTP Splitting | URLs, header values and agent strings are written to the wire | `\r\n`, bare `\r`, bare `\n`, `%0d%0a`, NUL, and Unicode that folds to CR/LF, in path, query, fragment, host, `Location`, every caller-set header | P: for any input the serialized head has exactly the intended line count; F on the request builder |
| **444** HTTP Request/Response Smuggling; **436** | framing disagreement with any intermediary | two different `Content-Length`; `Content-Length` with `Transfer-Encoding`; `+5`, `0x10`, ` 5 `, `5,5`; obs-fold; bare-LF line ends; chunk size with extensions and overflow; 1xx then final | strict grammar: reject, never guess; X: framing lengths |
| **601** Open Redirect; **918** SSRF; **441** Confused Deputy; **610** | a redirect or a page's URL makes the engine reach where the page could not | redirect to `127.0.0.1`, `[::1]`, `169.254.169.254`, `10/8`, `192.168/16`, `fc00::/7`, `0.0.0.0`, IPv4-mapped IPv6, and a public name that resolves to each; redirect to `file:`, `javascript:`, `data:`, `app:` | policy is checked on **every hop** and on the **connected address**; FI: DNS fake returning private, mixed and changing answers |
| **1389** Parsing Numbers with Different Radices; **180/177/174** canonicalization order, URL encoding, double decoding | a filter and the connector must agree on what the host is | `0177.0.0.1`, `0x7f.1`, `2130706433`, `127.1`, `%31%32%37…`, trailing dot, mixed case, IDNA/punycode look-alikes, `%2e%2e`, `%252e` | P: parse → serialize → parse is the identity; checks run on the parsed record, never the string |
| **350/346** Origin Validation (DNS rebinding) | the name was checked, a different address is used | resolver fake answers public first and private second; many answers; an empty answer; a TTL of 0 | resolve once, check, connect to the checked address (BR12 §11) |
| **295/297** Certificate validation, host mismatch | TLS | expired, not-yet-valid, self-signed, wrong name, wildcard misuse (`*.com`, `a.*.example`), NUL in a name, chain to an untrusted root, wrong key usage | FI: clock set to before and after validity; every validation failure is a distinct typed fault and never falls back |
| **319** Cleartext Transmission; **757** Downgrade | HTTPS must never become HTTP | `https` URL with no TLS provider; redirect `https` → `http`; server offering only a weak version or suite | typed fault, zero bytes written (recording fake) |
| **326/327** crypto strength and algorithms | TLS | offer of each disallowed suite, group and signature scheme | allowlist with a test listing every registry value outside it |
| **208/203** Timing and observable discrepancy | secret comparison: MAC tags, tokens, digest auth | inputs differing in the first and in the last byte | constant-time compare (`ct-compare`, VER06a/VER07a); no early return on secret data; R: does any error distinguish *why* a secret check failed? |
| **330/338/331/340/323** randomness, identifiers, nonce reuse | boundaries, nonces, session ids, port and id choices | FI: entropy fake returning all zeros, a repeat, a short fill, an error | entropy failure is a fault and nothing substitutes for it; P: no nonce repeats across N records |
| **212/200** Sensitive data sent onward | credentials on redirects, `Referer`, URL userinfo | cross-origin redirect after a request with `Authorization`, a cookie and a POST body; a hop back to the first origin | recording fake: the second request carries none of them; body is not replayed across origins |
| **565/614/1004/1275/384** cookies: validation, `Secure`, `HttpOnly`, `SameSite`, fixation | cookie store | `Secure` cookie set over HTTP; `Domain=com` and public suffixes; `__Host-`/`__Secure-` prefix misuse; sibling subdomain overwriting; 10,000 cookies; 1 MiB value | X: domain and path matching rules; per-host and total limits |
| **400** slow peers | one byte per timeout holds a connection forever | a transport fake delivering 1 byte per `read_timeout - ε` | an overall deadline and a minimum rate; FI clock |
| **345/354/494** authenticity and integrity | cached and resumed content, sub-resource integrity | body altered under a valid length; mismatched digest | integrity checked before use, not after |

### 3.3 (c) Layout, style and paint (`layout`)

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **407** Algorithmic Complexity | rules × selectors × nodes × ancestors; table and grid sizing; float placement; line breaking | n rules of `* * * … *` against a depth-d tree; 40,000 classes in one selector; n floats; an n×n table with spanning cells; one 1 MiB unbreakable word | a counted work budget whose exhaustion is a documented, deterministic, **final** result; steps(n) ratio tests |
| **789/770** | track counts, spans and repeats size arrays | `grid-column: 1000000000`; `span 4000000000`; `repeat(1024, repeat(1024, repeat(1024, 1px)))`; `rowspan=65534`; `column-count: 1e9` | clamp to named limits; X: total tracks ≤ limit for every nested repeat |
| **674** | box trees, `var()` and `calc()` nest | 100,000 nested boxes; `var(--a)` → `var(--b)` → `var(--a)`; 10,000-deep `calc((((…))))` | depth limits; cycle detection with a visited set, not a counter alone |
| **835** | fixed-point layout passes | percentages that depend on their container that depends on them; shrink-to-fit oscillation | pass count is bounded and the bound is tested |
| **190/197** | specificity, z-index, counters, coordinates | specificity past `u16`; `z-index: 2147483648`; `counter-increment: 9e18`; lengths of `1e308px` | saturating wide types; S-NUM |
| **682** non-finite geometry | one `NaN` spreads to every box | `NaN`/`inf` from `calc(1px / 0)`, a zero-sized font, a text measurer fake returning `NaN`, negative and infinite advances | P: every output rectangle is finite and non-negative; FI on the measurer |
| **451/1021** UI Misrepresentation, layering | layout can hide or cover security UI or another origin's frame | content positioned over reserved chrome regions; zero-opacity overlays; `pointer-events` tricks over a cross-origin frame | review at the page-view contract: R: can page layout reach pixels the page does not own? |
| **200** information exposure through style | `:visited` and font probing leak history and installed fonts | `a:visited` rules changing geometry; timing of visited vs unvisited | visited styling restricted to colour; the visited query is an injected collaborator whose calls a spy counts |

### 3.4 (d) Engine and orchestration (`engine`)

Scheduling, pollable handles, state machines, caches, storage (including IndexedDB).

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **362/366/367** Race, TOCTOU | check-then-use across a poll, a callback or a storage read | change the state between validate and commit: form value, permission, origin of a navigating frame, file size between stat and read | decisions are re-checked at commit, or the checked value is the one used; FI: random poll order (§4.6) |
| **672** Operation after Expiration; **825** | handles outlive what they name | use a handle after cancel, after close, after navigation; a handle from another engine instance; an out-of-range and a forged id | generation-tagged handles; every stale use is a typed fault |
| **1265** Unintended Reentrant Invocation | callbacks call back in: sink → parser, notifier → poll, script → DOM | a fake that re-enters the component from inside every callback | no `RefCell` borrow is held across a callback; re-entry is either supported or a typed fault, never a `BorrowMutError` panic |
| **841** Workflow enforcement; **696** order | load and navigation state machines | every event in every state, including after a terminal state; duplicate completion; completion after cancel | X: one terminal outcome, no stuck state (BR12 §10); P: model-based random event sequences |
| **404/772/459/460/401** release and cleanup | early returns and cancellation leak connections, timers, `Rc` cycles | fail or cancel at every step and count open resources on the recording fake afterwards; build a DOM cycle and drop it | resources are released on every path; A: live heap returns to baseline |
| **833/667** Deadlock, locking | a notifier may be called from any thread | notifier fake that calls `notify` while the engine holds its state; lost and duplicate wake-ups | no lock held across a collaborator call; FI |
| **770/400** queues and caches | unbounded task queues, timers, caches, history | 10^6 timers; a task that schedules two tasks; cache entries of maximum size; storage writes to quota | every queue and cache has a limit and an eviction rule; boundary tests |
| **502/20** Deserialization; **345/354** authenticity | stored data returns as input: profile, cache, IndexedDB | truncated, bit-flipped, newer-version and adversarially huge records at every offset; a record claiming another origin | stored bytes are parsed as hostile input (§3.1 applies); FI: storage fake returning corruption, short reads and crash before/after commit |
| **668/285/863** wrong sphere, authorization | storage and cache partitioned by origin | read with a key made by another origin; origin strings that normalize alike (`HTTP://A`, default port, trailing dot) | partition key is the engine-computed origin record, never a page-supplied string |
| **524/525/226** caches and reuse holding secrets | responses with credentials; reused buffers | authenticated response then an unauthenticated request for the same URL; a private window's entries read from a normal one | cache key includes credentials mode and partition; buffers are not reused across origins without clearing |
| **799** Interaction frequency | dialogs, downloads, navigations in a loop | 10^4 navigations or dialog requests in one task | rate limits are budget faults |

### 3.5 (e) Host, FFI and platform adapters (`host`), and any `unsafe`

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **119/125/787/416/415/476/908/824** memory safety | `unsafe` and foreign code remove the language's guarantees | lengths of 0, 1 and `isize::MAX`; a null, dangling, misaligned and aliased pointer from the foreign side; a callback that frees its owner; double close | Miri on every unsafe crate, blocking; the checked allocator and attack corpus of VER00 §8.3; every `unsafe` block has a `// SAFETY:` proof (`undocumented_unsafe_blocks`); unsafe is confined to a small adapter crate with a safe, tested wrapper |
| **676/758** dangerous functions, undefined behaviour | `transmute`, `from_raw_parts`, `set_len`, `get_unchecked`, `from_utf8_unchecked`, `assume_init`, hand-written `Send`/`Sync` | invalid UTF-8 into an unchecked constructor; a `set_len` past initialized data | each use listed in the declaration with its safe alternative considered; clippy `disallowed-methods` for the rest of the workspace |
| **248** panic across FFI | unwinding into foreign frames | a panic forced in every exported function and every callback | `catch_unwind` or abort at each boundary, by explicit choice; test in unwinding builds |
| **170/135/188/198** termination, wide strings, layout, byte order | C strings, UTF-16, `repr` and endianness | interior NUL, unterminated buffer, lone surrogate, struct with padding read as bytes | `repr(C)` and size/align assertions; conversions through checked constructors |
| **762/763/590** mismatched or invalid release | memory crosses allocators | free on the wrong side; free of an interior pointer | ownership rule per type stated in the header and tested |
| **22/23/36/59/41** Path Traversal, Link Following, equivalence | file adapters turn names into paths | `../`, absolute paths, `..\`, `%2e%2e/`, NUL, a symlink out of the root, case and Unicode-normalization twins, device names (`CON`, `NUL`), ADS (`file::$DATA`) | handles are descriptors, not prefixes (VER00 §8.6.4); negative test with a real symlink in a scratch directory |
| **367/377/732/276** TOCTOU, temp files, permissions | check then open; world-readable profile data | swap a file for a symlink between check and open; inspect created modes | open then check on the handle; exclusive create; explicit modes |
| **78/88** Command, Argument Injection | handing a URL or file to the OS | `x"; calc`, `-flag`, `$(…)`, `file:` with spaces, unknown schemes | the engine never passes an unknown scheme to the OS (BR12 §11); argument arrays, never a shell string |
| **426/427** search path | loading libraries and helpers | a planted library earlier on the path | absolute, verified paths |
| **362/820** data races | `unsafe impl Send/Sync`, callbacks from other threads | concurrent calls from two threads under a race detector | no hand-written `Send`/`Sync` without a proof; Miri with threads |
| **526/15** environment and configuration | ambient environment read by adapters | hostile environment values through the injected environment | adapters receive an environment capability; the core reads none (S-CAP) |

### 3.6 (f) Scripting and DOM bindings (`script`)

For when the script engine arrives. Declared now so the contract is designed
against it.

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **843/704** Type Confusion | a script value treated as the wrong host type | pass every value type to every binding argument; objects with getters that change type on second read; proxies | bindings convert once, into owned plain data, before any use |
| **416/672** lifetime of host objects | a node removed during its own event handler | a handler that removes, moves or reparents the target, its ancestors and the listener itself | unforgeable generation-tagged keys; mutation during iteration is defined |
| **1265** reentrancy | script calls DOM which calls script | getters, `toString`, `valueOf`, mutation observers and custom elements that re-enter at every conversion | step budget; conversions finish before the DOM is borrowed |
| **94/95** Code Injection, Eval | strings becoming code: `eval`, `Function`, `setTimeout("…")`, `javascript:`, event-handler attributes | each sink with a hostile string, with CSP allowing and forbidding it | one audited entry point for string → code, gated by policy |
| **1321/915** Prototype Pollution, mass assignment | host objects built from page-controlled keys | keys `__proto__`, `constructor`, `prototype`; setters on `Object.prototype` before a binding reads options | host-side dictionaries never read through the prototype chain |
| **674/834/400/770** | recursion, loops, memory under page control | infinite loop, deep recursion, `new Array(2**32-1)`, string doubling, timer floods | step, depth, heap and timer budgets; exhaustion is a typed fault that ends the script, not the process |
| **79/116** XSS, output encoding (including mutation XSS) | `innerHTML`, serialization and re-parsing | payloads that change meaning across parse → serialize → parse (`<svg><style>`, `<noscript>`, namespace switches) | P: serialize(parse(x)) re-parses to the same tree |
| **203/208** side channels through time | timers and shared memory make a clock | measure a cross-origin load or a cache hit with the script clock | script time comes from the injected clock, coarsened and jittered by policy; no shared memory without isolation |
| **502** structured clone and messages | values crossing realms | cyclic, huge, deeply nested and type-lying messages | depth and size budgets; hostile-input rules of §3.1 |
| **346/940/1385** message and socket origin | `postMessage`, WebSocket handshake | message from an unexpected origin; handshake without the right origin | the engine sets the origin; the page cannot name it |

### 3.7 (g) Web-platform security (`webpolicy`)

Policy lives in small, I/O-free model packages (BR12 §10), so each rule has a
constraint proof as well as exploit tests.

| CWE | Applies because | Exploit recipe | Further evidence |
|---|---|---|---|
| **346/285/863** Same-origin | every cross-document and cross-resource access | origin tuples differing in one field each; default vs explicit port; `about:blank` and `data:` inheritance; sandboxed (opaque) origins compared to themselves; `document.domain` | X: `same_origin` is an equivalence relation on tuples and opaque origins equal nothing else |
| **79/693** XSS, protection failure (CSP) | script, style and frame loads | each directive with allowed and blocked sources; nonce reuse; `'unsafe-inline'` with a nonce; `base-uri` hijack; redirect to an unlisted host; policy in a `<meta>` after the script | default deny when a policy is unparseable; P: adding a directive never allows more |
| **942/346** CORS | cross-origin reads | `Access-Control-Allow-Origin: *` with credentials; reflected origin with `null`; preflight skipped by a "simple" header that is not; redirect during preflight; cached preflight reused across credentials modes | X: the response-tainting decision table |
| **319/311** Mixed content | HTTPS page loading HTTP | active and passive sub-resources, form posts, redirects to HTTP, WebSocket `ws:` | block or upgrade by a table; nothing is fetched in clear before the decision (recording fake) |
| **601/939/94** Navigation and schemes | `file:`, `javascript:`, `data:`, custom schemes | network page linking, redirecting, framing and sub-resourcing `file:`; `javascript:` as a redirect target and in `href` with scripting off; top-level `data:` navigation; an unknown scheme; `app:` path traversal | scheme router is default-deny (BR12 §11); one test per scheme per entry route |
| **1021** Clickjacking | framing | a framed page with `X-Frame-Options: DENY`, `frame-ancestors 'none'`, conflicting headers, and nested ancestors of mixed origin | all ancestors are checked, not the parent alone |
| **352/1275** CSRF, `SameSite` | cross-site requests carrying cookies | cross-site POST, top-level GET, sub-resource and redirect chains for each `SameSite` value | X: the site-for-cookies decision |
| **918/441/1389** Private-network policy | a public page reaching loopback or a private address | every recipe of §3.2 SSRF, from a public origin, by fetch, image, form, frame, redirect and WebSocket | enforced on the connected address after resolution; the address rule is an injected policy with a recording fake |
| **1022** opener access | `target=_blank` | new window reading and navigating `opener` | `noopener` by default |
| **451/1007** spoofing, homoglyphs | what the user sees as the address | mixed-script and whole-script look-alike hosts, RTL overrides, very long hosts, `user@host` URLs | display form computed by a model package with a confusable table; P: display never shows userinfo as host |
| **200/212/359** privacy leaks | `Referer`, history, storage across sites | cross-origin navigation from a URL with a secret in its query; third-party storage access | referrer policy table (X); partitioned storage |
| **353/494/829** sub-resource integrity | third-party script and style | correct, wrong and malformed digests; multiple digests; integrity on a cross-origin no-CORS load | integrity mismatch is a load failure before any byte is used |

### 3.8 Excluding a class

A row may be closed `excluded` with one of these reasons. The list is closed,
and every reason on it is checked by a machine. No other reason is accepted,
and a reviewer's judgement is not a reason.

| reason | verified by |
|---|---|
| `forbid-unsafe` | checker: the three conditions of the unsafe rule in §3.9, and CAP002 clean |
| `capabilities-empty` | checker: `"capabilities": []` and S-CAP clean (closes path, command, temp-file and environment classes) |
| `no-capability:<category>` | checker: no declared capability of that category |
| `no-dependency:<family>` | checker: no crate of the named family (below) is in the shipped closure of §3.9, read from `cargo metadata` |

A **family** is a named list of crate names and name patterns, kept in one data
file next to the checker (to be built, proposed as
`code/scripts/venture_crate_families.json`). A capability usually arrives in
more than one crate, so naming a single crate would miss the others: excluding
`tls-platform` alone would not notice a `tls13-*` crate entering the build.
For example:

| family | members |
|---|---|
| `tls` | `tls-platform`, `tls13-*`, `rustls`, `openssl`, `native-tls` |
| `regex` | `regex`, `regex-automata`, `fancy-regex`, and the repository's own regex crates |

The check has a negative control: in a scratch copy, adding a member of the
family to the shipped closure must make the checker reject the exclusion. An
unknown family name is an error, not an empty family.

A row that none of these closes stays open until it has an exploit test. Adding
a reason is a change to this spec and to the checker, with a negative control
for the new check.

`excluded` never applies to the first eleven rows of §3.0: every package can
panic, overflow, truncate, over-allocate, loop and recurse. A package with no
recursive code still shows it, with a very large input run on a small stack.

### 3.9 The static sets

Set in the package's `Cargo.toml` `[lints]` table, so the existing
`cargo clippy … -D warnings` gate enforces them with no new CI step. Test
code may relax S-NP with `#![allow]` at the top of each test file; library
code may not.

| set | lints |
|---|---|
| **S-NP** | clippy: `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, `unimplemented`, `indexing_slicing`, `string_slice`, `get_unwrap`, `unwrap_in_result`, `panic_in_result_fn`, `exit`, `let_underscore_must_use`, `mem_forget`; rustc: `unused_must_use` |
| **S-NUM** | clippy: `arithmetic_side_effects`, `as_conversions`, `cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss`, `cast_precision_loss`, `float_cmp`, `integer_division_remainder_used` where division by an input occurs |
| **S-UNSAFE** | rustc: `unsafe_code = "forbid"`, or `"deny"` under the unsafe rule below; in `host` crates instead: clippy `undocumented_unsafe_blocks`, `multiple_unsafe_ops_per_block`, rustc `unsafe_op_in_unsafe_fn` |
| **S-DEP** | a script over `cargo metadata`: every package in the **shipped closure** (below) has `source == null` (path dependency). `cargo deny` (`sources`, `bans`) and `cargo audit` are ready-made tools for the same questions, and are required for any `host` crate that is allowed a shipped registry dependency such as `libc` |

**The unsafe rule.** The allocator test binaries of §4.3 need `unsafe`, so
"no unsafe" is stated over what each target is. A package meets it, and may
close memory-safety rows as `forbid-unsafe`, when the checker verifies all
three:

1. `#![forbid(unsafe_code)]` is in every **library and binary** crate root:
   `src/lib.rs`, `src/main.rs` and `src/bin/*`.
2. `[lints]` sets `unsafe_code` to `"forbid"`, or to `"deny"` when, and only
   when, the package has allocator test binaries. (`[lints]` also covers test
   targets, and `forbid` cannot be relaxed by them.)
3. `unsafe` appears only in the integration-test files that §4.3 names (the
   allocator binaries), each use with a `// SAFETY:` comment. Each such file
   relaxes the `deny` for itself with `#![allow(unsafe_code)]`.

**The shipped closure.** S-DEP governs what ships to customers, not what only
tests it. The closure starts at the crates that ship and follows **normal and
build** dependency edges, in every table form: `[dependencies]`,
`[build-dependencies]` and their `[target.*]` forms, including
`[target.*.dependencies]` for targets the checker does not run on, renamed and
`optional` entries included.

Dev-dependencies, and crates explicitly marked test-only, may come from a
registry, provided **no shipping crate reaches them through a non-dev edge or a
feature**. A test-only mark does not exempt a crate that a shipping crate can
reach; that is an S-DEP failure.

For example, a decoder may use `image` or `zune-jpeg` as a dev-dependency and
differential reference oracle (the CWE-436 recipe): the test decodes the same
file with both and compares. The same crate under `[dependencies]`,
`[build-dependencies]` or a `[target.*.dependencies]` table of a shipping crate
is a failure.

An `#[expect(lint, reason = "…")]` in library code is not a waiver. It is a
claim that the operation cannot fail, and the reason must name the test or
proof that shows it (for example an index proved in range by a `cdcl-sat`
proof). The checker lists every one. Generated files (`_grammar.rs`) follow
the same rule; the fix belongs in the generator.

## 4. Fault-injection standard (H3)

### 4.1 Catalogue: faults per collaborator kind

Every row is required for a package that takes that kind of collaborator.
"Lies" are results the signature permits but the contract forbids; code must
survive them without panicking, since an implementation is trusted code and
not proven code.

| collaborator | faults | lies |
|---|---|---|
| **byte stream** (read) | every error variant; `Ok(0)`/EOF at every byte offset; 1-byte reads; reads of random length; would-block forever; error after partial data | more bytes than asked; a length that disagrees with the buffer; data after EOF; `Ok(0)` that is not EOF |
| **byte stream** (write, flush, close) | every error variant on write, flush and close; short writes of 1 byte and 0 bytes; error on the final flush; close failing after success | accepted count larger than offered; success after close |
| **connector / resolver** | refused, unreachable, timeout, name not found; zero answers; one; many (1,000); answers mixing public, private, loopback, link-local and IPv4-mapped; a different answer on the second ask; cancel during connect | a stream for a different authority than requested |
| **clock** | stall (same value forever); jump forward by seconds, days, and to `MAX - 1`; saturation at `MAX`; random jitter per call; wall clock backwards and far future | monotonic clock going backwards |
| **entropy** | error; short fill; all zeros; all ones; the same block every call; a block repeated after N calls | — |
| **notifier / wake-up** | lost wake-up; duplicate; spurious (nothing ready); wake-ups reordered between sources; wake-up delivered re-entrantly, inside the call that registered it; wake-up from another thread | wake-up for a cancelled handle |
| **pollable handle** | pending forever (to the deadline); ready then pending; cancel at every poll index; drop without cancel; poll after completion; poll after cancel | an id never issued; an id from another instance |
| **allocation** | refusal of any single request above the limit-derived bound; refusal of the Nth size-derived reservation; budget exhausted mid-operation | — |
| **storage** | quota and disk full on every write; short write; corruption at every offset on read; missing; newer format version; crash before and after commit (reopen and check); concurrent writer; read-only | success with different bytes than written |
| **callback / sink / visitor** | refusal at every call; re-entry into the caller; a result at the edge of its type (`NaN`, empty, maximum); a panic (unwinding builds only, BR12 §10) | inconsistent answers to the same question |
| **scheduler / timers** | late, early-by-jitter, reordered and coalesced timers; a timer that never fires; 10^6 timers | firing after cancel |
| **budget** | refusal at every charge point | — |

### 4.2 How to inject, without monkey patching

Rule 20 forbids changing what the code under test did not define. All
injection is therefore by parameter.

- **Fault fakes are ordinary implementations** of the collaborator's trait,
  built by the test and passed in. A package with no seam gets a seam; it
  does not get a patch (CI-S16 R2).
- **Recording first.** Every fake records each call as
  `(index, operation, arguments summary)`. The call index is the fault site.
- **A fault plan is data:**

  ```rust
  pub enum Plan {
      Clean,
      FailAt { call: usize, fault: Fault },        // "fail the Nth call"
      Seeded { seed: u64, rate_per_1024: u16 },    // each call may fail
  }
  ```

  The same `Plan` type drives every fake of a contract, so one seed
  describes a whole run across collaborators.
- **Generators are local and seeded.** The fake owns a small PRNG seeded from
  the plan. No ambient randomness, clock or environment is read: a seed is a
  function argument (§4.6).
- **Until BR12's test kits exist**, a package keeps its fakes in
  `tests/support/`. When its contract crate lands, the fakes move to
  `<contract>-testkit` and the package deletes its copies. The kit's own test
  fails if a fault variant has no way to be injected (BR12 §4.3).

### 4.3 Allocation failure

Rust's default is to abort when allocation fails, and an abort cannot be
handled. The standard therefore makes large allocations *not fail by
surprise*, rather than pretending every `Vec::push` is recoverable.

1. **Classify allocations.** *Size-derived*: capacity computed from input
   (dimensions, counts, declared lengths, repeats). *Incidental*: small and
   bounded by a constant or by bytes already read.
2. **Size-derived allocations** must (a) be checked against the limits value
   with checked arithmetic **before** allocating, and (b) use
   `try_reserve_exact`, mapping failure to a typed error. They must also grow
   with the data that arrives, not with the size declared (`read_exact(64 MiB)`
   up front is a finding).
3. **Incidental allocations** may be infallible, on one condition: the
   package's declared peak-heap bound, a function of the limits, holds. That
   bound is a Warrant `bound` claim and is measured by test.
4. **Two allocator test binaries** (code **A** in §3) are the evidence:
   - *Peak*: a counting `#[global_allocator]` that forwards to `System` and
     records the high-water mark; the test asserts `peak ≤ bound(limits)` for
     the worst accepted shapes, and that a refused input allocated almost
     nothing. `image-codec-jpeg/tests/heap_bound.rs`, in pull request #23315 and not yet on
     `main`, is the model.
   - *Refusal*: the same allocator, armed by the test to return null for any
     request above a threshold just under the limit-derived bound. The hostile
     inputs are run; each must return its typed error. An infallible
     allocation on that path aborts the binary, which is the failure signal.
5. **Is a failing global allocator monkey patching?** No, under these
   conditions, and this standard asks CI-S16 to say so explicitly:
   - `#[global_allocator]` is a static **declared by the test binary's own
     crate**, chosen at link time. Nothing is replaced at run time, and
     CI-S16's RS1 pattern list does not include it. The test binary is a
     composition root, which is where concrete backends are chosen.
   - It appears **only in an integration-test file under `tests/`**, never in
     a library, and that binary holds **one test**, so no other test's
     behaviour changes.
   - It forwards every call it does not refuse to `System` unchanged, and it
     is armed and disarmed through its own statics by the test that owns it.
   - `std::alloc::set_alloc_error_hook`, `#[no_mangle] malloc` and preload
     interposition remain forbidden.
   - It is the only place `unsafe` is permitted in a package that otherwise
     forbids it, and each use carries a `// SAFETY:` comment (the unsafe rule
     of §3.9).
6. **Residual risk, recorded and not called passed:** real exhaustion on an
   incidental allocation still aborts. The bound in step 3 is what keeps that
   out of a page's reach. A shared, injected allocation budget across
   components (§5.3) arrives with the BR12 contracts.

### 4.4 What "handles gracefully" means

A fault is handled gracefully when **all** of G1–G8 hold. Each has an assertion.

| | requirement | assertion |
|---|---|---|
| G1 | no panic, abort, stack overflow or hang | the call returns within a counted number of collaborator calls |
| G2 | a typed error, specific to the fault and preserving its cause | `matches!` on the variant; `source()` returns the injected fault |
| G3 | no partial state corruption: the component is either unchanged or in a documented state | compare observable state with a snapshot, or with the state after a clean run of the documented prefix |
| G4 | resources released | the recording fake shows every opened stream closed, every handle cancelled, every timer cleared; live heap back to baseline |
| G5 | the component stays usable | the next operation with a clean plan succeeds, or the component reports a documented terminal state for every later call |
| G6 | no work after failure | no collaborator call after the fault except the cleanup G4 names; retries are bounded and counted |
| G7 | the error carries no secret | the marker-secret check of CWE-209 |
| G8 | deterministic | the same plan and seed give the same calls and the same result |

For pollable handles, add **cancellation**: for each poll index k, drive to k,
cancel or drop, and assert G3–G6 plus "a late wake-up for the cancelled
handle is harmless".

### 4.5 Exhaustiveness

1. **Enumerate.** Run each scenario once with `Plan::Clean` and record N
   calls. For every `call` in `0..N` and every fault the catalogue lists for
   that call's operation, run `FailAt { call, fault }` and assert G1–G8.
   Scenarios must between them reach every call site in the package: the
   test asserts that the set of `(operation, source location or label)` pairs
   seen under `Clean` equals a list in the test, so a new call site without a
   scenario fails the test.
2. **Randomize.** Run `Seeded` plans, in which several faults can occur in
   one run, including during cleanup. Assert G1, G2, G4, G6, G7 and G8.
3. **Lie.** One run per lie in the catalogue, asserting G1 and G2.
4. **Combine with input.** Faults are crossed with at least: the smallest
   valid exchange, one with every optional feature, and one at each limit.

### 4.6 Hunting Hyrum's Law

Anything a contract does not guarantee must vary under test, so that code
cannot come to rely on it. All variation enters through injected ports or
through test inputs; none through the environment.

| what varies | how |
|---|---|
| clock values | jitter clock: random non-negative steps including 0 and very large; random stalls; start values near 0 and near `MAX` |
| wall clock | jumps both ways, independent of the monotonic clock |
| timer and task order | scheduler fake orders ready work by a seeded permutation wherever the contract says "unspecified" |
| poll order and wake-up timing | the driver polls handles in seeded order, with spurious polls and delayed wake-ups |
| chunk boundaries | every streaming input is delivered whole, in 1-byte pieces, and in seeded random pieces; the result must be identical |
| partial reads and writes | seeded short counts |
| iteration order | observable output never comes from a `HashMap`/`HashSet`. Use ordered collections, or declare the order unspecified and let the harness shuffle it. A map keyed by attacker-controlled strings uses `BTreeMap` or a keyed hasher whose key comes from injected entropy; a fixed-seed hasher is a CWE-407 finding. `std`'s `RandomState` reads ambient entropy and is not available to a pure package |
| hash seeds | where a keyed hasher is injected, the seed varies per run |
| font metrics, measurer results | fake returns values scaled by a seeded factor |
| budget refusal point | the budget fake refuses at a seeded charge |

**Seeds.**

- The exploration entry point is a plain function, `explore(seed: u64)`.
- **CI** runs a fixed table: seeds `0..32`, plus every seed that ever failed,
  appended to `tests/seeds.rs` as a regression case with a comment.
- **Nightly** runs fresh seeds through a `harness = false` test target that
  takes them on its command line
  (`cargo test --test explore -- --from <S> --count <N>`); the workflow
  derives `S` from the run number and prints it. A failure prints the seed and
  the one-line command that replays it.
- A test never reads a seed, an iteration count or anything else from the
  process environment.

### 4.7 Work meters for CWE-407 and CWE-834

A test of a work bound needs a **step counter**. Wall time is noisy, and an
allocation count misses a loop that does not allocate. A library that loops
over input therefore exposes a **work meter** for its tests to read:

- it is **injected** through a parameter, with a production default that does
  nothing observable; it is never a global, a thread-local or a static
  (rules 16 and 20);
- it is test-only in its use, not hidden: an ordinary option on the public API,
  not a `#[cfg(test)]` back door (§2.1);
- it is charged once per unit of the loop whose growth is in question (byte
  consumed, backtrack, rescan, pass).

The exploit test asserts the bound on the counted steps. Its `unguarded-twin`
control counts the twin's steps the same way and shows that they **exceed the
bound**. Where a budget already counts the same steps (§5.2), the budget is the
meter.

## 5. Pure packages

A decoder has no collaborator to fail. The standard still applies, as follows.

### 5.1 What stands in for fault injection

| requirement | for a pure package |
|---|---|
| faults at every call site | **every proper prefix** of each valid fixture is decoded and must be refused or reported as damaged, never returned as a clean success (EOF at every boundary) |
| every fault variant | every error variant of the package has a test that produces it, and the fuzz target records which variants it reached |
| corruption | single-bit and single-byte mutation at **every** offset of small fixtures (exhaustive), seeded mutation of large ones |
| hostile input as fault | fuzz targets, one per entry point taking external bytes, asserting: returns; output within limits; peak heap within the bound; truncation is not a clean success; encode → decode round-trips where an encoder exists |
| chunk boundaries | if the API is streaming, §4.6 chunking applies in full. If it takes a whole slice, the prefix test above is the equivalent, and the declaration says "whole-buffer API" |
| allocation failure | §4.3: limits, `try_reserve`, both allocator binaries |
| Hyrum's Law | no ambient state to vary; the check is that output is a pure function: decode twice, compare |

Fuzzing alone was the previous practice. It is necessary and not sufficient:
it does not show that every prefix is refused, that every error variant is
reachable, or that memory stays in bounds.

### 5.2 Recommendation: a limits value now, not an injected allocator

**Every package that reads external bytes takes a limits value**: a plain
`Copy` struct (`DecodeLimits`, `CssLexerOptions`) with safe defaults and an
entry point `*_with_limits`. It bounds input bytes, output units (pixels,
tokens, nodes), nesting depth and, where work is not linear in input, work
steps. Zero and `usize::MAX` are valid arguments with defined behaviour.
Limits are named constants as defaults, never constants only.

| option | for | against |
|---|---|---|
| **limits value** (recommended now) | plain data; deterministic and identical on every machine; trivially testable at the boundary; no trait in a hot loop; ports to other languages unchanged | per call, so a page with 1,000 images gets 1,000 separate budgets; real exhaustion below the limit still aborts |
| injected allocation budget (a counter object charged at each reservation) | one budget across components; a fake can refuse at any charge, which gives true "fail the Nth allocation" coverage | a collaborator in otherwise pure code; every reservation site must be routed through it; needs a shared contract type that does not exist yet |
| injected allocator trait | the most complete | Rust's allocator API is unstable; forces generic or custom collections through every crate; not portable to the planned ports |

So: the limits value is required now. The budget arrives **with BR12's
contracts**, where "budgets … as parameters" is already a contract rule: the
contract's budget type is passed per call, the decoder charges it at its
size-derived reservations, and the limits value becomes the attenuated,
per-call view of it ("a consumer may lower a budget when delegating, never
raise it"). The injected allocator trait is not recommended.

### 5.3 Trade-off accepted

Until the budget exists, cross-call accumulation (many images, many
stylesheets) is bounded only by the caller. That is recorded in each pure
package's declaration as `"aggregate_budget": "caller"` so the gap is visible.

## 6. Enforcement

### 6.1 The declaration: one file per package

`code/specs/<pkg>.hardening.json`, next to `<pkg>.warrant`, using the same
stem (`css-parser-wasm` for the wasm crate).

- It is the **only** place the package's CWE list and fault conformance are
  written. The Warrant spec and the README each carry one line linking to it
  and do not restate it.
- Why not inside the Warrant: Warrant v1 has no construct for a weakness
  list, and comments are not checkable. The Warrant keeps what it can state
  and execute: `rejects` rows, error enums and `bound` claims, which exploit
  tests cite. When Warrant gains a `weakness` block, this file becomes
  generated from the Warrant (Kiln), and stops being authored. It is the
  authored **input** to the VER15 weakness matrix in the assurance report,
  not a second copy of it.
- There is **no duplicate copy** of it anywhere, before or after generation:
  once Kiln generates it from the Warrant, the Warrant is the only authored
  source and nothing is maintained by hand beside it.
- It does **not** list test names. Tests are found by name (§2.2), so the
  file cannot go stale against them.

```json
{
  "schema": "venture-hardening-v1",
  "package": "rust/image-codec-jpeg",
  "kinds": ["decoder"],
  "limits_type": "DecodeLimits",
  "api_shape": "whole-buffer",
  "aggregate_budget": "caller",
  "cwe": [
    { "id": 789, "status": "discharged", "control": "limit-exceeded" },
    { "id": 190, "status": "discharged", "control": "unguarded-twin" },
    { "id": 248, "status": "discharged", "control": "none",
      "control_reason": "the attack is every prefix and mutation; there is no single guard to remove" },
    { "id": 416, "status": "excluded", "reason": "forbid-unsafe" },
    { "id": 1333, "status": "excluded", "reason": "no-dependency:regex" }
  ],
  "collaborators": [],
  "expects": []
}
```

For a package with collaborators:

```json
"collaborators": [
  { "trait": "Connection", "kind": "byte-stream",
    "enumerated": true, "seeded": true, "lies": true },
  { "trait": "Clock", "kind": "clock", "enumerated": true, "seeded": true, "lies": true }
]
```

Related classes that one row of §3 groups (for example 190/191) are declared
by the first id and may be listed separately when they have separate tests.

### 6.2 The checker (to be built)

Proposed as `code/scripts/venture_hardening_check.py`, with its own tests and negative
controls (a fixture package for each failure below must be rejected).

Input: the diff base. It needs no shared state file.

1. **Scope.** The Venture closure is computed from `cargo metadata` of the
   Venture composition roots. A package is **gated** if it has a declaration,
   or if it is in the closure and the diff touches a file under its `src/`.
   Having a declaration is the ratchet: once the file exists the package is
   gated on every PR, and deleting the file fails.
2. **Existence and schema.** A gated package has a declaration that
   validates against the schema (to be built, proposed as
   `code/specs/schemas/venture-hardening-v1.schema.json`) and whose `package` matches its path.
3. **Completeness.** For each kind, the mandatory ids come from the profile
   data file (to be built, proposed as
   `code/specs/data/venture-weakness-profile-v1.json`), the machine form of
   §3. Every mandatory id has a row. A missing row is an error.
4. **Exploit tests (H2).** For each `discharged` id, at least one function
   matching `^\s*fn cwe_<id>_(?!control_)\w+\s*\(` directly preceded by
   `#[test]` exists under the package's `tests/` or `src/`. It has no
   `#[ignore]` and no `#[cfg]`. In confirm mode the checker also runs
   `cargo test -p <pkg> -- --list` and requires the name there, so a test
   that is not compiled does not count.
5. **Controls.** If `control` is not `none`, the exploit test's body or a
   sibling `cwe_<id>_control_*` test exists. If `none`, `control_reason` is
   present. The checker reports all `none` rows.
6. **Orphans.** A `cwe_<id>_` test whose id has no row is an error: tests
   and declaration agree in both directions.
7. **Exclusions.** Each `excluded` reason is from §3.8 and its mechanical
   condition holds. Any other reason is an error.
8. **Static sets.** The package's `[lints]` table contains S-NP and S-NUM at
   `deny`; S-UNSAFE holds (all three conditions of the unsafe rule in §3.9) or the
   package is of kind `host`; `expects` in the
   declaration equals the set of `#[expect]`/`#[allow]` of those lints found
   in library source.
9. **Collaborators.** Every `pub trait` and every `&dyn`/`impl Fn` parameter
   in the public API appears in `collaborators` (found by a simple source
   scan; a mismatch is an error to be resolved, not a pass). For each, a test
   named `fault_<trait>_every_call_site`, and when `seeded`,
   `fault_<trait>_seeded_schedules`, exists.
10. **Shrink-only.** Compared with the diff base, a row may not go from
    `discharged` to `excluded`, and the count of `control: none` and of
    `expects` may not rise, without the label `hardening-regression-reviewed`.

Exit codes: 0 clean; 1 findings; 2 the checker could not analyze (never a pass).

### 6.3 What is automatic, and what needs a reviewer

| automatic today, or with the checker | needs review |
|---|---|
| S-NP, S-NUM through the existing clippy gate | whether each exploit test is a real attack through the real API |
| the unsafe rule of §3.9; capability analyzer; Miri on unsafe crates | whether each negative control proves anything |
| dependency closure | every `control: none` |
| declaration exists, is complete, and every id has a test | whether `kinds` is right and complete |
| 95% line and branch coverage (existing bar) | G3 and G5: is the state assertion meaningful? |
| debug and release test runs; fixed seed table | error text and secrets (CWE-209), beyond the marker test |
| nightly random seeds with the seed logged | web-policy tables against the platform specifications |

The `/security-review` step before each push uses §3 as its checklist: the
reviewer walks the package's rows and answers each **R:** question in the PR.

### 6.4 Rollout

| phase | what | gate |
|---|---|---|
| 0 | this spec; then, to be built, the profile data file, the schema, the checker and its negative controls | checker runs report-only |
| 1 | the four in-flight PRs meet §7 "now" | reviewer |
| 2 | checker blocking for gated packages (touched, or already declared) | CI |
| 3 | BR12 contract crates: each test kit ships the fault fake for §4.1, and packages move their fakes into it; allocation budget; pollable cancellation | per contract PR |
| 4 | nightly random-seed workflow; failing seeds become regression cases | nightly |
| 5 | sweep of untouched closure packages, in order: `network`, `decoder`, `webpolicy`, `engine`, `layout`, `host` | tracked as GitHub issues, one per package |

Untouched packages are not called conformant in the meantime. The checker's
report lists every closure package with no declaration as **undeclared**.

## 7. Initial adoption plan

The first packages to meet this standard are those of the four Venture pull
requests in flight when it was written: #23303 (`http1-client`), #23304
(`image-codec-gif`), #23315 (`image-codec-jpeg`) and #23317 (`css-lexer`, with
the follow-on CSS work on its second branch).

State read from their branches on 2026-12-26, not from `main`. All four had a
Warrant (coverage was not re-measured); none had a declaration, a `[lints]`
table or `#![forbid(unsafe_code)]`. "Rename" means an existing test already
does the work and needs the `cwe_<id>_` name and, where missing, a control.
The tables are a work list, not the definition of completeness: §6.2 is.

### 7.1 Common to all four (now)

1. Add `code/specs/<pkg>.hardening.json`.
2. Add `#![forbid(unsafe_code)]` to every library and binary crate root, and the S-NP and S-NUM `[lints]` tables;
   fix what they find (a grep finds about 44 `as` integer casts in the GIF sources and 64 in the JPEG sources).
3. Name exploit tests per §2.2 and add controls.
4. Run exploit tests in release as well as debug, in `BUILD`.

### 7.2 Per package

**image-codec-gif** (`gif-lzw-width`), kind `decoder`.

| CWE | exploit test to have | state |
|---|---|---|
| 248 | `cwe_248_every_prefix_and_mutation_returns` | rename `every_proper_prefix_is_refused`, `random_and_mutated_inputs_never_panic` |
| 190 | `cwe_190_largest_sides_do_not_overflow` | rename `the_largest_sides_are_checked_without_overflow`; SAT proof exists |
| 197 | `cwe_197_encoder_refuses_a_side_over_65535` | rename `encoder_dimension_limit_is_exact`; control: unguarded `as u16` twin |
| 129 | `cwe_129_palette_index_and_lzw_code_past_the_table` | rename from `validation.rs`, `hostile.rs` |
| 130 | `cwe_130_sub_block_length_past_the_data` | rename `truncated_and_overlong_blocks_are_rejected` |
| 20 | `cwe_20_encoder_refuses_a_wrong_length_buffer` | rename |
| 789, 770 | `cwe_789_declared_canvas_is_refused_before_allocation` | exists as limit tests; **add** the peak-heap assertion for a refused file |
| 409 | `cwe_409_lzw_bomb_stops_at_the_output_limit` | rename `oversized_output…`; control: the stream decodes when the limit is raised |
| 834/835 | `cwe_835_empty_sub_blocks_and_repeated_clears_terminate` | partly exists; **add** a step bound |
| 252 | `cwe_252_a_cut_code_invents_no_pixel` | rename |
| 407 | `cwe_407_median_cut_work_is_bounded` | **new**: the encoder rescans all pixels per split; count steps at n and 2n |
| 436 | `cwe_436_matches_independent_decoders` | rename from `interop.rs` |
| 674 | `cwe_674_a_million_blocks_use_constant_stack` | **new**: no recursion, shown on a small stack |
| 209 | `cwe_209_errors_hold_no_input_bytes` | **new**, with a marker secret |
| 1333, memory | excluded | `no-dependency:regex`; `forbid-unsafe` |

Also now: a missing `required_capabilities.json` (`[]`); a `DecodeLimits`
value in place of the constant-only `MAX_PIXELS`, with a maximum input size;
`try_reserve` for the canvas and LZW output; exhaustive single-byte mutation
of the smallest fixtures; the refusal allocator binary (the peak one exists
for the encoder). At the contract stage: the image contract's budget.

**image-codec-jpeg** (`jpeg-hardening`), kind `decoder`.

Eleven tests already carry CWE names in the form `cwe129_…`; rename to
`cwe_129_…`.

| CWE | exploit test to have | state |
|---|---|---|
| 129, 190, 789, 1335 | as today | rename; add controls (`limit-exceeded` for 789, unguarded twin for the shift and the subtraction) |
| 248 | `cwe_248_mutated_and_truncated_files_return` | rename from `fuzz_decode.rs` |
| 197 | `cwe_197_encoder_refuses_a_side_over_65535`, `cwe_197_precision_12_is_not_read_as_8` | exist under other names |
| 20 | `cwe_20_pixel_buffer_must_match_the_image` | rename |
| 130 | `cwe_130_segment_length_disagrees_with_the_data` | exists in `validation.rs`; rename |
| 131/193 | `cwe_131_subsampled_frames_smaller_than_a_block` | rename from `reference.rs`; **add** a SAT proof of the MCU buffer formula |
| 252 | `cwe_252_every_truncation_is_refused_or_reported` | rename |
| 369 | `cwe_369_zero_sampling_factor_and_zero_quant_step` | check it exists; else **new** |
| 834 | `cwe_834_a_scan_far_too_short_is_bounded_work` | rename; **add** a step or time-free bound |
| 436 | `cwe_436_damaged_files_decode_as_the_reference_does` | rename |
| 843 | `cwe_843_tables_of_the_wrong_class_or_order` | rename `a_scan_may_only_name_a_table_that_exists` and neighbours |
| 409 | `cwe_409_output_never_exceeds_the_declared_frame` | **new** |
| 674 | `cwe_674_a_very_long_marker_chain_uses_constant_stack` | **new**: no recursion, shown on a small stack |
| 209 | `cwe_209_errors_hold_no_input_bytes` | **new**, with a marker secret |
| 1333, memory | excluded | `no-dependency:regex`; `forbid-unsafe` |

Also now: `fuzz_decode.rs` reads `JPEG_FUZZ_ITERS` and `JPEG_FUZZ_SEED` from
the environment; move them to a `harness = false` target with arguments
(§4.6). Add `try_reserve` for the frame buffers and the refusal allocator
binary beside `heap_bound.rs`. Fuzz the encoder's arguments under the same
heap bound. Validate `DecodeLimits` at 0 and `usize::MAX`.

**http1-client** (`http1-no-half-close`), kinds `network` and, for its
defaults, `host`.

Fault injection here is the best in the repository: every `TcpError` at every
operation, GET and POST, across a redirect; 1-byte reads; a deadline at every
operation; a transport that returns too much.

| CWE | exploit test to have | state |
|---|---|---|
| 93/113 | `cwe_113_urls_locations_and_agents_never_inject` | rename; control: a naive `format!` builder that does inject |
| 444 | `cwe_444_conflicting_framing_is_refused` | rename `content_length_must_be_digits_and_agree`; **add** `Content-Length` with `Transfer-Encoding`, obs-fold and bare LF |
| 789, 770 | `cwe_789_declared_length_is_not_preallocated` | rename |
| 400 | `cwe_400_a_trickling_server_meets_the_deadline` | rename |
| 834/835 | `cwe_835_redirect_loops_and_interim_floods_are_bounded` | rename two tests |
| 918/601 | `cwe_918_redirect_to_loopback_and_private_addresses_is_refusable` | exists as `a_connector_can_refuse_a_redirect_target`; **add** the recipe list of §3.2 and non-`http` redirect targets |
| 319 | `cwe_319_https_is_never_fetched_in_clear` | **new** (the scheme check exists; assert zero bytes written) |
| 212 | `cwe_212_post_body_is_not_replayed_on_redirect` | **new** test of existing behaviour (301/302 become GET with no body), including a cross-origin hop |
| 209 | `cwe_209_errors_hold_no_userinfo_or_body_bytes` | **new**, with a marker secret |
| 20/1284 | `cwe_1284_limits_and_timeouts_are_validated` | rename `configuration_limits_are_exact` |
| 248, 190, 197 | from the mutated-response fuzz and limit tests | rename |
| 250 | `cwe_250_injected_entry_points_use_no_ambient_authority` | **new**: recording fakes see every operation; S-CAP |
| 295, 326, 327 | excluded | `no-dependency:tls`: no TLS crate is in this crate's shipped closure |
| 208, 330, 350 | **open** | no §3.8 reason covers them (no secret is compared, no randomness is used, and resolution happens inside the injected connector): each needs an exploit test, or a spec change adding a machine-checked reason |

Faults still to add now: a **seeded jitter clock** (stall, huge jump,
saturation near `Duration::MAX`, and a clock that goes backwards; the
existing `saturating_sub` should make this pass, and it must be shown);
**seeded multi-fault schedules**; the remaining lies (`Ok(empty)` that is not
EOF and never ends, a connection for the wrong authority); G4 (the
connection is dropped or closed on every failing path) and G5 (a clean
request succeeds after a failed one). Rename the two enumeration tests to
`fault_connection_every_call_site` and `fault_connector_every_call_site`.

At the contract stage: remove `TcpConnector`, `SystemClock`, `get` and
`post_form` from the library so `required_capabilities.json` can be `[]`
(today it declares `net:connect:*:*`, which rule 18 calls for review);
pollable handles with cancellation at every poll; the address policy on the
connected address.

**CSS group** (`css-lexer-fallible`, `css-lexer-fallible-b`).

*css-lexer*, kind `decoder`.

| CWE | exploit test to have | state |
|---|---|---|
| 1333 | `cwe_1333_every_token_pattern_is_linear` | exists in the hostile corpus; rename; must list every pattern, with counted steps and not wall time |
| 400/770 | `cwe_770_byte_and_token_limits_are_exact` | rename from `limits.rs` |
| 248 | `cwe_248_any_bytes_return` | rename the property |
| 172/176 | `cwe_176_bom_nul_and_escape_edge_cases` | partly exists; **add** escapes for surrogates, 0 and values above U+10FFFF |
| 436 | `cwe_436_narrowed_and_full_grammars_agree_on_ascii` | **new** (audit finding) |
| 674 | `cwe_674_deeply_nested_input_uses_constant_stack` | **new**: run on a small stack |
| memory | excluded | `forbid-unsafe` |

*css-parser*, kind `decoder`.

| CWE | exploit test to have | state |
|---|---|---|
| 674 | `cwe_674_depth_limit_is_exact_for_every_shape` | rename; **add** a run on a small stack |
| 400/770 | `cwe_770_over_limit_stylesheets_are_refused_whole` | rename |
| 407 | `cwe_407_parse_steps_are_linear` | **new**: a backtracking grammar parser needs a counted bound at n and 2n |
| 248 | `cwe_248_any_input_returns_and_conserves_tokens` | rename |
| 436 | `cwe_436_minified_and_spaced_sheets_parse_alike` | **new**, pinning the `p{color:red}` and `.a .b` fixes |

*wasm/css-parser*: same rows as css-parser, exercised through the inner
function that returns a plain error; **add** a wasm32 run for CWE-674, since
the depth limit was measured on a native stack.

*html-to-layout*, kinds `layout` and `decoder`. Eight tests already use the
convention, for CWE-190, 248, 407, 674 and 789.

| CWE | exploit test to have | state |
|---|---|---|
| 789, 190, 674, 407 | as today | add controls; 407's control is the same input succeeding with a larger budget |
| 835 | `cwe_835_var_cycles_terminate` | check `var()` self- and mutual cycles; else **new** |
| 682 | `cwe_682_non_finite_values_never_reach_layout` | partly exists; **add** `NaN`/`inf` through `calc`, the viewport and the text measurer |
| 20 | `cwe_20_public_context_fields_are_validated` | audit finding: `HtmlStyleContext` fields are `pub`; make them private or validate on use |
| 197 | `cwe_197_specificity_and_counts_do_not_truncate` | rename |
| 200 | `cwe_200_visited_changes_colour_only` | **new** |
| 1265 | `cwe_1265_is_visited_cannot_re_enter` | extend `is_visited_sees_only_link_targets_and_its_faults_do_not_persist` |
| 409 | `cwe_409_nested_repeat_and_var_expansion_are_bounded` | rename the limit tests |

Also now for html-to-layout: `required_capabilities.json` is
`{"capabilities": ["rust-cargo"]}`, which is not the schema; replace it with
`[]`. Public fields use `HashMap`; no output may depend on its order (add a
test, or use `BTreeMap`). The limits are constants only; make them a limits
value with those defaults. `is_visited` and the text measurer are
collaborators: add `fault_is_visited_every_call_site` and a measurer fake
returning `NaN`, negative and huge values. At the contract stage: the style
contract's budget replaces the local work counter.

### 7.3 Evidence that may wait for named infrastructure

Only these, and each must be stated in the declaration when it applies:

| evidence | waits for |
|---|---|
| shared allocation budget across calls | BR12 contract budget type |
| cancellation at every poll index | pollable handles (BR12 §4.1) |
| fakes in a shared `-testkit` | each contract crate |
| nightly random seeds | the nightly workflow (phase 4) |
| coverage-guided fuzzing | VER06 for Rust; seeded mutation is the stand-in |

Exploit tests, controls, limits values, lints, `forbid(unsafe_code)`,
enumerated and seeded fault plans with local fakes, and the allocator
binaries wait for nothing.

### 7.4 Changes this standard asks of other specs

- **VER15 registry:** add the classes in §3 that it lacks (among them 248,
  197, 789, 834, 113, 444, 918, 601, 1265, 672, 346, 1021, 942), so the
  profile file only selects from the registry. CWE-770 and CWE-835 are
  already tracked by issue #22459.
- **CI-S16:** one sentence allowing `#[global_allocator]` in a single-test
  integration binary under the conditions of §4.3.
- **BR12 §4.3:** the fault-fake table gains the "lies" column of §4.1 and
  the `Plan` type.
- **Warrant (VER04):** a `weakness` block, so the declaration can be generated.

## 8. Decisions

| # | question | decision |
|---|---|---|
| Q1 | May `excluded` rows exist at all, given "every declared CWE has an exploit test"? | Only for the closed list of machine-checked reasons in §3.8. An excluded class is declared *not applicable*: a use-after-free cannot be attempted against a crate that forbids `unsafe` |
| Q2 | Is the declaration a JSON file, or must it wait for a Warrant `weakness` block? | `code/specs/<pkg>.hardening.json` now. Kiln later generates it from the Warrant. There are no duplicate copies anywhere |
| Q3 | Are the S-NP and S-NUM lints acceptable in generated grammar files, or is the generator fixed first? | The generator gets fixed. Until then each `#[expect]` is listed in the declaration |
