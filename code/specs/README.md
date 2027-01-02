# Specifications

This folder contains the specifications for every package in the coding-adventures monorepo. Specs are the blueprint — they describe **what** a package does, **why** it exists, **how** it connects to other layers, and **what the public API** looks like.

## Rules

1. Specs are written and committed **before** any implementation code
2. Specs are living documents — update them as understanding deepens
3. Every package has exactly one spec document

## Numbering

Specs are numbered **top-down** — from the user-facing language down to silicon. This matches the order you experience computing: you write code, it gets compiled, and eventually runs on hardware.

| # | Spec | Layer |
|---|------|-------|
| 01 | High-level language | Source code (not a package — this is what you write) |
| 02 | Lexer | Compiler frontend |
| 03 | Parser | Compiler frontend |
| 04 | Bytecode Compiler | Compiler backend |
| 05 | Virtual Machine | Runtime (interpreted path) |
| 06 | Assembler | Compiler backend (compiled path) |
| 07a | RISC-V Simulator | Instruction Set Architecture |
| 07b | ARM Simulator | Instruction Set Architecture |
| 07c | WASM Simulator | Instruction Set Architecture |
| 07d | Intel 4004 Simulator | Instruction Set Architecture |
| 07e | ARM1 Simulator | Instruction Set Architecture |
| 07f | Intel 8008 Simulator | Instruction Set Architecture |
| 07g | GE-225 Simulator | Instruction Set Architecture |
| 08 | CPU Simulator | Hardware |
| 09 | Arithmetic (ALU) | Hardware |
| 10 | Logic Gates | Hardware |
| 11 | Transistors | Hardware (foundation) |

**Tooling specs** (not numbered by layer):
| # | Spec | Purpose |
|---|------|---------|
| 10-pipeline | Pipeline Orchestrator | Chains all layers together |
| 11-html-visualizer | HTML Visualizer | Renders pipeline output as HTML |
| KILN00 | Kiln Build System | Language-agnostic build system: hashed keys, isolated work roots, CI pass ledger; supersedes B01–B04 |
| KILN01 | Kiln Language | The BUILD and rule language of version 1: lexical layer, expansion to canonical actions, checks, conformance vectors |
| KILN02 | Kiln Key Encoding | Byte-exact, length-framed key preimage with golden vectors |
| KILN03 | Kiln Legacy Keys | Keys for today's shell BUILDs from the old tool's graph export |
| KILN04 | Kiln Traced Read-Sets | Reuse legacy passes only when every traced read would see the same thing again |
| [SAFEX36](SAFEX36-regex-usage-findings-and-instruction-set.md) | SafeX Regex Usage Findings and Instruction Set | Exploratory research note: what regexes are used for, why footguns are used, and a proposed small instruction set |
| [BVM11j](BVM11j-go-capability-analysis-scopes.md) | Go capability analyzer production and test scopes | Separate fail-closed analysis scopes, operation-level Go `net` findings, and closed type-resolution inputs; no SDK adoption claim |
| [BVM11l](BVM11l-go-capability-direct-helper-summaries.md) | Bounded direct helper summaries for Go capability analysis | Typed private-helper origin transfer with complete use inventory, separate scopes, deterministic limits, and source-bound qualification |

