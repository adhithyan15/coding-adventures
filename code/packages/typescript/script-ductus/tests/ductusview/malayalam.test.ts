import { beforeAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  DUCTUS,
  ductusKey,
  penPathD,
  type LetterDuctus,
} from "../../src/strokes";
import {
  ductusFilmstrip,
  ductusFor,
  ductusFrame,
  ductusSteps,
  escapeXml,
  isSafeName,
  segmentEndFractions,
  svgMarkup,
  viewBoxFor,
  wrapCaption,
  type GlyphOutline,
  type SvgNode,
} from "../../src/ductusview";
import {
  chineseOutline,
  cyrillicOutline,
  devanagariOutline,
  gujaratiOutline,
  hebrewOutline,
  japaneseOutline,
  kannadaOutline,
  malayalamOutline,
  naskhOutline,
  tamilOutline,
  teluguOutline,
} from "../support/font-fixtures";
import { byTag } from "../support/svg-tree";

const MALAYALAM_E = DUCTUS[ductusKey("malayalam", "എ")];
const malayalamEOutline = malayalamOutline("എ");
const MALAYALAM_A = DUCTUS[ductusKey("malayalam", "അ")];
const malayalamAOutline = malayalamOutline("അ");
const MALAYALAM_AA = DUCTUS[ductusKey("malayalam", "ആ")];
const malayalamAaOutline = malayalamOutline("ആ");
const MALAYALAM_I = DUCTUS[ductusKey("malayalam", "ഇ")];
const malayalamIOutline = malayalamOutline("ഇ");
const MALAYALAM_U = DUCTUS[ductusKey("malayalam", "ഉ")];
const malayalamUOutline = malayalamOutline("ഉ");
const MALAYALAM_UU = DUCTUS[ductusKey("malayalam", "ഊ")];
const malayalamUuOutline = malayalamOutline("ഊ");
const MALAYALAM_O = DUCTUS[ductusKey("malayalam", "ഒ")];
const malayalamOOutline = malayalamOutline("ഒ");
const MALAYALAM_OO = DUCTUS[ductusKey("malayalam", "ഓ")];
const malayalamOoOutline = malayalamOutline("ഓ");
const MALAYALAM_CHILLU_L = DUCTUS[ductusKey("malayalam", "ൽ")];
const malayalamChilluLOutline = malayalamOutline("ൽ");
const MALAYALAM_CHILLU_N = DUCTUS[ductusKey("malayalam", "ൻ")];
const malayalamChilluNOutline = malayalamOutline("ൻ");
const MALAYALAM_CHILLU_LL = DUCTUS[ductusKey("malayalam", "ൾ")];
const malayalamChilluLLOutline = malayalamOutline("ൾ");
const MALAYALAM_CHILLU_RR = DUCTUS[ductusKey("malayalam", "ർ")];
const malayalamChilluRROutline = malayalamOutline("ർ");
const MALAYALAM_ZHA = DUCTUS[ductusKey("malayalam", "ഴ")];
const malayalamZhaOutline = malayalamOutline("ഴ");

describe("Malayalam എ — joined body, then a separate broad outer arch", () => {
  const steps = ductusSteps(MALAYALAM_E);
  const strip = ductusFilmstrip(MALAYALAM_E, malayalamEOutline);

  it("places one lift before the broad outer arch", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      true,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 1]);
  });

  it("reports three movements in two strokes", () => {
    expect(strip.frames).toHaveLength(3);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 3 movements");
  });

  it("keeps the joined body visible while the outer arch completes", () => {
    const last = strip.frames[2];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(1);
    expect(done[0].attrs.d).toBe(penPathD(MALAYALAM_E.strokes[0], 1));
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_E.strokes[1], 1));
  });
});

describe("Malayalam അ — joined left body, then joined right arch and loop", () => {
  const steps = ductusSteps(MALAYALAM_A);
  const strip = ductusFilmstrip(MALAYALAM_A, malayalamAOutline);

  it("places one lift before the right outer arch", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
      true,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0, 1, 1]);
  });

  it("reports five movements in two strokes", () => {
    expect(strip.frames).toHaveLength(5);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 5 movements");
  });

  it("keeps the left body visible while the right inner loop completes", () => {
    const last = strip.frames[4];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(1);
    expect(done[0].attrs.d).toBe(penPathD(MALAYALAM_A.strokes[0], 1));
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_A.strokes[1], 1));
  });
});

