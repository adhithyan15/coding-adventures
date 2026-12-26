/**
 * Resource exhaustion from short decks (CWE-400, CWE-770, CWE-835). Every deck
 * here is a few lines, or one repeated line, and must be refused before the
 * work it asks for is started.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  NetlistLimitError,
  buildAnalysisPlan,
  parseNetlist,
  runAnalysisPlan,
  runNetlist,
  runNetlistJson,
} from "../src/index.js";

const circuit = "* budget\nV1 in 0 DC 1 AC 1\nR1 in 0 1k\n";
const deck = (...lines: string[]) => `${circuit}${lines.join("\n")}\n.end\n`;
const lines = (count: number, line: (index: number) => string) =>
  Array.from({ length: count }, (_value, index) => line(index));

/** `X` lines using one subcircuit of `parts` resistors. */
const expanded = (parts: number, uses: number, node = "0") =>
  deck(
    ".subckt big a",
    ...lines(parts, (i) => `R${i} a ${node} 1k`),
    ".ends",
    ...lines(uses, (i) => `X${i} in big`),
    ".op",
  );

describe("CWE-835: .step must terminate", () => {
  it("CWE-835: refuses a start, stop or increment that is not finite", () => {
    for (const card of ["0 1 1e999", "0 1e999 1", "1e999 0 1"]) {
      expect(() => parseNetlist(deck(`.step param x ${card}`))).toThrow("must be finite");
    }
  });

  it("CWE-835: keeps the stop value that rounding leaves a hair short", () => {
    const parsed = parseNetlist(deck(".step param x 0 0.3 0.1"));
    expect(parsed.stepCards[0]!.values).toHaveLength(4);
  });

  it("CWE-835: refuses frequencies where a sweep cannot advance", () => {
    for (const card of [
      ".ac dec 10 4.9e-324 1",
      ".ac dec 1 1e299 1.7976931348623157e308",
      ".noise v(in) V1 dec 10 4.9e-324 1",
    ]) {
      expect(() => parseNetlist(deck(card))).toThrow("frequenc");
    }
    // start == stop with a huge count gives a ratio of exactly 1.
    expect(() => parseNetlist(deck(".ac dec 1e300 1 1"))).toThrow("point count exceeds");
  });
});

describe("CWE-770: limits apply to the whole deck", () => {
  const over = "total analysis point count of the deck exceeds";

  it("CWE-770: step runs multiply analysis points", () => {
    const hostile = deck(".param p 1", ".step param p 1 10000 1", ".dc V1 0 999999 1");
    expect(() => runNetlist(hostile)).toThrow(over);
    expect(() => runNetlistJson(hostile)).toThrow(over);
  });

  it("CWE-770: many analysis cards add up", () => {
    expect(() => runNetlist(deck(...lines(40, () => ".dc V1 0 999999 1")))).toThrow(over);
  });

  it("CWE-770: temperatures multiply analysis points", () => {
    expect(() => runNetlist(deck(".temp 25 50 75", ".dc V1 0 50000 1"))).toThrow(over);
  });

  it("CWE-770: a stepped parameter that grows a sweep is costed before any run", () => {
    const hostile = deck(".param s 1", ".step param s list 1 999999 999999", ".dc V1 0 {s} 1");
    expect(() => runNetlist(hostile)).toThrow(over);
  });

  it("CWE-400: an analysis line hidden in .control is not solved", () => {
    const hostile = deck(".op", ".control", ...lines(40, () => ".dc V1 0 999999 1"), ".endc");
    const payload = JSON.parse(runNetlistJson(hostile)) as { analyses: { kind: string }[] };
    expect(payload.analyses.map((analysis) => analysis.kind)).toEqual(["op"]);
  });

  it("CWE-770: points are limited harder on a large circuit", () => {
    const hostile = deck(...lines(1000, (i) => `R${i + 2} in 0 1k`), ".dc V1 0 10000 1");
    expect(() => runNetlist(hostile)).toThrow("analysis points times values kept per point exceeds");
  });

  it("CWE-770: elements are limited over all runs and temperatures", () => {
    const hostile = deck(
      ...lines(2000, (i) => `R${i + 2} in 0 1k`),
      ".param p 1",
      ".step param p 1 10000 1",
    );
    expect(() => runNetlist(hostile)).toThrow("total element count over all runs exceeds");
  });

  it("CWE-770: a deck inside the budget still runs", () => {
    const results = runNetlist(deck(".param p 1", ".step param p 1 3 1", ".dc V1 0 1 1"));
    expect(results).toHaveLength(3);
  });
});

