/**
 * Refusals and measurement corners.
 *
 * A netlist is typed by hand, so most of what can go wrong is a card that is
 * almost right. Each row below is one such card and the words the parser must
 * use to say what is wrong with it. The second half covers `.measure` over the
 * different kinds of sweep.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  NetlistParseError,
  inspectNetlistJson,
  measureResults,
  parseNetlist,
  runNetlist,
  runNetlistJson,
} from "../src/index.js";

/** A voltage divider: enough circuit for any analysis card to run on. */
const DIVIDER = "V1 in 0 DC 1 AC 1\nR1 in out 1k\nR2 out 0 1k\n";

const PARSE_REFUSALS: [string, string, string][] = [
  ["unterminated subcircuit", ".subckt a 1 2\nR1 1 2 1k\n", "missing .ends"],
  ["repeated model", ".model m D\n.model m D\n", "duplicate .model"],
  ["repeated subcircuit", ".subckt a 1\n.ends\n.subckt a 1\n.ends\n", "duplicate .subckt"],
  [".ends with extra words", ".subckt a 1\n.ends a b\n", ".ends expects at most"],
  [".ends naming another", ".subckt a 1\n.ends b\n", "does not match .subckt"],
  ["unknown subcircuit", "X1 1 0 nothing\n", "unknown subcircuit"],
  ["recursive subcircuit", ".subckt a 1\nX1 1 a\n.ends\nX2 n a\n", "recursive subcircuit"],
  ["wrong pin count", ".subckt a 1 2\nR1 1 2 1k\n.ends\nX1 n a\n", "expects 2 pins"],
  ["directive inside subcircuit", ".subckt a 1\n.op\n.ends\nX1 n a\n", "directives inside .subckt"],
  ["model text that is not a kind", ".model m 1\n", "invalid .model kind"],
  ["model parameters that are not pairs", ".model m D (junk)\n", "invalid .model parameter syntax"],
  ["non-positive NSUB", ".model m NMOS (NSUB=-1)\nM1 d g 0 0 m\n", "NSUB"],
  ["JFET with no model", "J1 d g s nothing\n", "unknown model"],
  ["JFET with a diode model", ".model m D\nJ1 d g s m\n", "expected \"NJF\" or \"PJF\""],
  ["source without a value", "V1 a 0\n", ""],
  ["DC without a value", "V1 a 0 DC\n", "DC source form requires a value"],
  ["AC without a magnitude", "V1 a 0 AC\n", "AC source form requires a magnitude"],
  ["AC with too much", "V1 a 0 AC 1 2 3\n", "magnitude and optional phase"],
  ["unknown source suffix", "V1 a 0 1 FOO\n", "unsupported source suffix"],
  ["unknown waveform", "V1 a 0 SFFM(0 1)\n", "unsupported source waveform"],
  ["odd PWL list", "V1 a 0 PWL(0 0 1)\n", "PWL requires time/value pairs"],
  ["unclosed waveform", "V1 a 0 SIN(0 1\n", ""],
  ["stray closing parenthesis", "V1 a 0 )\n", "unmatched closing parenthesis"],
  [".dc with four fields", ".dc V1 0 1\n", ".dc requires one or two"],
  [".noise zero points", ".noise V(out) V1 dec 0 1 10\n", "positive integer"],
  [".noise backwards", ".noise V(out) V1 dec 10 100 1\n", "frequencies must be positive"],
  [".measure FIND without AT", ".measure dc m FIND V(out)\n", "FIND requires AT"],
  [".measure MAX with AT", ".measure dc m MAX V(out) AT=1\n", "does not support AT"],
  [".measure unknown operation", ".measure dc m MEDIAN V(out)\n", "operation must be FIND"],
  [".measure bare option", ".measure dc m MAX V(out) FROM\n", "must be KEY=value"],
  [".measure unknown option", ".measure dc m MAX V(out) STEP=1\n", "unsupported option"],
  [".measure repeated option", ".measure dc m MAX V(out) TO=1 TO=2\n", "duplicate option"],
  [".measure empty option", ".measure dc m MAX V(out) TO=\n", "requires a value"],
  [".options with no name", ".options =1\n", "empty option name"],
  [".options with no value", ".options reltol=\n", "requires a value"],
  ["unknown numeric suffix", "R1 a 0 1qq\n", ""],
  [".param with a dangling name", ".param a\n", ""],
  [".param repeated", ".param a=1 a=2\n", "duplicate .param"],
  [".param bad name", ".param 1a=1\n", "invalid parameter name"],
  [".param short table", ".param a=table(1)\n", "selector and key/value pairs"],
  [".step on a source", ".step V1 0 1 1\n", ".step"],
  [".step without values", ".step param a list\n", ""],
  [".step zero increment", ".step param a 0 1 0\n", "non-zero"],
  [".step wrong direction", ".step param a 0 1 -1\n", "does not reach"],
  ["unknown brace parameter", "R1 a 0 {nope}\n", "unknown parameter"],
];

