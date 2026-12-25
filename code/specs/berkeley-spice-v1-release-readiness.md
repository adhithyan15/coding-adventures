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
| Analysis points x elements, over all runs | 5,000,000 | run |
| Elements x temperatures, over all step runs | 10,000,000 | run |
| Frequencies of a `dec` or `oct` sweep | 1e-300 to 1e300 Hz | parse |

The element cap is far above the few thousand nodes the solver is meant for. The
deck point limit comes from memory: on a two-element circuit, `run --json` peaks
near 650 MB at 100,000 points and does not fit 3 GB at a million. `run --json`
also refuses a deck whose `.control` block holds analysis lines the parser did
not count. There is no time budget.

`runNetlist(text, limits)`, `runNetlistJson(text, limits)` and
`runAnalysisPlan(parsed, plan, limits)` take `{ totalAnalysisPoints }`, a whole
number from 1 to 1,000,000; anything else is a `NetlistLimitError`. The command
line passes it on as `run --json --max-points <count> <deck>`. Nothing is read
from the environment. The other limits are fixed, so 5,000,000 points x
elements still applies to a raised budget. A million points need several
gigabytes of memory, above all with `run --json`.
