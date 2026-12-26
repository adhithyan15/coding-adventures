# @coding-adventures/spice-netlist-parser

Small SPICE3 netlist parser that builds `@coding-adventures/spice-engine`
`Circuit` objects.

```ts
import { parseNetlist } from "@coding-adventures/spice-netlist-parser";

const netlist = parseNetlist(`
* RC low pass
V1 in 0 PULSE(0 1 0 1n 1n 10n 20n)
R1 in out 1k
C1 out 0 1u
.tran 1n 20n method=gear2
.end
`);

netlist.circuit.elements();
netlist.analyses;
```

This parser supports `R`, `C`, `L`, `V`, `I`, `D`, `Q`, `M`, `G`, `E`, `F`, and `H`
elements, `.model <name> D(...)` diode cards with `IS` and `VT` parameters,
`.model <name> NPN(...)` / `.model <name> PNP(...)` BJT cards with `IS`,
`BF` / `BETA_F`, `VT`, `CJE`, `CJC`, `TF`, and `TR` parameters,
`.model <name> NMOS(...)` /
`.model <name> PMOS(...)` MOSFET cards with Level-1 `VT0` / `VTO`, `KP`,
`LAMBDA`, `GAMMA`, `PHI`, `W`, `L`, `IS`, `N_SUB` / `NSUB`, and `T_NOM` /
`TNOM`, `CGSO`, `CGDO`, `CGBO`, `CBS`, and `CBD` parameters, capacitor
`IC=<voltage>` and inductor `IC=<current>`
initial conditions,
SPICE engineering suffixes, PWL/PULSE/SIN/EXP source forms, comments, `.end`,
`.subckt` / `X` instance expansion, and `.op`, `.tran`, `.dc`, `.ac`, `.tf`,
`.sens`, `.mc`, `.noise`, `.temp`, `.print`, `.plot`, `.save`, `.probe`,
`.measure`, `.four`, and `.options` analysis cards. Transient cards can carry
`method=euler|trap|gear2`; when omitted, `netlist.transientMethod()` falls back
to `.options method=<...>` if present.
Selected `.options` keys can also be turned into engine-call options with
`netlist.dcOpOptions()` and `netlist.adaptiveTransientOptions()`.
Runnable `.op`, `.dc`, `.ac dec` / `.ac log`, and `.tran` cards can be planned
and executed directly:

`.dc` accepts either `source start stop step` or a second four-token source
axis. The first source is the inner loop, while each result and selected-output
row retains the outer-axis source and value.

```ts
import { runNetlist } from "@coding-adventures/spice-netlist-parser";

const results = runNetlist(`
V1 in 0 DC 1 AC 1
R1 in out 1k
R2 out 0 1k
.op
.ac dec 1 1k 1k
.end
`);
```

## Resource limits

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

## Command line

Run a deck with a portable JSON result envelope:

```console
spice-netlist-parser run --json circuit.cir
cat circuit.cir | spice-netlist-parser run --json -
spice-netlist-parser inspect --json circuit.cir
```

The version-1 envelope contains the deck title and source-ordered analysis
records. Its object keys are canonicalized across the Python, Rust, and
TypeScript ports; transient records begin after initialization at `t=0`.
`inspect --json` returns the complete runnable plan in source-analysis order,
including the source analysis index and kind, without executing the circuit.

`.save`, `.probe`, `.print`, and `.plot` cards can be applied to executed
analysis results with `netlist.selectOutputs(results)`. Supported `.measure`
cards can be evaluated with `netlist.measureResults(results)`; the first
execution subset supports `FIND ... AT=<value>` plus `MAX`, `MIN`, `AVG`, and
`RMS` over optional `FROM=<value>` / `TO=<value>` ranges.

Deck-level `.temp` cards can be resolved into Kelvin with
`netlist.operatingTemperatureKelvin()`, and
`netlist.noiseTemperatureKelvin(noiseCard)` applies the SPICE precedence where
an explicit `.noise temp=<kelvin>` overrides the deck operating temperature.
