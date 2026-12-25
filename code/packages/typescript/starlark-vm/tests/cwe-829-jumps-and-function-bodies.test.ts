/**
 * CWE-829 / CWE-913 (running code from the wrong place): what a function body
 * may be, and where a jump may go.
 *
 * A function body is compiled bytecode. It must be the very object the
 * compiler put in the running code's constant pool, never a value a program
 * built to look like one. A jump must land on an instruction: a compiler bug
 * that leaves a stale target behind must stop the program, not send it to an
 * arbitrary offset.
 *
 * All bytecode here is built by hand.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import type { CodeObject, Instruction, VMValue } from "@coding-adventures/virtual-machine";
import { VMError } from "@coding-adventures/virtual-machine";

import { Op, createStarlarkVM } from "../src/index.js";

const code = (
  instructions: Instruction[],
  constants: unknown[] = [],
  names: string[] = [],
) => ({ instructions, constants, names }) as CodeObject;

const load = (operand: number) => ({ opcode: Op.LOAD_CONST, operand });
const MAKE = { opcode: Op.MAKE_FUNCTION, operand: 0 };
const HALT = { opcode: Op.HALT };

/** A body that returns None. */
const emptyBody = () => code([{ opcode: Op.RETURN }]);

describe("CWE-913: MAKE_FUNCTION takes its body from the constant pool", () => {
  it("CWE-913: a body in the pool is accepted", () => {
    const vm = createStarlarkVM();
    expect(() =>
      vm.execute(code([load(0), MAKE, HALT], [emptyBody()])),
    ).not.toThrow();
  });

  it("CWE-913: code held in a variable is refused", () => {
    const vm = createStarlarkVM();
    vm.injectGlobals({ body: emptyBody() as unknown as VMValue });
    expect(() =>
      vm.execute(
        code([{ opcode: Op.LOAD_NAME, operand: 0 }, MAKE, HALT], [], ["body"]),
      ),
    ).toThrow(VMError);
  });

  it("CWE-913: a dict shaped like code is refused", () => {
    // {"instructions": [], "constants": [], "names": []}, built at run time.
    const key = (operand: number) => [load(operand), { opcode: Op.BUILD_LIST, operand: 0 }];
    const vm = createStarlarkVM();
    expect(() =>
      vm.execute(
        code(
          [...key(0), ...key(1), ...key(2), { opcode: Op.BUILD_DICT, operand: 3 }, MAKE, HALT],
          ["instructions", "constants", "names"],
        ),
      ),
    ).toThrow(VMError);
  });

  for (const body of ["a,b", null, 5, {}, { constants: [], names: [] }]) {
    it(`CWE-20: a pool entry ${JSON.stringify(body)} is not a body`, () => {
      const vm = createStarlarkVM();
      expect(() => vm.execute(code([load(0), MAKE, HALT], [body]))).toThrow(VMError);
    });
  }
});

describe("CWE-129: jump targets are instruction indexes", () => {
  // What must be on the stack so that the opcode reaches its jump, or does not.
  const jumps: [string, number, unknown[]][] = [
    ["JUMP", Op.JUMP, []],
    ["JUMP_IF_FALSE", Op.JUMP_IF_FALSE, [false]],
    ["JUMP_IF_FALSE (not taken)", Op.JUMP_IF_FALSE, [true]],
    ["JUMP_IF_TRUE", Op.JUMP_IF_TRUE, [true]],
    ["JUMP_IF_FALSE_OR_POP", Op.JUMP_IF_FALSE_OR_POP, [false]],
    ["JUMP_IF_TRUE_OR_POP", Op.JUMP_IF_TRUE_OR_POP, [true]],
    ["FOR_ITER", Op.FOR_ITER, [[]]],
  ];
  for (const [label, opcode, stack] of jumps) {
    /** Set up the stack, run the jump with ``operand``, then HALT. */
    const program = (operand: unknown) => {
      const setup: Instruction[] = stack.map((_, i) => load(i));
      if (opcode === Op.FOR_ITER) setup.push({ opcode: Op.GET_ITER });
      return code(
        [...setup, { opcode, operand: operand as number }, HALT],
        stack,
      );
    };
    const last = program(0).instructions.length - 1;

    it(`CWE-129: ${label} accepts a target in range`, () => {
      expect(() => createStarlarkVM().execute(program(last))).not.toThrow();
    });

    // One past the last instruction means "fall off the end": the compiler ends
    // a lambda body that way.
    it(`CWE-129: ${label} accepts the end of the code`, () => {
      expect(() => createStarlarkVM().execute(program(last + 1))).not.toThrow();
    });

    for (const target of [-1, last + 2, 1000, 1.5, NaN, "0", undefined]) {
      it(`CWE-129: ${label} refuses the target ${String(target)}`, () => {
        expect(() => createStarlarkVM().execute(program(target))).toThrow(VMError);
      });
    }
  }
});

describe("CWE-129: a function body may end without RETURN", () => {
  /** Define a one-parameter function from ``body`` and call it with ``arg``. */
  function call(body: CodeObject, arg: unknown) {
    const vm = createStarlarkVM();
    vm.execute(
      code(
        [
          load(0),
          MAKE,
          load(1),
          { opcode: Op.CALL_FUNCTION, operand: 1 },
          { opcode: Op.STORE_NAME, operand: 0 },
          HALT,
        ],
        [body, arg],
        ["out"],
      ),
    );
    return { out: vm.variables["out"], stack: vm.stack };
  }

  /** ``lambda x: x or 2`` as the compiler emits it: the jump goes to the end. */
  const orTwo = (target: number) =>
    code(
      [
        { opcode: Op.LOAD_LOCAL, operand: 0 },
        { opcode: Op.JUMP_IF_TRUE_OR_POP, operand: target },
        load(0),
      ],
      [2],
      ["x"],
    );

  it("CWE-129: x or 2 returns 2 for 0 and x otherwise", () => {
    expect(call(orTwo(3), 0).out).toBe(2);
    expect(call(orTwo(3), 7).out).toBe(7);
    expect(call(orTwo(3), 0).stack).toEqual([]);
  });

  it("CWE-129: a jump to one past the end is refused", () => {
    expect(() => call(orTwo(4), 0)).toThrow(VMError);
  });

  it("CWE-129: a body that leaves nothing returns None", () => {
    const body = code([{ opcode: Op.LOAD_NONE }, { opcode: Op.POP }], [], ["x"]);
    expect(call(body, 1).out).toBe(null);
  });
});