describe("Malayalam ആ — standalone left arch, then one long body run", () => {
  const steps = ductusSteps(MALAYALAM_AA);
  const strip = ductusFilmstrip(MALAYALAM_AA, malayalamAaOutline);

  it("places the sole lift before the inner curl", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      true,
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 1, 1, 1, 1]);
  });

  it("reports five movements across two strokes", () => {
    expect(strip.frames).toHaveLength(5);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 5 movements");
  });
});

describe("Malayalam ഇ — one expanding spiral-to-baseline run", () => {
  const steps = ductusSteps(MALAYALAM_I);
  const strip = ductusFilmstrip(MALAYALAM_I, malayalamIOutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0, 0]);
  });

  it("reports four movements in one stroke", () => {
    expect(strip.frames).toHaveLength(4);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 4 movements");
  });
});

describe("Malayalam ഉ — one broad spiral-to-baseline run", () => {
  const steps = ductusSteps(MALAYALAM_U);
  const strip = ductusFilmstrip(MALAYALAM_U, malayalamUOutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0]);
  });

  it("reports three movements in one stroke", () => {
    expect(strip.frames).toHaveLength(3);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 3 movements");
  });
});

describe("Malayalam ഊ — joined main body, then joined right flourish", () => {
  const steps = ductusSteps(MALAYALAM_UU);
  const strip = ductusFilmstrip(MALAYALAM_UU, malayalamUuOutline);

  it("places one lift before the compact upper arch", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
      true,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0, 1, 1]);
  });

  it("reports five movements in two strokes", () => {
    expect(strip.frames).toHaveLength(5);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 5 movements");
  });

  it("keeps the main body visible while the right flourish completes", () => {
    const last = strip.frames[4];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(1);
    expect(done[0].attrs.d).toBe(penPathD(MALAYALAM_UU.strokes[0], 1));
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_UU.strokes[1], 1));
  });
});

describe("Malayalam ഒ — joined left body, then a rounded right lobe", () => {
  const steps = ductusSteps(MALAYALAM_O);
  const strip = ductusFilmstrip(MALAYALAM_O, malayalamOOutline);

  it("places one lift before the right-side lobe", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([false, true]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 1]);
  });

  it("reports two movements in two strokes", () => {
    expect(strip.frames).toHaveLength(2);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 2 movements");
  });

  it("keeps the left body visible while the right lobe completes", () => {
    const last = strip.frames[1];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(1);
    expect(done[0].attrs.d).toBe(penPathD(MALAYALAM_O.strokes[0], 1));
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_O.strokes[1], 1));
  });
});

describe("Malayalam ഓ — short-o body, then a separate outer arc", () => {
  const steps = ductusSteps(MALAYALAM_OO);
  const strip = ductusFilmstrip(MALAYALAM_OO, malayalamOoOutline);

  it("places lifts before the body lobe and far-right arc", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      true,
      true,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 1, 2]);
  });

  it("reports three movements in three strokes", () => {
    expect(strip.frames).toHaveLength(3);
    expect(strip.penLifts).toBe(2);
    expect(strip.summary).toBe("3 strokes · 2 pen lifts · 3 movements");
  });

  it("keeps both body runs visible while the outer arc completes", () => {
    const last = strip.frames[2];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(2);
    expect(done.map((path) => path.attrs.d)).toEqual([
      penPathD(MALAYALAM_OO.strokes[0], 1),
      penPathD(MALAYALAM_OO.strokes[1], 1),
    ]);
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_OO.strokes[2], 1));
  });
});

describe("Malayalam ൽ — one joined run through both loops and the chillu hook", () => {
  const steps = ductusSteps(MALAYALAM_CHILLU_L);
  const strip = ductusFilmstrip(MALAYALAM_CHILLU_L, malayalamChilluLOutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0, 0, 0]);
  });

  it("reports five movements in one stroke", () => {
    expect(strip.frames).toHaveLength(5);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 5 movements");
  });

  it("finishes the one-run path at the above-line hook", () => {
    const last = strip.frames[4];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(0);
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_CHILLU_L.strokes[0], 1));
  });
});

describe("Malayalam ൻ — left body, then lifted right loop and chillu hook", () => {
  const steps = ductusSteps(MALAYALAM_CHILLU_N);
  const strip = ductusFilmstrip(MALAYALAM_CHILLU_N, malayalamChilluNOutline);

  it("places one lift before the right-side run", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      true,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 1, 1]);
  });

  it("reports four movements in two strokes", () => {
    expect(strip.frames).toHaveLength(4);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 4 movements");
  });

  it("keeps the left body visible while the right-side hook completes", () => {
    const last = strip.frames[3];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(1);
    expect(done[0].attrs.d).toBe(penPathD(MALAYALAM_CHILLU_N.strokes[0], 1));
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_CHILLU_N.strokes[1], 1));
  });
});

