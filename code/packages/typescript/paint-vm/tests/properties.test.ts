/**
 * Property and fuzz tests for the dispatch VM (REPO01 1b).
 *
 * The VM draws nothing itself: it routes instructions to handlers and diffs
 * scenes. So its properties are about routing and diffing:
 *
 *   1. execute() visits every instruction a recording backend should see, in
 *      painter's order, and refuses only deliberately: an unknown kind, a
 *      null context, or nesting past MAX_NESTING_DEPTH (including a scene
 *      that contains itself). Never a stack overflow.
 *   2. A refused render leaves the VM usable: the next scene draws normally.
 *   3. patch() with callbacks reports exactly the deletions and insertions
 *      its contract describes, and nothing at all for an unchanged scene.
 *
 * Seeded (xorshift32), so every failure names a reproducible case.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { paintGroup, paintRect, paintScene, type PaintInstruction, type PaintScene } from "@coding-adventures/paint-instructions";
import { MAX_NESTING_DEPTH, NestingTooDeepError, NullContextError, PaintVM, UnknownInstructionError, deepEqual } from "../src/index.js";

class Rng {
  private state: number;
  constructor(seed: number) {
    this.state = seed >>> 0 || 1;
  }
  below(bound: number): number {
    let x = this.state;
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    this.state = x >>> 0;
    return this.state % bound;
  }
}

const CONTAINERS = new Set(["group", "layer", "clip"]);

/** A VM whose handlers record the kind and depth of every instruction drawn. */
function recordingVm(): { vm: PaintVM<string[]>; log: string[] } {
  const vm = new PaintVM<string[]>((log) => {
    log.length = 0;
  });
  for (const kind of ["rect", "ellipse", "line", "text", "group", "layer", "clip"]) {
    vm.register(kind, (instruction, log, self) => {
      log.push(instruction.kind);
      if (CONTAINERS.has(instruction.kind)) {
        for (const child of (instruction as { children: PaintInstruction[] }).children) self.dispatch(child, log);
      }
    });
  }
  return { vm, log: [] };
}

/** The pre-order walk a correct VM must reproduce. */
function expectedOrder(instructions: readonly PaintInstruction[]): string[] {
  return instructions.flatMap((instruction) => [
    instruction.kind,
    ...(CONTAINERS.has(instruction.kind) ? expectedOrder((instruction as { children: PaintInstruction[] }).children) : []),
  ]);
}

function tree(rng: Rng, depth: number, unknownPercent: number): PaintInstruction {
  if (rng.below(100) < unknownPercent) return { kind: `mystery-${rng.below(3)}` } as unknown as PaintInstruction;
  if (depth > 0 && rng.below(3) === 0) {
    const kind = ["group", "layer", "clip"][rng.below(3)]!;
    const children = Array.from({ length: rng.below(4) }, () => tree(rng, depth - 1, unknownPercent));
    return { kind, children, x: 0, y: 0, width: 1, height: 1 } as unknown as PaintInstruction;
  }
  return { ...paintRect(rng.below(10), rng.below(10), 1, 1), kind: ["rect", "ellipse", "line", "text"][rng.below(4)] } as unknown as PaintInstruction;
}

function hasUnknown(instructions: readonly PaintInstruction[]): boolean {
  return instructions.some(
    (instruction) =>
      instruction.kind.startsWith("mystery") ||
      (CONTAINERS.has(instruction.kind) && hasUnknown((instruction as { children: PaintInstruction[] }).children)),
  );
}

describe("execute() routes every instruction in painter's order", () => {
  it("over 2000 generated scenes, refusing only unknown kinds", () => {
    const rng = new Rng(0xd15c);
    const { vm, log } = recordingVm();
    for (let index = 0; index < 2000; index++) {
      const scene = paintScene(10, 10, "#fff", Array.from({ length: rng.below(5) }, () => tree(rng, 4, 3)));
      if (hasUnknown(scene.instructions)) {
        expect(() => vm.execute(scene, log)).toThrow(UnknownInstructionError);
        continue;
      }
      vm.execute(scene, log);
      expect(log).toEqual(expectedOrder(scene.instructions));
    }
  });

  it("a null context is refused before anything is drawn", () => {
    const { vm } = recordingVm();
    expect(() => vm.execute(paintScene(1, 1, "#fff", []), null as unknown as string[])).toThrow(NullContextError);
  });
});