const MEASURE_REFUSALS: [string, string, string][] = [
  ["analysis that never ran", ".op\n.measure ac m MAX V(out)\n", "references missing"],
  ["operating point away from zero", ".op\n.measure op m FIND V(out) AT=1\n", "must be 0"],
  ["range over an operating point", ".op\n.measure op m MAX V(out) FROM=0\n", "requires swept samples"],
  ["AT outside the sweep", ".dc V1 0 1 1\n.measure dc m FIND V(out) AT=9\n", "outside the analysis range"],
  ["FROM after TO", ".dc V1 0 1 1\n.measure dc m MAX V(out) FROM=1 TO=0\n", "FROM must be <= TO"],
  ["missing node", ".op\n.measure op m MAX V(zz)\n", "missing voltage probe"],
  ["missing branch", ".op\n.measure op m MAX I(zz)\n", "missing branch current"],
  ["transfer function", ".tf V(out) V1\n.measure tf m MAX V(out)\n", ".tf"],
];

function refusal(run: () => unknown): string {
  try {
    run();
  } catch (error) {
    expect(error).toBeInstanceOf(NetlistParseError);
    return (error as Error).message;
  }
  return "(no error)";
}

describe("parser refusals", () => {
  for (const [name, deck, words] of PARSE_REFUSALS) {
    it(name, () => {
      const message = refusal(() => parseNetlist(deck));
      expect(message).not.toBe("(no error)");
      expect(message).toContain(words);
    });
  }
});

describe(".measure refusals", () => {
  for (const [name, cards, words] of MEASURE_REFUSALS) {
    it(name, () => {
      expect(refusal(() => measureResults(parseNetlist(DIVIDER + cards), runNetlist(DIVIDER + cards)))).toContain(words);
    });
  }
});

/** The measured values, by name, of a deck that must run cleanly. */
function measured(cards: string): Record<string, number> {
  const deck = DIVIDER + cards;
  const rows = measureResults(parseNetlist(deck), runNetlist(deck));
  return Object.fromEntries(rows.map((row) => [row.name, row.value]));
}

describe(".measure over sweeps", () => {
  it("finds, averages and takes the RMS over a DC ramp", () => {
    // V(out) is half of V1, which ramps 0, 1, 2 volts.
    const values = measured(
      ".dc V1 0 2 1\n" +
        ".measure dc at FIND V(out) AT=0.5\n" +
        ".measure dc hi MAX V(out)\n" +
        ".measure dc lo MIN V(out) FROM=0.5 TO=1.5\n" +
        ".measure dc mean AVG V(out)\n" +
        ".measure dc rms RMS V(out)\n" +
        ".measure dc across MAX V(in,out)\n" +
        ".measure dc ground MAX V(0,out)\n" +
        ".measure dc point AVG V(out) FROM=1 TO=1\n" +
        ".measure dc pointrms RMS V(out) FROM=1 TO=1\n",
    );
    expect(values["at"]).toBeCloseTo(0.25, 9);
    expect(values["hi"]).toBeCloseTo(1, 9);
    expect(values["lo"]).toBeCloseTo(0.25, 9);
    expect(values["mean"]).toBeCloseTo(0.5, 9);
    expect(values["rms"]).toBeCloseTo(Math.sqrt(0.375), 9);
    expect(values["across"]).toBeCloseTo(1, 9);
    expect(values["ground"]).toBeCloseTo(0, 9);
    expect(values["point"]).toBeCloseTo(0.5, 9);
    expect(values["pointrms"]).toBeCloseTo(0.5, 9);
  });

  it("interpolates complex AC samples and reports magnitudes", () => {
    const values = measured(
      ".ac dec 2 1 10\n" +
        ".measure ac mid FIND V(out) AT=1.5\n" +
        ".measure ac diff FIND V(in,out) AT=1.5\n" +
        ".measure ac toground FIND V(out,0) AT=2\n",
    );
    expect(values["mid"]).toBeCloseTo(0.5, 9);
    expect(values["diff"]).toBeCloseTo(0.5, 9);
    expect(values["toground"]).toBeCloseTo(0.5, 9);
  });
});

describe("JSON envelopes", () => {
  it("reports solver options, temperatures and probes", () => {
    const deck =
      DIVIDER +
      ".options gmin=1e-12 srcsteps=4 itl6=20 note=abc\n.temp 27 50\n.op\n.print op V(out) I(V1)\n";
    expect(() => JSON.parse(runNetlistJson(deck))).not.toThrow();
    expect(() => JSON.parse(inspectNetlistJson(deck))).not.toThrow();
    expect(() => parseNetlist(deck).operatingTemperatureKelvin(-1)).toThrow("non-negative");
  });
});