describe("CWE-770: parsing does not allocate past the limits", () => {
  it("CWE-770: .step cards are refused as their product passes the limit", () => {
    const cards = lines(40000, (i) => `.step param p${i} 1 10000 1`);
    expect(() => parseNetlist(deck(...cards))).toThrow(".step run count exceeds");
  });

  it("CWE-770: single-value .step cards are limited in number", () => {
    const cards = lines(40000, (i) => `.step param p${i} list 1`);
    expect(() => parseNetlist(deck(...cards))).toThrow(".step card count exceeds");
  });

  it("CWE-770: .noise frequencies are counted across cards", () => {
    const card = ".noise v(in) V1 lin 600000 1 2";
    expect(() => parseNetlist(deck(card, card))).toThrow(".noise point count exceeds");
  });

  it("CWE-776: expanded elements are limited, not only instances", () => {
    expect(() => parseNetlist(expanded(1000, 101))).toThrow("circuit element count exceeds");
  });

  it("CWE-776: the text expansion produces is limited", () => {
    const hostile = expanded(10, 200, "n".repeat(30000));
    expect(() => parseNetlist(hostile)).toThrow("expanded subcircuit text exceeds");
  });

  it("CWE-770: octave sweeps are counted per octave", () => {
    // 100,000 per octave over three decades is 996,578 points; over six it is
    // 1,993,157, which a per-decade estimate would call 600,000.
    expect(parseNetlist(deck(".ac oct 100000 1 1k")).analyses).toHaveLength(1);
    expect(() => parseNetlist(deck(".ac oct 100000 1 1meg"))).toThrow(".ac point count exceeds");
  });
});

describe("CWE-770: the total point budget is passed in by the caller", () => {
  // 0 to 100000 in steps of 1 is 100,001 points.
  const justOver = deck(".dc V1 0 100000 1");
  const tiny = deck(".dc V1 0 1 1");

  it("CWE-770: the default refuses 100,001 points", () => {
    expect(() => runNetlist(justOver)).toThrow("exceeds the limit of 100000");
    expect(() => runNetlist(justOver, {})).toThrow("exceeds the limit of 100000");
    expect(() => runNetlistJson(justOver)).toThrow("exceeds the limit of 100000");
  });

  it("CWE-770: a raised limit accepts 100,001 points", () => {
    const results = runNetlist(justOver, { totalAnalysisPoints: 100_001 });
    expect(results[0]!.result).toHaveLength(100_001);
  });

  it("CWE-770: the limit reaches every step run and the JSON runner", () => {
    const stepped = deck(".param p 1", ".step param p 1 2 1", ".dc V1 0 1 1");
    for (const run of [runNetlist, runNetlistJson]) {
      expect(() => run(tiny, { totalAnalysisPoints: 1 })).toThrow("exceeds the limit of 1");
      expect(() => run(stepped, { totalAnalysisPoints: 3 })).toThrow("exceeds the limit of 3");
      expect(run(stepped, { totalAnalysisPoints: 4 }).length > 0).toBe(true);
    }
  });

  it("CWE-770: nothing above 1,000,000 can be asked for", () => {
    for (const run of [runNetlist, runNetlistJson]) {
      expect(() => run(tiny, { totalAnalysisPoints: 1_000_001 })).toThrow(
        "from 1 to 1000000, got 1000001",
      );
      expect(() => run(tiny, { totalAnalysisPoints: 1_000_000 })).not.toThrow();
    }
  });

  it("CWE-20: a limit that is not a positive whole number is a typed error", () => {
    for (const value of [NaN, Infinity, -Infinity, 1.5, 0, -1, "200000", null]) {
      let thrown: unknown;
      try {
        runNetlist(tiny, { totalAnalysisPoints: value as number });
      } catch (error) {
        thrown = error;
      }
      expect(thrown instanceof NetlistLimitError).toBe(true);
    }
  });
});