describe("Malayalam ൾ — one joined run through both bowls and the chillu hook", () => {
  const steps = ductusSteps(MALAYALAM_CHILLU_LL);
  const strip = ductusFilmstrip(MALAYALAM_CHILLU_LL, malayalamChilluLLOutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0, 0]);
  });

  it("reports four movements in one stroke", () => {
    expect(strip.frames).toHaveLength(4);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 4 movements");
  });

  it("finishes the one-run path at the above-line hook", () => {
    const last = strip.frames[3];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(0);
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_CHILLU_LL.strokes[0], 1));
  });
});

describe("Malayalam ർ — one joined run through the arch, loop, and chillu hook", () => {
  const steps = ductusSteps(MALAYALAM_CHILLU_RR);
  const strip = ductusFilmstrip(MALAYALAM_CHILLU_RR, malayalamChilluRROutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0]);
  });

  it("reports three movements in one stroke", () => {
    expect(strip.frames).toHaveLength(3);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 3 movements");
  });

  it("finishes the one-run path at the above-line hook", () => {
    const last = strip.frames[2];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(0);
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_CHILLU_RR.strokes[0], 1));
  });
});

describe("Malayalam ഴ — one joined run through the left arch, right loop, and lower hook", () => {
  const steps = ductusSteps(MALAYALAM_ZHA);
  const strip = ductusFilmstrip(MALAYALAM_ZHA, malayalamZhaOutline);

  it("keeps every movement in stroke zero without a lift", () => {
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      false,
    ]);
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 0]);
  });

  it("reports three movements in one stroke", () => {
    expect(strip.frames).toHaveLength(3);
    expect(strip.penLifts).toBe(0);
    expect(strip.summary).toBe("one unbroken stroke · 3 movements");
  });

  it("finishes the one-run path at the lower hook", () => {
    const last = strip.frames[2];
    const done = byTag(last, "path").filter(
      (path) => path.attrs.class === "ductus__done",
    );
    const pen = byTag(last, "path").find(
      (path) => path.attrs.class === "ductus__pen",
    )!;
    expect(done).toHaveLength(0);
    expect(pen.attrs.d).toBe(penPathD(MALAYALAM_ZHA.strokes[0], 1));
  });
});

// The Thooval-cited consonants: every movement stays in stroke zero, so the
// strip reports one unbroken stroke and its movement count.
const THOOVAL_MOVEMENTS: ReadonlyArray<readonly [glyph: string, movements: number]> = [
  ["ന", 4],
  ["മ", 4],
  ["സ", 5],
  ["ര", 3],
  ["ത", 4],
  ["ഷ", 6],
  ["പ", 3],
  ["വ", 3],
  ["ണ", 6],
  ["ട", 3],
  ["ദ", 3],
  ["ഹ", 4],
  ["ഗ", 3],
  ["റ", 2],
  ["ല", 5],
  ["ശ", 4],
  ["ബ", 6],
];

describe("Malayalam consonants cited to Thooval — one unbroken stroke each", () => {
  for (const [glyph, movements] of THOOVAL_MOVEMENTS) {
    it(`${glyph} draws ${movements} movements without a lift`, () => {
      const letter = DUCTUS[ductusKey("malayalam", glyph)];
      const steps = ductusSteps(letter);
      const strip = ductusFilmstrip(letter, malayalamOutline(glyph));
      expect(steps.every((step) => !step.startsAfterLift)).toBe(true);
      expect(steps.every((step) => step.strokeIndex === 0)).toBe(true);
      expect(strip.frames).toHaveLength(movements);
      expect(strip.penLifts).toBe(0);
      expect(strip.summary).toBe(`one unbroken stroke · ${movements} movements`);
      const last = strip.frames[movements - 1];
      const pen = byTag(last, "path").find(
        (path) => path.attrs.class === "ductus__pen",
      )!;
      expect(pen.attrs.d).toBe(penPathD(letter.strokes[0], 1));
    });
  }
});

// The Moag-cited glyphs: every numbered movement stays in stroke zero, so the
// strip reports one unbroken stroke and its movement count.
const MOAG_MOVEMENTS: ReadonlyArray<readonly [glyph: string, movements: number]> = [
  ["ക", 7],
  ["യ", 4],
  ["ഏ", 7],
  ["ഖ", 4],
  ["ങ", 5],
  ["ച", 4],
  ["ഛ", 5],
  ["ഞ", 7],
  ["ജ", 6],
  ["ഥ", 3],
  ["ധ", 4],
  ["ഭ", 4],
  ["ഫ", 3],
  ["ള", 4],
  ["ം", 1],
  ["ാ", 1],
  ["ി", 1],
  ["ീ", 2],
  ["ു", 3],
  ["ൂ", 4],
  ["ൃ", 2],
  ["െ", 2],
  ["േ", 3],
];