**Interactive hardware specs**:
| # | Spec | Purpose |
|---|------|---------|
| BVM00 | Board VM Architecture | Interactive physical-board runtime and package map |
| BVM01 | Board VM Binary Protocol | Compact transport-agnostic host/board protocol |
| BVM02 | Board VM Bytecode IR | Portable bytecode and capability calls |
| BVM03 | Board VM Rust Runtime | `no_std` firmware runtime and board HAL contract |
| BVM04 | Board VM Host SDKs | Language-agnostic SDK and REPL contract |
| BVM04a | TypeScript Board VM Client 03a | Native BVM01 codec, HELLO/PING session, explicit Node TCP transport |
| BVM04b | TypeScript Board VM Client 03b | Deferred upload/run and language-native hardware facade scope |
| [BVM04d](BVM04d-go-board-vm-client-03a.md) | Go Board VM Protocol and Session, Slice 03a | Proposed bounded BVM01 codec and HELLO/PING session contract over injected raw-frame transport; no implementation or qualification claim |
| [BVM04e](BVM04e-go-board-vm-client-03b.md) | Go Board VM Operations, Slice 03b | Proposed bounded CAPS/upload/RUN/STOP operation layer over the injected raw-frame transport; caller-supplied IR only, no implementation or qualification claim |
| [BVM04f](BVM04f-c-cpp-encoder-input-extents.md) | C and C++ Encoder Input Extents | Valid input extents, empty appends and [15 literal expectations](fixtures/c-cpp-encoder-input-extents-v1/cases.json); source-only contract, no runtime qualification |
| BVM05 | Board VM Blink MVP | First end-to-end Arduino-style blink scenario |
| BVM06 | Board VM Target Matrix | Explicit board/ISA/backend support plan |
| BVM09 | Board VM Protocol Conformance Corpus | Shared deterministic BVM01 protocol vectors and consumer contract |
| BVM10 | Review-Only Board VM Verification Profiles | Per-package threat and evidence maps with explicit finite domains, assumptions, and open gaps |
| [BVM10b](BVM10b-bounded-gcov-json-reader.md) | Bounded gcov JSON Report Reader | Proposed bounded gzip/JSON reader and [fixture definitions](fixtures/bounded-gcov-json-reader-v1/cases.json) for complete gcov records; reader and producer validation remain unrun |
| BVM11 | Board VM Adoption into VER | Staged source-bound evidence roadmap, initial bounded Rust CRC adopter, and explicit tool/evidence limits |
| [BVM11g](BVM11g-typescript-s7b-subject-adapter-proposal.md) | TypeScript S7b subject-call adapter proposal | Spec-only bounded next step toward generic TypeScript v2 subject invocation; no source loading, session, manifest, or adopter credit |
| [PF-047b](PF47b-board-vm-browser-wasm-demo.md) | Board VM browser WASM demo | Spec-only contract for a static browser worker over the real in-process LoopbackBoard/FakeHal; no backend, API, radio, MCU, or AOT |
| [BVM13](BVM13-csharp-board-vm-protocol-foundation.md) | C# Board VM Protocol Foundation | Spec-first codec-only contract; no implementation or qualification claim |
| [BVM14](BVM14-board-port-contract-and-qualification.md) | Board-port Contract and Qualification | Cross-adapter host contract and separately scoped target/physical qualification gates; no implementation or qualification claim |

## Verified-shipping pilot