describe("CWE-436: the engine runs only what the parser counted", () => {
  // The engine used to read the user's text itself. It did not skip .control
  // blocks or unused .subckt bodies, and stopped at the first .end it met.
  const big = ".tran 1u 20m";
  const small = ".tran 1m 2m";
  const hidden: Record<string, string[]> = {
    ".end in .subckt": [".subckt unused a", big, ".end", ".ends"],
    ".end in .control": [".control", big, ".end", ".endc"],
    "upper-case .END": [".control", big, ".END", ".endc"],
    "leading whitespace": [".subckt unused a", `   ${big}`, "\t .End", ".ends"],
    "upper-case .TRAN": [".control", ".TRAN 1u 20m", "  .end", ".endc"],
  };

  for (const [name, block] of Object.entries(hidden)) {
    it(`CWE-436: ${name} cannot smuggle in an analysis`, () => {
      const payload = JSON.parse(runNetlistJson(deck(...block, small), { totalAnalysisPoints: 10 })) as {
        analyses: { records: unknown[] }[];
      };
      expect(payload.analyses).toHaveLength(1);
      expect(payload.analyses[0]!.records.length <= 3).toBe(true);
    });
  }

  it("CWE-436: output and option lines are rebuilt, not copied", () => {
    const payload = JSON.parse(runNetlistJson(deck(
      ".subckt unused a", ".save V(nowhere)", ".end", ".ends",
      ".op", ".save V(in)",
      ".control", "set filetype=ascii", "set nonsense", "write a.raw V(in)", ".endc",
    ))) as { rawfiles: { marker: string; options: string[] }[] };
    expect(payload.rawfiles.map((file) => [file.marker, file.options])).toEqual(
      [["write a.raw V(in)", ["set filetype=ascii"]]],
    );
  });

  it("CWE-436: every kind of analysis card survives being rebuilt", () => {
    const payload = JSON.parse(runNetlistJson(deck(
      ".op", ".dc V1 0 1 1", ".ac dec 1 1k 1k", ".tran 1m 2m", ".tf V(in) V1", ".sens V(in)",
      ".noise V(in) V1 lin 2 1 10", ".noise V(in) V1 5 temp=350",
      ".print dc V(in)", ".plot tran V(in)", ".probe V(in)", ".probe ac V(in)",
    ))) as { analyses: { kind: string }[] };
    expect(payload.analyses.map((analysis) => analysis.kind)).toEqual(
      ["op", "dc", "ac", "tran", "tf", "sens", "noise", "noise"],
    );
  });
});

describe("CWE-770: outputs multiply results, so they are budgeted", () => {
  const control = (count: number) =>
    [".control", ...lines(count, (i) => `write f${i}.raw V(in)`), ".endc"];
  const over = "analysis points times values kept per point exceeds";

  it("CWE-770: write markers are limited in number and in probes", () => {
    expect(() => parseNetlist(deck(".op", ...control(100)))).toThrow("write marker count exceeds");
    const wide = [".control", `write f.raw ${"V(in) ".repeat(101)}`, ".endc"];
    expect(() => parseNetlist(deck(".op", ...wide))).toThrow("probe count of write markers exceeds");
    const options = [".control", ...lines(17, () => "set appendwrite"), ".endc"];
    expect(() => parseNetlist(deck(".op", ...options))).toThrow("rawfile option count exceeds");
  });

  it("CWE-770: each write marker is charged for every point", () => {
    const hostile = deck("R2 in 0 1k", "R3 in 0 1k", ".dc V1 0 90000 1", ...control(16));
    expect(() => runNetlist(hostile)).toThrow(over);
  });

  for (const [name, card] of [
    [".measure", (i: number) => `.measure dc m${i} MAX V(in)`],
    [".print", () => `.print dc ${"V(in) ".repeat(3)}`],
    [".four", () => `.four 1k ${"V(in) ".repeat(3)}`],
  ] as const) {
    it(`CWE-770: ${name} is charged for every point`, () => {
      expect(() => runNetlist(deck(".dc V1 0 60000 1", ...lines(100, card)))).toThrow(over);
    });
  }

  it("CWE-770: output cards and probes are limited", () => {
    expect(() => parseNetlist(deck(...lines(101, () => ".save V(in)")))).toThrow("output card count exceeds");
    expect(() => parseNetlist(deck(`.save ${"V(in) ".repeat(1001)}`))).toThrow("output probe count exceeds");
  });
});

