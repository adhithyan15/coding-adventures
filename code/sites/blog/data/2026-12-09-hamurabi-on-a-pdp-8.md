---
title: Hamurabi on a PDP-8
date: 2026-12-09
excerpt: A resource-management game from the late 1960s hands a line of text to a simulated PDP-8, which types it on a simulated Teletype. We built that machine twice, once as plain code and once from logic gates, and the two must agree. Here is how a teleprinter talks to a computer, and what the test does and does not prove.
---

# Hamurabi on a PDP-8

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Before screens, computers talked to people through a typewriter that was also a modem. You pressed a key and a motor-driven mechanism sent a pulse train down a wire; the computer answered with pulses that made hammers strike a paper roll. One of the most famous games of that era is Hamurabi, in which you rule ancient Sumer for ten years, deciding how much grain to feed your people and how much land to buy and plant. This post is about a small corner of our repository where that game's text is pushed through simulated PDP-8 machine code onto a simulated Teletype, and where two completely different implementations of the computer are required to behave identically. Everything is as of `a96be59c993` on main (2026-12-08).

We start with the honest scope, because the title promises more than the code delivers. **The PDP-8 does not play Hamurabi.** The game logic is a pure Rust package (`code/packages/rust/hamurabi`). What runs on the simulated PDP-8 is a 13-word program that types one line of status text taken from that game. It is a test of the hardware path, not a port of the game.

## How a teleprinter talks to a PDP-8

The PDP-8 was a 12-bit minicomputer. It had no operating-system calls for printing. Instead it had a family of instructions called IOT (input/output transfer), where the instruction itself names a device and up to three tiny pulses to send it. The repository's `sim-pdp8-ge225-io-bridge` README lists the ones that matter for a Teletype:

| Octal | Name | What it does |
|---|---|---|
| `6031` | KSF | skip the next instruction if a key has been pressed |
| `6036` | KRB | read the key into the accumulator and clear the flag |
| `6046` | TLS | send the accumulator to the printer and clear its flag |
| `6041` | TSF | skip the next instruction if the printer is ready |

The printer is slow. A Teletype Model 33 sends 110 baud, ten characters a second, as an 11-unit frame: one start bit, seven data bits, one parity bit and two stop bits (`code/packages/rust/sim-teletype-asr33/README.md`). The computer can issue an instruction in microseconds, so it must wait. The waiting pattern is a tiny loop: ask "are you ready?" (`TSF`), and if not, jump back and ask again.

## The whole program

The program that does this in the repository is `assemble_pdp8_teletype_printer_program` in `code/packages/rust/sim-pdp8-ge225-io-bridge/src/lib.rs`. I assembled it and printed the 13 words:

```
6031 5200 6036 3020 7200 1410 7450 7402 6046 6041 5211 7200 5205
```

Read as a person would:

```
0200  KSF          wait for a key press...
0201  JMP 0200     ...by looping until one arrives
0202  KRB          read the key
0203  DCA 0020     file it away at address 0020
0204  CLA          clear the accumulator
0205  TAD I 0010   fetch the next character of the message (auto-index register)
0206  SNA          skip if the accumulator is non-zero
0207  HLT          a zero word ends the message: halt
0210  TLS          send the character to the printer
0211  TSF          is the printer ready again?
0212  JMP 0211     no: ask again
0213  CLA
0214  JMP 0205     next character
```

Address `0010` is special on a PDP-8: reading through it with the indirect bit set fetches the word it points to and then increments it, so one instruction walks along a string. The string is a list of 12-bit words, one ASCII code per word, ending with zero (`encode_ascii_for_pdp8`). It is old-school machine code: no library, no `printf`, just a polling loop and a counter hiding in page zero.

## Where Hamurabi comes in

The test is `test_end_to_end_pdp8_hamurabi_telemetry_differential_equivalence` in `code/packages/rust/sim-pdp8-ge225-io-bridge/tests/conformance.rs`. It creates a game with seed 42, formats a one-line summary, and has the PDP-8 type it:

```rust
let h_state = hamurabi::new_game(42);
let summary = format!("YR {} POP {}", h_state.year, h_state.population);
```

It also presses the `3` key beforehand, which the program reads and stores at `0020`. I ran the same steps in a scratch program outside the repository and printed what happened:

```
summary: "YR 1 POP 100"
steps functional=199 gate=199
states equal: true
functional paper: "YR 1 POP 100"
stored key at 0o20: 0o63
```

`0o63` is octal for 51, the ASCII code of the character `3`. So the key got in, and the status line got out, in 199 CPU steps.

If you want to see the real game, that is a separate program, `code/programs/rust/play-hamurabi`. `cargo run -- --demo` plays ten years on autopilot with seed 1968. The first report looks like this:

```
HAMURABI: I BEG TO REPORT TO YOU,
IN YEAR 1, 0 PEOPLE STARVED, 5 CAME TO THE CITY.
POPULATION IS NOW 100.
THE CITY NOW OWNS 1000 ACRES.
YOU HARVESTED 3 BUSHELS PER ACRE.
RATS ATE 200 BUSHELS.
YOU NOW HAVE 2800 BUSHELS IN STORE.
LAND IS TRADING AT 26 BUSHELS PER ACRE.
```

The autopilot is not a brilliant ruler: in year 2 the report says `RATS ATE 4300 BUSHELS` and `YOU NOW HAVE 0 BUSHELS IN STORE`. That is the game doing what it has always done, which is punish you.

## Two computers, one answer

Here is the interesting part. The repository has two PDP-8s, and two Teletypes.

- The **functional** versions (`Pdp8Simulator`, `Asr33Functional`) are ordinary code: a match on the opcode, a register update.
- The **gate-level** versions (`Pdp8GateLevel`, `Asr33GateLevel`) are built from AND, OR, NOT and flip-flop primitives in the `logic-gates` package. The README for the bridge says its IOT decoder is made of gates, multiplexers, equality comparators and pulse gating.

The test loads the same 13 words and the same message into both machines, runs both to the halt instruction, and asserts three things: the step counts match (199 and 199), the entire final PDP-8 state matches (`sim.state() == cpu.state()`, which includes all of memory, the accumulator, link, program counter and flags), and the functional Teletype's paper roll reads `YR 1 POP 100`. It then renders the paper roll as ASCII art:

```
YR 1 POP 100█
```

The `█` is the print head's cursor sitting after the last character. This is differential testing: when you have a simple model and a faithful-but-complicated model, run both and demand identical behaviour. If the gate-level decoder had one wrong wire, a skip would go the wrong way or a character would be stored incorrectly, and the two machines would diverge.

I ran the whole conformance file for the bridge crate:

```
cargo test -p sim-pdp8-ge225-io-bridge --test conformance
running 11 tests
...
test test_end_to_end_pdp8_hamurabi_telemetry_differential_equivalence ... ok
test test_end_to_end_pdp8_lunar_lander_telemetry_differential_equivalence ... ok
test test_exhaustive_gate_level_iot_decoder_equivalence ... ok
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 30.82s
```

A twin test does the same for a lunar-lander status line.

## What "exhaustive" covers here, and what it does not

The bridge README says the decoder is "proved across all 64 device addresses, all 8 pulse combinations, and exhaustive data words". Read the test and the claim shrinks. `test_exhaustive_gate_level_iot_decoder_equivalence` loops over device codes 0 through `0o77` plus one extra out-of-range code (`0o103`), all 8 pulse combinations, and then a handful of sample values: 7 accumulator values, 2 keyboard-flag values, 2 printer-flag values and 7 buffer values. That is 65 × 8 × 7 × 2 × 2 × 7 = 101,920 combinations by my count. The device and pulse dimensions are fully covered. The data words are sampled, not exhaustive, since a 12-bit accumulator alone has 4,096 values and the test uses seven of them. For a decoder that mostly branches on device and pulse bits that is strong evidence, but it is not a proof, and the README overstates it.

Two more limits worth knowing.

First, the Hamurabi test asserts the **functional** Teletype's paper roll against the expected text. It does not assert the gate-level Teletype's text. The gate-level printer's equivalence comes from a separate test in `sim-teletype-asr33/tests/conformance.rs`, `test_exhaustive_256_byte_differential_equivalence`: for every one of the 256 byte values it compares both models bit by bit on all 11 bit clocks of the serial frame, along with the ready flags. So the chain is: same CPU state at halt, plus same wire bits for every byte. It is a good chain, but the README's phrase "identical ASCII rendering" is not literally what the Hamurabi test checks.

Second, "authentic machine code" here means this repository's own polling loop, which follows the PDP-8 Teletype convention. It is not a recovered historical binary.

## What we are not claiming about the history

The `hamurabi` package README tells a tidy story: that the game's name was shortened to fit an eight-character limit on a PDP-8 system. We went looking for a primary source and did not find one that settles it. A web search turned up secondary accounts that repeat a similar story, other accounts that call the spelling a deliberate misspelling, and even disagreement about who wrote the first version. None of that is a primary document, so this post does not repeat the claim. If you know of the original source (the original FOCAL listing, or David Ahl's book text), we would like to cite it.

## Try it yourself

```sh
cd code/packages/rust
cargo test -p sim-pdp8-ge225-io-bridge --test conformance
cd ../../programs/rust/play-hamurabi
cargo run -- --demo
```

If you have a favourite instruction on the PDP-8, find it in the IOT table above and ask: could I put this loop in 13 words? That is the delight of the machine. The whole conversation between a computer and a typewriter fits on a postcard.