| Spec | Contract / current boundary |
|---|---|
| [VER00](VER00-verified-shipping-program.md) | Parent verification program; publishing/approval blockers remain in §12.1 |
| [VER26](VER26-ct-compare-pilot.md) | Rust ct-compare pilot and evidence requirements |
| [TF01](TF01-bootstrap-harness.md) | Implemented Rust L0 harness, TFV transport and closed failure vocabulary |
| [CT01](CT01-constant-time-compare.md) | Portable operations and corpus; logical work is not a timing proof |
| [LG01](LG01-logic-gates-contract.md) | Stateless logic-gate and combinational-block contract (bit domain, shapes, decoder width cap, the claims a later layer links to) and its Warrant document [`logic-gates.warrant`](logic-gates.warrant); layer 1 of the Intel 4004 chain |
| [AR01](AR01-arithmetic-contract.md) | Adder and ALU contract (bit domain and shapes inherited from the gates and pinned in release, the claims a later layer links to, the contracts it would assume from logic-gates) and its Warrant document [`arithmetic.warrant`](arithmetic.warrant); layer 2 of the Intel 4004 chain |
| [LZ01](LZ01-lzw-contract.md) | LZW compress/decompress contract (the 16 MiB output cap against decompression bombs, linear dictionary and encoder, header as an upper bound, findings SEC-002/SEC-002a) and its Warrant document [`lzw.warrant`](lzw.warrant); the first decompressor and the first document with `output` bound rows |
| [LEB01](LEB01-wasm-leb128.md) | LEB128 contract (canonical encoders, malformed-input rules, bytes-consumed bound) and its Warrant document [`wasm-leb128.warrant`](wasm-leb128.warrant) |
| [VER04](VER04-warrant-language.md) | Warrant v0 specification and [grammar artifacts](../packages/rust/warrant-grammar/README.md); guarded source frontend, checker and generation follow separately |
| [BVM-VER-01](board-vm-protocol.warrant) | Board VM protocol CRC-16 public-export evidence; complete one-byte domain plus named empty/published examples, with arbitrary-length inputs open |
| [VER04l](VER04l-warrant-text.md) | Warrant text (WX-T) and alphabet domains (WX-AD): `Text`/`Char` as scalar sequences, `within`, the `v2` header, lane hazard table, corpus encoding, slice T1 and pilots |
| [VER04m](VER04m-warrant-stateful-objects.md) | Warrant stateful objects (WX-S): explicit state through `inout` (S1), protocols through dispatch drivers (S2), deferred object blocks and proofs (S3); reach classes, state-completeness obligations, the `bounded-set` label, and the VER29 H3 rewording ("pure in its explicit state") |
| [VER04n](VER04n-warrant-opaque-types.md) | Warrant opaque types (WX-O): handles as recipes with a declared observation interface (`make`, `observe`, `means`), foreign handles cited through VER29 (`contract.<pkg>.opaque.<T>`), five obligations, a `warrant-corpus-v2` encoding, a per-lane sealing vocabulary for eighteen lanes, eleven sabotage controls, `bounded-set` labels, pilot `rsa-public-operation`; amends VER29 and VER04m |
| [VER04v](VER04v-warrant-guardian-byte-capture.md) | Guardian byte-capture contract: typed preflight, bounded config frames and [literal cases](fixtures/warrant-capture-config-v1/cases.json), owned transport, independent controls and separate delegated-provider qualification |
| [Warrant design inventory](fixtures/warrant-v0/README.md) | Named future acceptance cases; not an executed conformance corpus |
| [VER27](VER27-layered-validation-roadmap.md) | Layered validation roadmap: vision, layer ladder, per-language assumption tiers, thread order |
| [VER29](VER29-layer-contract-linking.md) | Layer contract linking (LV-005): `contract.<lane>.<package>.<claim>` ids, the generated `contract` family, fail-closed discharge, strength propagation, coverage and reach-around rules, CI re-selection, implementation slices; amendments to VER04 and VER13 as text |
| [VER30](VER30-warrant-expansion-roadmap.md) | Warrant expansion roadmap: where the six adopters stand, repository-wide demand by tier, tracks A-E (scale enablers, adoption waves, features, polyglot, layer chains), capacity constraints, metrics, owner decisions of 2026-11-14; data in [`data/warrant-inventory/`](data/warrant-inventory/) |
| [VER31](VER31-tiered-release-standard.md) | Tiered release standard (LV-007, replaces VER27 P13's hold on publishing): tiers computed from the generated report, never typed; three assumption buckets (accepted platform baseline, statement, own gaps) in `code/assumptions/buckets-v1.json`; claim ladder `tested` → `bounded(N)`/`exhaustive` → `checked` → `proved` → `proved, baseline discharged`; `Tested` floor checks F1–F12; higher-tier conditions H1–H4; hardware-key-signed tags, the `release` environment, OIDC and provenance |
| [Delivery backlog](VER-BACKLOG.md) | Current bounded work, prerequisites and deferred ownership |

## Verified OS program

| Spec | Current boundary |
|---|---|
| [VOS00](VOS00-verified-os-program.md) | Umbrella architecture, component rules, profiles, and evidence bar |
| [VOS01](VOS01-component-contract-model.md) | Component contracts, shape, tiers, and X1–X3 evidence |
| [VOS04](VOS04-component-catalogue.md) | Component catalogue, profile matrix, and per-component evidence template |
| [VOS10](VOS10-scheduler-contract.md) | Scheduler contract and its policy and safety obligations |
| [VOS12](VOS12-thread-table-contract.md) | T = 2 thread-table interface contract; semantic model laws are separate from implementation evidence |
| [VOS20](VOS20-thread-lifecycle-profile.md) | Accepted T = 2 reduced model and feasibility decision; kernel, implementation, spine, and shipped configuration remain incomplete |
| [VOS epic](https://github.com/adhithyan15/coding-adventures/issues/23434) | VOS delivery order and discovered work (GitHub Issues; [delivery rules](VOS-BACKLOG.md)) |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Composable print stack

| Spec | Contract / current boundary |
|---|---|
| [PRN00](PRN00-composable-print-stack.md) | Print stack architecture v2: one interface per layer, content-agnostic below the raster, outcomes, failure model, evidence bar |
| [PRN00 plan](PRN00-print-stack-plan.md) | Approved plan, kept as history; the specs below implement it and list their divergences |
| [BT00](BT00-bluetooth-overview.md) | Generic Bluetooth layer: crates, faults, security and phasing, specified only |
| [BT01](BT01-bluetooth-interfaces-and-links.md) | Bluetooth traits, mapping to device links, printer profiles, message framing, specified only |
| [BT02](BT02-bluetooth-backends.md) | Bluetooth backends: BlueZ over our own D-Bus client, macOS, iOS, specified only |
| [BT03](BT03-bluetooth-debugging.md) | Bluetooth traces, btsnoop and GATT decoders, replay and command-line tool, specified only |
| [DIO00](DIO00-fault-plan-and-device-link.md) | `fault-plan` and `device-link` (byte and packet links) |
| [DIO01](DIO01-mono-clock.md) | `mono-clock`: monotonic ticks, deadlines and a simulated clock |
| [DIO02](DIO02-packet-link-adapters.md) | Packet link adapters, specified only |
| [DIO03](DIO03-tcp-link.md) | TCP link, specified only |
| [DIO04](DIO04-ble-link.md) | Bluetooth links, specified only |
| [DIO05](DIO05-serial-link.md) | Serial link, specified only |
| [DIO06](DIO06-device-identity.md) | `device-identity`: what a device says it is, and the IEEE 1284 device-ID parser |
| [DIO07](DIO07-edge-uplinks.md) | Edge uplinks: USB, serial, Wi-Fi, Ethernet, LTE to other computers; route policy and data budgets, specified only |
| [DIO09](DIO09-compact-status-bitsets.md) | Compact status: versioned system and printer bitsets and their frame |
| [DIO10](DIO10-edge-encryption-at-rest.md) | Encryption at rest on the edge box: sealed records, key placement, unlock and revocation, specified only |
| [EVT00](EVT00-event-hub.md) | `event-hub`: bounded publish/subscribe with replayed state |
| [DQ00](DQ00-record-log.md) | `record-log`: crash-safe append-only record log |
| [DQ01](DQ01-record-log-fs.md) | `record-log-fs`: the record log on a file system |
| [DQ02](DQ02-durable-queue.md) | `durable-queue`: crash-safe queue with priority, confirmation and reprioritise |
| [DQ03](DQ03-schedule-policy.md) | `schedule-policy`: which item next |
| [DQ04](DQ04-durable-lifecycle.md) | `durable-lifecycle`: durable, idempotent stage tracking |
| [IDM00](IDM00-idempotency-store.md) | `idempotency-store`: make a retried request happen once |
| [PLC00](PLC00-consistent-hash-ring.md) | `consistent-hash-ring` |
| [PLC01](PLC01-rendezvous-hash.md) | `rendezvous-hash` |
| [PLC02](PLC02-jump-hash.md) | `jump-hash` |
| [PLC03](PLC03-load-aware-choice.md) | `load-aware-choice` |
| [PRN01](PRN01-print-raster-and-paint-vm-raster.md) | `print-raster` and the `paint-vm-raster` renderer |
| [PRN02](PRN02-printer-model.md) | `printer-model`: the job-level device seam, status, outcomes and events |
| [PRN03](PRN03-printer-dialect.md) | `printer-dialect`: the contract for byte-stream printer languages |
| [PRN04](PRN04-brother-ql-raster.md) | `brother-ql-raster`, with the hardware-verified QL-800 job |
| [PRN05](PRN05-print-session.md) | `print-session`: one engine for every byte-stream printer |
| [PRN06](PRN06-print-media.md) | `print-media` |
| [PRN07](PRN07-print-document.md) | `print-document` |
| [PRN08](PRN08-print-plan.md) | `print-plan`: input negotiation and conversion |
| [PRN09](PRN09-print-queue.md) | `print-queue`: durable, confirmed print jobs |
| [PRN10](PRN10-print-cli.md) | The `print-cli` program: labels with text and barcodes, direct or queued |
| [PRN11](PRN11-print-pool.md) | `print-pool`: several printers, one set of jobs |
| [PRN12](PRN12-print-discovery.md) | `print-discovery`: finding devices and choosing a driver |
| [PRN13](PRN13-label-barcode.md) | `label-barcode`: scannable barcodes on raster devices |
| [PRN14](PRN14-brother-ql-driver.md) | `brother-ql-driver`: the QL dialect as a `PrintDevice` |
| [PRN20](PRN20-esc-pos-dialect.md) | ESC/POS dialect, specified only |
| [PRN21](PRN21-zpl-dialect.md) | ZPL II dialect, specified only |
| [PRN22](PRN22-pwg-raster-and-ipp-driver.md) | PWG raster and IPP driver, specified only |
| [PRN23](PRN23-pcl-and-postscript-notes.md) | PCL and PostScript notes, specified only |
| [PRN24](PRN24-print-server-protocols.md) | The edge box as a network printer: raw 9100, LPD, IPP, specified only |
| [PRN26](PRN26-printer-language-parsers.md) | Printer command languages: parsers, validate-before-send, status replies, capture decoding |
| [PRN27](PRN27-fake-printers-and-chaos.md) | Fake printers, fault injection, chaos testing and the hardware quirks table |
| [PRN32](PRN32-shared-client-cores.md) | Shared cores: sans-IO machines, host ports and the effect guard |
| [PRN33](PRN33-device-capabilities.md) | `device-capabilities`: what a client device can do |
| [BIN00](BIN00-command-stream.md) | `command-stream`: command tables and binary record parsing |
| [OBJ00](OBJ00-object-store-interface.md) | Object store interface and faulty fake for waiting label documents, specified only |
| [USB00](USB00-usb-host-core.md) | Descriptor parsers and the `UsbHost` / `UsbDevice` traits |
| [USB01](USB01-usb-host-macos.md) | macOS IOKit backend with a Miri-checkable seam |
| [USB02](USB02-usb-host-linux.md) | Linux usbfs backend |
| [USB03](USB03-usb-host-fake-and-printer-class.md) | Simulated bus and printer, and the USB printer class |
| [USB04](USB04-usb-host-windows.md) | Windows backend, specified only |
| [USB05](USB05-usb-host-stack.md) | `usb-host-stack` and the host-controller trait |
| [USB06](USB06-usb-hcd-fake.md) | `usb-hcd-fake`: packet-level fake host controller |
| [USB07](USB07-usb-hcd-bare-metal.md) | Bare-metal host controllers, specified only |
| [IMG10](IMG10-halftone.md) | `halftone`: grayscale to one bit |
| [FNT06](FNT06-bitmap-font.md) | Bitmap font format, built-in font and its TXT00 bindings |
| [FNT07](FNT07-layout-text-measure-trio.md) | OS-independent `TextMeasurer` over any TXT00 trio |

## Radio stacks

| Spec | Purpose |
|---|---|
| [RAD00](RAD00-radio-stacks.md) | Our own Bluetooth, Wi-Fi and IEEE 802.15.4 stacks behind the link interface: ports, per-chip boundary, crypto order, faults, evidence, specified only |
| [RAD01](RAD01-simulated-air.md) | `sim-air`: deterministic, seeded simulated radio medium, built on NET08, specified only |

## Spec Template

Each spec follows this structure:

```markdown
# Package Name

## Overview
What this package does and why it exists.

## Layer Position
Where it sits in the stack and what it connects to.

## Concepts
Key concepts the reader needs to understand.

## Public API
What functions/classes the package exposes.

## Data Flow
What comes in, what goes out.

## Test Strategy
How correctness is verified.

## Future Extensions
What could be added later.
```