describe("CWE-407: analysis cards are limited before anything runs", () => {
  it("CWE-407: refuses 2,000 repeated .op lines", () => {
    const hostile = deck(...lines(2000, () => ".op"));
    expect(() => runNetlist(hostile)).toThrow("analysis card count exceeds");
    expect(() => runNetlistJson(hostile)).toThrow("analysis card count exceeds");
  });

  it("CWE-407: a plan handed in directly is held to the same cap", () => {
    const parsed = parseNetlist(deck(".op"));
    const step = buildAnalysisPlan(parsed)[0]!;
    expect(() => runAnalysisPlan(parsed, lines(101, () => "").map(() => step))).toThrow(
      "analysis card count exceeds",
    );
  });
});

describe("CWE-770: names and control lines are short", () => {
  const long = "n".repeat(257);
  const control = (...commands: string[]) => [".control", ...commands, ".endc"];

  for (const [what, cards] of [
    ["node", [`R2 in ${long} 1k`, `R3 ${long} 0 1k`]],
    ["element", [`R${long} in 0 1k`]],
    ["model", [`.model ${long} D(IS=1e-14)`]],
    ["parameter", [`.param ${long}=1`]],
    [".measure", [`.measure dc ${long} MAX V(in)`]],
    ["written file", control(`write ${long} V(in)`)],
  ] as const) {
    it(`CWE-770: refuses a ${what} name over 256 characters`, () => {
      expect(() => parseNetlist(deck(...cards, ".op"))).toThrow("name length exceeds the limit of 256");
    });
  }

  it("CWE-770: refuses a long write or wrdata line, with a typed error", () => {
    for (const command of ["write", "wrdata"]) {
      const probes = `V(${"a".repeat(200)}) `.repeat(6);
      const hostile = deck(".op", ...control(`${command} f ${probes}`));
      let thrown: unknown;
      try {
        runNetlistJson(hostile);
      } catch (error) {
        thrown = error;
      }
      expect(thrown instanceof NetlistLimitError).toBe(true);
      expect(String(thrown)).toContain("length exceeds");
    }
  });

  it("CWE-770: names repeated in every record are budgeted", () => {
    const node = "n".repeat(200);
    const hostile = deck(`R2 in ${node} 1k`, `R3 ${node} 0 1k`, ".dc V1 0 2000 1");
    expect(() => runNetlistJson(hostile, { outputCharacters: 100_000 })).toThrow(
      "estimated characters of names in the results exceeds",
    );
    expect(() => runNetlist(deck(".dc V1 0 2000 1"), { outputCharacters: 100_000 })).not.toThrow();
  });

  it("CWE-770: write lines repeated over step runs are budgeted", () => {
    const hostile = deck(
      ".param p 1", ".step param p 1 50 1", ".op",
      ...control(`write ${"f".repeat(200)} V(in)`),
    );
    expect(() => runNetlistJson(hostile, { outputCharacters: 20_000 })).toThrow(
      "estimated characters of names in the results exceeds",
    );
  });

  it("CWE-20: every limit has a ceiling and takes only whole numbers", () => {
    for (const [name, ceiling] of [
      ["nameLength", 4096],
      ["controlLineLength", 16384],
      ["outputCharacters", 500_000_000],
      ["reparsedCharacters", 200_000_000],
    ] as const) {
      expect(() => parseNetlist(deck(".op"), { [name]: ceiling })).not.toThrow();
      for (const value of [ceiling + 1, 0, 1.5, NaN, Infinity]) {
        expect(() => parseNetlist(deck(".op"), { [name]: value })).toThrow(`${name} must be a whole number`);
      }
    }
    expect(() => parseNetlist(deck(`R${long} in 0 1k`), { nameLength: 300 })).not.toThrow();
  });
});