describe("Malayalam glyphs cited to Moag — one unbroken stroke each", () => {
  for (const [glyph, movements] of MOAG_MOVEMENTS) {
    it(`${glyph} draws ${movements} movement${movements === 1 ? "" : "s"} without a lift`, () => {
      const letter = DUCTUS[ductusKey("malayalam", glyph)];
      const steps = ductusSteps(letter);
      const strip = ductusFilmstrip(letter, malayalamOutline(glyph));
      expect(steps.every((step) => !step.startsAfterLift)).toBe(true);
      expect(steps.every((step) => step.strokeIndex === 0)).toBe(true);
      expect(strip.frames).toHaveLength(movements);
      expect(strip.penLifts).toBe(0);
      expect(strip.summary).toBe(
        `one unbroken stroke · ${movements} movement${movements === 1 ? "" : "s"}`,
      );
      const last = strip.frames[movements - 1];
      const pen = byTag(last, "path").find(
        (path) => path.attrs.class === "ductus__pen",
      )!;
      expect(pen.attrs.d).toBe(penPathD(letter.strokes[0], 1));
    });
  }
});

describe("Malayalam ൈ — two coils, one lift between them", () => {
  const ai = DUCTUS[ductusKey("malayalam", "ൈ")];
  const steps = ductusSteps(ai);
  const strip = ductusFilmstrip(ai, malayalamOutline("ൈ"));

  it("starts the second coil only after the lift", () => {
    expect(steps.map((step) => step.strokeIndex)).toEqual([0, 0, 1, 1]);
    expect(steps.map((step) => step.startsAfterLift)).toEqual([
      false,
      false,
      true,
      false,
    ]);
  });

  it("reports 4 movements across 2 strokes", () => {
    expect(strip.frames).toHaveLength(4);
    expect(strip.penLifts).toBe(1);
    expect(strip.summary).toBe("2 strokes · 1 pen lift · 4 movements");
  });
});

// The Jayasree-cited glyphs: one recorded stroke each, so every movement
// stays in stroke zero and the strip reports one unbroken stroke.
const JAYASREE_MOVEMENTS: ReadonlyArray<readonly [glyph: string, movements: number]> = [
  ["്", 2],
  ["ഠ", 2],
  ["൧", 4],
  ["൨", 3],
  ["൩", 5],
  ["൪", 4],
  ["൫", 5],
  ["൬", 6],
  ["൭", 3],
  ["൮", 5],
  ["൯", 6],
];

describe("Malayalam glyphs cited to Jayasree — one recorded stroke each", () => {
  for (const [glyph, movements] of JAYASREE_MOVEMENTS) {
    it(`${glyph} draws ${movements} movements without a lift`, () => {
      const letter = DUCTUS[ductusKey("malayalam", glyph)];
      const steps = ductusSteps(letter);
      const strip = ductusFilmstrip(letter, malayalamOutline(glyph));
      expect(steps.every((step) => !step.startsAfterLift)).toBe(true);
      expect(steps.every((step) => step.strokeIndex === 0)).toBe(true);
      expect(strip.frames).toHaveLength(movements);
      expect(strip.penLifts).toBe(0);
      expect(strip.summary).toBe(`one unbroken stroke · ${movements} movements`);
    });
  }
});

// The two-part signs: the left sign's run, one lift, then ാ.
describe("Malayalam ൊ and ോ — the left sign, one lift, then ാ", () => {
  for (const [glyph, leftMovements] of [
    ["ൊ", 2],
    ["ോ", 3],
  ] as const) {
    it(`${glyph} reports ${leftMovements + 1} movements across 2 strokes`, () => {
      const sign = DUCTUS[ductusKey("malayalam", glyph)];
      const steps = ductusSteps(sign);
      expect(steps.map((step) => step.strokeIndex)).toEqual([
        ...Array(leftMovements).fill(0),
        1,
      ]);
      expect(steps.map((step) => step.startsAfterLift)).toEqual([
        ...Array(leftMovements).fill(false),
        true,
      ]);
      const strip = ductusFilmstrip(sign, malayalamOutline(glyph));
      expect(strip.frames).toHaveLength(leftMovements + 1);
      expect(strip.penLifts).toBe(1);
      expect(strip.summary).toBe(`2 strokes · 1 pen lift · ${leftMovements + 1} movements`);
    });
  }
});