describe("nesting is bounded, and a refusal does not poison the VM", () => {
  function chain(depth: number): PaintScene {
    let node: PaintInstruction = paintRect(0, 0, 1, 1);
    for (let level = 0; level < depth; level++) node = paintGroup([node]);
    return paintScene(1, 1, "#fff", [node]);
  }

  it("draws exactly MAX_NESTING_DEPTH levels and refuses one more", () => {
    const { vm, log } = recordingVm();
    // depth groups plus the rect inside them is depth + 1 dispatches deep.
    vm.execute(chain(MAX_NESTING_DEPTH - 1), log);
    expect(log.length).toBe(MAX_NESTING_DEPTH);
    expect(() => vm.execute(chain(MAX_NESTING_DEPTH), log)).toThrow(NestingTooDeepError);
  });

  it("refuses a 100,000-level scene and a self-containing one without overflowing the stack", () => {
    const { vm, log } = recordingVm();
    expect(() => vm.execute(chain(100_000), log)).toThrow(NestingTooDeepError);
    const loop = paintGroup([]);
    (loop.children as PaintInstruction[]).push(loop);
    expect(() => vm.execute(paintScene(1, 1, "#fff", [loop]), log)).toThrow(NestingTooDeepError);
  });

  it("after a refusal the next scene draws normally (the depth counter is restored)", () => {
    const { vm, log } = recordingVm();
    const throwing = new PaintVM<string[]>(() => {});
    throwing.register("group", (instruction, ctx, self) => {
      for (const child of (instruction as { children: PaintInstruction[] }).children) self.dispatch(child, ctx);
    });
    throwing.register("rect", () => {
      throw new Error("backend failure");
    });
    for (let attempt = 0; attempt < MAX_NESTING_DEPTH + 5; attempt++) {
      expect(() => throwing.execute(chain(3), [])).toThrow("backend failure");
    }
    // Had the counter leaked one level per failure, this would now refuse.
    throwing.register("ellipse", () => {});
    throwing.execute(paintScene(1, 1, "#fff", [paintGroup([{ ...paintRect(0, 0, 1, 1), kind: "ellipse" } as unknown as PaintInstruction])]), []);
    expect(() => vm.execute(chain(100_000), log)).toThrow(NestingTooDeepError);
    vm.execute(chain(3), log);
    expect(log).toEqual(["group", "group", "group", "rect"]);
  });

  it("deepEqual refuses a cycle or an absurd depth instead of overflowing", () => {
    const a = paintGroup([]);
    (a.children as PaintInstruction[]).push(a);
    const b = paintGroup([]);
    (b.children as PaintInstruction[]).push(b);
    expect(() => deepEqual(a, b)).toThrow(NestingTooDeepError);
    expect(deepEqual(chain(100).instructions, chain(100).instructions)).toBe(true);
    // The same object is equal to itself without being walked at all.
    expect(deepEqual(a, a)).toBe(true);
  });
});

describe("patch() reports exactly what changed", () => {
  function scene(rng: Rng, ids: string[]): PaintScene {
    return paintScene(
      10,
      10,
      "#fff",
      ids.map((id) => paintRect(rng.below(3), 0, 1, 1, id === "" ? {} : { id })),
    );
  }

  /** Distinct ids (or none) drawn from a small pool, so scenes overlap. */
  function ids(rng: Rng): string[] {
    const pool = ["a", "b", "c", "d", "e", "f"];
    const out: string[] = [];
    for (let i = rng.below(6); i > 0; i--) {
      const id = rng.below(4) === 0 ? "" : pool[rng.below(pool.length)]!;
      if (id === "" || !out.includes(id)) out.push(id);
    }
    return out;
  }

  it("over 2000 pairs: deletions are exactly the vanished ids, insertions exactly the new tail", () => {
    const rng = new Rng(0x9a7c4);
    const { vm, log } = recordingVm();
    for (let index = 0; index < 2000; index++) {
      const old = scene(rng, ids(rng));
      const next = scene(rng, ids(rng));
      const deleted: string[] = [];
      const inserted: number[] = [];
      vm.patch(old, next, log, {
        onDelete: (instruction) => deleted.push(instruction.id!),
        onInsert: (_instruction, position) => inserted.push(position),
        onUpdate: () => {},
      });
      const nextIds = new Set(next.instructions.map((i) => i.id).filter(Boolean));
      const oldIds = new Set(old.instructions.map((i) => i.id).filter(Boolean));
      expect(deleted.sort()).toEqual([...oldIds].filter((id) => !nextIds.has(id)).sort());
      const expectedInserts = next.instructions
        .map((instruction, position) => ({ instruction, position }))
        .filter(({ instruction, position }) => !(instruction.id && oldIds.has(instruction.id)) && position >= old.instructions.length)
        .map(({ position }) => position);
      expect(inserted).toEqual(expectedInserts);
    }
  });

  it("an unchanged scene with distinct ids reports nothing", () => {
    const rng = new Rng(0x5a3e);
    const { vm, log } = recordingVm();
    for (let index = 0; index < 500; index++) {
      const same = scene(rng, ids(rng));
      let calls = 0;
      vm.patch(same, structuredClone(same), log, { onDelete: () => calls++, onInsert: () => calls++, onUpdate: () => calls++ });
      expect(calls).toBe(0);
    }
  });

  it("documented quirk: with a REPEATED id, an unchanged scene can report an update", () => {
    // oldById keeps the LAST instruction with each id, so the first of two
    // same-id instructions is compared with the second. Pinned here so a
    // change to this behaviour is a decision, not an accident.
    const { vm, log } = recordingVm();
    const twice = paintScene(1, 1, "#fff", [paintRect(0, 0, 1, 1, { id: "x" }), paintRect(5, 5, 1, 1, { id: "x" })]);
    let updates = 0;
    vm.patch(twice, twice, log, { onUpdate: () => updates++ });
    expect(updates).toBe(1);
  });
});