describe("CWE-407: .step re-reads the deck a bounded amount", () => {
  const stepped = (runs: number) =>
    deck(".param p 1", `.step param p 1 ${runs} 1`, ".op", ...lines(100, () => ".options reltol=1"));

  it("CWE-407: refuses runs times deck size over an injected limit", () => {
    for (const run of [runNetlist, runNetlistJson]) {
      expect(() => run(stepped(100), { reparsedCharacters: 10_000 })).toThrow(
        "deck characters times .step runs exceeds",
      );
      expect(() => run(stepped(2), { reparsedCharacters: 10_000 })).not.toThrow();
    }
  });

  it("CWE-407: the default refuses 10,000 runs of a large deck", () => {
    expect(() => runNetlist(deck(
      ".param p 1", ".step param p 1 10000 1", ".op", ...lines(200, () => "* padding padding"),
    ))).toThrow("deck characters times .step runs exceeds the limit of 20000000");
  });
});

describe("CWE-436: comments on control lines", () => {
  it("CWE-436: .end with a trailing comment ends collection, and write comments are dropped", () => {
    const payload = JSON.parse(runNetlistJson(deck(
      ".op", ...[".control", "write a.raw V(in) ; keep out", ".endc"],
      ".end;x", ".control", "write late.raw V(in)", ".endc",
    ))) as { rawfiles: { marker: string }[] };
    expect(payload.rawfiles.map((file) => file.marker)).toEqual(["write a.raw V(in)"]);
  });
});

describe("CWE-770: stepValues is charged every time it is written", () => {
  const name = `p${"x".repeat(199)}`;
  const stepped = (...cards: string[]) =>
    deck(`.param ${name}=1`, `.step param ${name} 1 20 1`, ".op", ...cards);
  const over = "estimated characters of names in the results exceeds";

  it("CWE-770: once per measure card in every run", () => {
    const cards = lines(20, (i) => `.measure op m${i} MAX V(in)`);
    expect(() => runNetlistJson(stepped(...cards), { outputCharacters: 50_000 })).toThrow(over);
  });

  it("CWE-770: once per written file in every run", () => {
    const cards = [".control", ...lines(16, (i) => `write f${i} V(in)`), ".endc"];
    expect(() => runNetlistJson(stepped(...cards), { outputCharacters: 50_000 })).toThrow(over);
  });

  it("CWE-770: a control character counts as the six JSON writes", () => {
    const hostile = deck(`R2 in ${"\u0001".repeat(100)} 1k`, ".dc V1 0 100 1");
    expect(() => runNetlistJson(hostile, { outputCharacters: 40_000 })).toThrow(over);
  });

  it("CWE-755: a RangeError while building the results is a NetlistLimitError", () => {
    let thrown: unknown;
    try {
      runNetlistJson(deck(".op"), {}, () => {
        throw new RangeError("Invalid string length");
      });
    } catch (error) {
      thrown = error;
    }
    expect(thrown instanceof NetlistLimitError).toBe(true);
    expect(String(thrown)).toContain("too large to build: Invalid string length");
  });
});

describe("CWE-407: subcircuit expansion is charged for every .step run", () => {
  // Each definition instantiates the one before it twice and holds no element.
  const empties = (depth: number) => [
    ".subckt s0 a", ".ends",
    ...lines(depth, (i) => [`.subckt s${i + 1} a`, `X1 a s${i}`, `X2 a s${i}`, ".ends"].join("\n")),
  ];
  const over = "expanded and deck characters times .step runs exceeds";

  it("CWE-407: empty nested instances are costed before the runs", () => {
    const hostile = deck(...empties(8), "X9 in s8", ".param p 1", ".step param p 1 100 1", ".op");
    expect(() => runNetlist(hostile, { reparsedCharacters: 200_000 })).toThrow(over);
  });

  it("CWE-407: a stepped value that names a larger subcircuit is costed as it is read", () => {
    const value = (p: number) => p.toPrecision(15);
    const hostile = deck(
      ...empties(8),
      `.subckt t${value(1)} a`, ".ends",
      ...lines(29, (i) => [`.subckt t${value(i + 2)} a`, "X1 a s8", ".ends"].join("\n")),
      "X9 in t{p}", ".param p 1", ".step param p 1 30 1", ".op",
    );
    expect(() => runNetlist(hostile, { reparsedCharacters: 120_000 })).toThrow(over);
  });

  it("CWE-407: instances count as elements over all runs", () => {
    const hostile = deck(...empties(10), "X9 in s10", ".param p 1", ".step param p 1 10000 1", ".op");
    expect(() => runNetlist(hostile, { reparsedCharacters: 200_000_000 })).toThrow(
      "total element count over all runs exceeds",
    );
  });
});
