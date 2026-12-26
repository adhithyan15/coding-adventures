# Berkeley SPICE v1 Release Readiness

This report freezes the first shipping cut of the cross-language Berkeley
SPICE core. The executable source of truth is
`code/grammars/spice/berkeley-v1-release-manifest.json`; this document explains
what that gate means for users.

## Release Gate

All three parser/engine ports must execute the shared corpus successfully:

- at least 14 numerical core decks, covering `.op`, `.dc`, `.ac`, `.tran`, and
  `.tf`, plus diode, NPN BJT, NJF, and Level-1 NMOS reference circuits;
- at least nine syntax decks, including accepted cards, supported diagnostics,
  and deliberate exclusions; and
- at least one successful and one failing command-line deck through
  `spice-netlist-parser run --json <deck|->`.

The core numerical corpus and syntax corpus landed in PRs #14485 and #14513.
The public CLI contract landed in PR #14539. This release gate binds those
artifacts together and is run by every Python, TypeScript, and Rust package.

## Command-Line And JSON Contract

Run either a deck path or standard input:

```text
spice-netlist-parser run --json deck.cir
cat deck.cir | spice-netlist-parser run --json -
```

Success returns exit status `0` and one canonical JSON object with
`analyses`, `schemaVersion`, and `title`. Each analysis has `index`, `kind`,
and deterministic table `records`. `schemaVersion` is currently `1`.

Deck read, parse, or execution failures return exit status `1` and write a
diagnostic beginning `SPICE_CLI_ERROR:` to stderr. The code and exit status are
stable; explanatory detail is intentionally not byte-for-byte portable across
the three implementation languages. Invalid invocation returns status `2`.

## Supported Berkeley v1 Surface

The supported-card matrix covers independent voltage/current sources, R/C/L,
diodes, BJTs, JFETs, and Level-1 MOS devices; D, NPN, PNP, NJF, PJF, and
Level-1 NMOS/PMOS models; `.op`, `.dc`, `.ac`, `.tran`, and `.tf`; titles and
comments; logical continuations; flat `.subckt` expansion; `.save`; and `.end`.
The exact list is intentionally machine-readable in the release manifest.

Nested subcircuits, MOS levels other than 1, vendor/ngspice extensions, and
`.control` command execution are deliberate exclusions. Other cards and model
parameters may exist in a parser implementation, but they are not Berkeley
SPICE v1 compatibility promises until a later corpus phase adds them.

## TypeScript netlist parser resource limits

A deck is untrusted input, so these are checked before the work or memory they
guard is spent. Exceeding one is a `NetlistParseError`.

| Limit | Value | When |
| --- | --- | --- |
| Points of one `.dc`, `.tran`, `.ac` or `.noise` card | 1,000,000 | parse |
| `.noise` frequencies over all cards | 1,000,000 | parse |
| `.step` cards / combined runs | 100 / 10,000 | parse |
| Circuit elements, after subcircuit expansion | 100,000 | parse |
| Subcircuit instances / nesting depth | 100,000 / 100 | parse |
| Text produced by expansion | 50,000,000 characters | parse |
| Analysis points: step runs x temperatures x points of every analysis | 100,000 (caller may set up to 1,000,000) | run |
| Values kept over all runs: points x (elements x (1 + write markers) + written, printed and `.four` probes + `.measure` cards) | 5,000,000 | run |
| Analysis cards | 100 | parse |
| Output cards (`.print`, `.plot`, `.save`, `.probe`, `.measure`, `.four`) / their probes | 100 / 1,000 | parse |
| `write` and `wrdata` lines / probes named on them / `set` options | 16 / 100 / 16 | parse |
| Elements x temperatures, and elements plus subcircuit instances, over all step runs | 10,000,000 | run |
| One name: node, element, model, parameter, `.measure` or written file | 256 characters (`nameLength`, up to 4,096) | parse |
| One `write`, `wrdata` or `set` line | 1,024 characters (`controlLineLength`, up to 16,384) | parse |
| Estimated characters of names in the results, over all runs | 50,000,000 (`outputCharacters`, up to 500,000,000) | run |
| Deck characters, expanded subcircuit characters and instances, over all `.step` runs | 20,000,000 (`reparsedCharacters`, up to 200,000,000) | run |
| Frequencies of a `dec` or `oct` sweep | 1e-300 to 1e300 Hz | parse |

**These estimates are best-effort, not guarantees.** That covers
`outputCharacters`, `reparsedCharacters` and the element and instance totals
multiplied by the number of `.step` runs. Two ways past them are known
([#23048](https://github.com/adhithyan15/coding-adventures/issues/23048)): `.noise` result rows are not counted by
`outputCharacters`, and MOSFET `.model` parameters copied again on every
`.step` run are not counted by `reparsedCharacters`. The real bound is the
injected fuel/step counter planned in [#22991](https://github.com/adhithyan15/coding-adventures/issues/22991). Until then, anyone
running untrusted decks should also apply process-level memory and time limits,
for example a worker thread with `resourceLimits` and a timeout.

The element cap is far above the few thousand nodes the solver is meant for. The
deck point limit comes from memory: on a two-element circuit, `run --json` peaks
near 650 MB at 100,000 points and does not fit 3 GB at a million. The card limit
is there because each card is solved for every run and temperature.

`run --json` never gives the engine the deck you wrote. It writes a new one from
the cards, `write`, `wrdata` and `set` lines this parser read and counted, so a
line inside `.control` or an unused `.subckt` cannot start an analysis. There is no time budget.

`runNetlist(text, limits)`, `runNetlistJson(text, limits)` and
`runAnalysisPlan(parsed, plan, limits)` take `{ totalAnalysisPoints }`, a whole
number from 1 to 1,000,000; anything else is a `NetlistLimitError`. The command
line passes it on as `run --json --max-points <count> <deck>`. Nothing is read
from the environment. The other limits are fixed, so the 5,000,000 values limit
still applies to a raised budget. A million points need several
gigabytes of memory, above all with `run --json`.
