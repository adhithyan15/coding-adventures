/**
 * CWE-1321 (prototype pollution) and CWE-913 (improper control of dynamically
 * managed code resources): a Starlark program is untrusted input.
 *
 * ==========================================================================
 * What this suite emulates
 * ==========================================================================
 *
 * The VM is written in JavaScript, where every ordinary object inherits from
 * ``Object.prototype``. A lookup written as ``name in store`` or
 * ``store[name]`` therefore finds things the program never defined:
 * ``constructor`` is the host's ``Object`` function, ``__proto__`` is the
 * host's ``Object.prototype`` itself. From there a program can pollute every
 * object in the host process.
 *
 * Each test below assembles the bytecode a hostile program compiles to and
 * shows that the VM treats these names as ordinary, unrelated Starlark names.
 * Nothing is spied on or patched: the only host state read is the list of
 * property names on ``Object.prototype``, to prove it did not change.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { assertProperty, Gen } from "@coding-adventures/pbt";
import type { CodeObject, Instruction, VMValue } from "@coding-adventures/virtual-machine";
import { UndefinedNameError, VMError, VMTypeError } from "@coding-adventures/virtual-machine";

import { Op, createStarlarkVM, isTruthy } from "../src/index.js";

// =========================================================================
// A tiny assembler: expressions compile to lists of instructions.
// =========================================================================

/** Collects the constant and name pools while a program is assembled. */
class Asm {
  readonly instructions: Instruction[] = [];
  readonly constants: unknown[] = [];
  readonly names: string[] = [];

  private nameIndex(name: string): number {
    const found = this.names.indexOf(name);
    return found >= 0 ? found : this.names.push(name) - 1;
  }

  op(opcode: number, operand?: number): this {
    this.instructions.push(
      operand === undefined ? { opcode } : { opcode, operand },
    );
    return this;
  }

  const(value: unknown): this {
    return this.op(Op.LOAD_CONST, this.constants.push(value) - 1);
  }

  load(name: string): this {
    return this.op(Op.LOAD_NAME, this.nameIndex(name));
  }

  store(name: string): this {
    return this.op(Op.STORE_NAME, this.nameIndex(name));
  }

  attr(name: string): this {
    return this.op(Op.LOAD_ATTR, this.nameIndex(name));
  }

  importFrom(name: string): this {
    return this.op(Op.IMPORT_FROM, this.nameIndex(name));
  }

  /** ``{k1: v1, ...}`` from constant keys and values. */
  dict(entries: [unknown, unknown][]): this {
    for (const [key, value] of entries) this.const(key).const(value);
    return this.op(Op.BUILD_DICT, entries.length);
  }

  code(): CodeObject {
    return {
      instructions: [...this.instructions, { opcode: Op.HALT }],
      constants: this.constants,
      names: this.names,
    } as CodeObject;
  }
}

/** Assemble and run a program; return the finished VM. */
function run(build: (a: Asm) => void) {
  const a = new Asm();
  build(a);
  const vm = createStarlarkVM();
  vm.execute(a.code());
  return vm;
}

/** Names that exist on host objects and must mean nothing to Starlark. */
const HOSTILE = [
  "__proto__",
  "constructor",
  "prototype",
  "hasOwnProperty",
  "toString",
  "valueOf",
  "isPrototypeOf",
  "propertyIsEnumerable",
  "toLocaleString",
  "__defineGetter__",
  "__lookupGetter__",
];

/** The host state a successful attack would change. */
function hostPrototypeNames(): string[] {
  return [
    ...Object.getOwnPropertyNames(Object.prototype),
    ...Object.getOwnPropertyNames(Array.prototype),
  ];
}

const own = (obj: unknown, key: string): boolean =>
  Object.prototype.hasOwnProperty.call(obj, key);

// =========================================================================
// Variables, globals and builtins
// =========================================================================

describe("CWE-1321: variable names resolve only to own entries", () => {
  for (const name of HOSTILE) {
    it(`CWE-913: undefined variable ${name} is not a host value`, () => {
      expect(() => run((a) => a.load(name))).toThrow(UndefinedNameError);
    });

    it(`CWE-1321: ${name} is an ordinary variable name`, () => {
      const vm = run((a) => a.const(7).store(name).load(name).store("copy"));
      expect(own(vm.variables, name)).toBe(true);
      expect(vm.variables["copy"]).toBe(7);
      expect(Object.getPrototypeOf(vm.variables)).toBe(Object.prototype);
    });
  }

  it("CWE-1321: assigning a dict to __proto__ does not re-parent the scope", () => {
    const vm = run((a) => a.dict([["smuggled", 1]]).store("__proto__"));
    expect(Object.getPrototypeOf(vm.variables)).toBe(Object.prototype);
    expect(() => run((a) => a.dict([["x", 1]]).store("__proto__").load("x"))).toThrow(
      UndefinedNameError,
    );
  });
});

// =========================================================================
// Attributes and method tables
// =========================================================================

describe("CWE-913: attribute access finds only Starlark methods", () => {
  const receivers: [string, (a: Asm) => void][] = [
    ["string", (a) => a.const("")],
    ["list", (a) => a.op(Op.BUILD_LIST, 0)],
    ["dict", (a) => a.dict([])],
  ];
  for (const [kind, push] of receivers) {
    for (const name of HOSTILE) {
      it(`CWE-913: ${kind}.${name} does not exist`, () => {
        expect(() => run((a) => (push(a), a.attr(name)))).toThrow(VMError);
      });
    }
  }
});

// =========================================================================
// Dicts
// =========================================================================

describe("CWE-1321: dict keys are data, never host properties", () => {
  for (const name of HOSTILE) {
    it(`CWE-913: {}[${name}] is a missing key`, () => {
      expect(() => run((a) => a.dict([]).const(name).op(Op.LOAD_SUBSCRIPT))).toThrow(
        VMError,
      );
    });

    it(`CWE-913: ${name} in {} is False and get/pop return the default`, () => {
      const vm = run((a) => {
        a.const(name).dict([]).op(Op.CMP_IN).store("has");
        a.dict([]).attr("get").const(name).const("dflt")
          .op(Op.CALL_FUNCTION, 2).store("got");
        a.dict([]).attr("pop").const(name).const("dflt")
          .op(Op.CALL_FUNCTION, 2).store("popped");
      });
      expect(vm.variables["has"]).toBe(false);
      expect(vm.variables["got"]).toBe("dflt");
      expect(vm.variables["popped"]).toBe("dflt");
    });

    it(`CWE-1321: ${name} is an ordinary key in every write path`, () => {
      const vm = run((a) => {
        // Literal, subscript assignment, comprehension, setdefault, dict().
        a.dict([[name, 1]]).store("literal");
        a.dict([]).store("assigned");
        a.load("assigned").const(name).const(2).op(Op.STORE_SUBSCRIPT);
        a.dict([]).const(name).const(3).op(Op.DICT_SET).store("comp");
        a.dict([]).store("dflt");
        a.load("dflt").attr("setdefault").const(name).const(4)
          .op(Op.CALL_FUNCTION, 2).op(Op.POP);
        a.load("dict").const(name).const(5).op(Op.BUILD_TUPLE, 2)
          .op(Op.BUILD_LIST, 1).op(Op.CALL_FUNCTION, 1).store("built");
      });
      const expected = { literal: 1, assigned: 2, comp: 3, dflt: 4, built: 5 };
      for (const [variable, value] of Object.entries(expected)) {
        const dict = vm.variables[variable] as unknown as Record<string, unknown>;
        expect(own(dict, name)).toBe(true);
        expect(Object.getOwnPropertyDescriptor(dict, name)?.value).toBe(value);
        expect(Object.getPrototypeOf(dict)).toBe(Object.prototype);
      }
    });
  }

  it("CWE-1321: d[__proto__].update cannot pollute Object.prototype", () => {
    const before = hostPrototypeNames();
    expect(() =>
      run((a) => {
        a.dict([]).const("__proto__").op(Op.LOAD_SUBSCRIPT).store("p");
        a.load("p").attr("update").dict([["polluted_by_update", 1]])
          .op(Op.CALL_FUNCTION, 1);
      }),
    ).toThrow(VMError);
    expect(() =>
      run((a) => {
        a.dict([]).attr("__proto__").store("p");
        a.load("p").attr("update").dict([["polluted_by_attr", 1]])
          .op(Op.CALL_FUNCTION, 1);
      }),
    ).toThrow(VMError);
    expect(hostPrototypeNames()).toEqual(before);
  });

  it("CWE-1321: update() copies __proto__ as data, not as the prototype", () => {
    const vm = run((a) => {
      a.dict([["__proto__", 9]]).store("source");
      a.dict([]).store("target");
      a.load("target").attr("update").load("source").op(Op.CALL_FUNCTION, 1).op(Op.POP);
      a.load("dict").load("source").op(Op.CALL_FUNCTION, 1).store("copy");
    });
    for (const variable of ["target", "copy"]) {
      const dict = vm.variables[variable] as unknown as object;
      expect(Object.getOwnPropertyDescriptor(dict, "__proto__")?.value).toBe(9);
      expect(Object.getPrototypeOf(dict)).toBe(Object.prototype);
    }
  });

  it("CWE-20: update() refuses a value that is not a dict", () => {
    expect(() =>
      run((a) => a.dict([]).attr("update").const("ab").op(Op.CALL_FUNCTION, 1)),
    ).toThrow(VMTypeError);
  });

  it("CWE-913: equality does not read missing keys from the prototype", () => {
    const vm = run((a) =>
      a.dict([["__proto__", 1]]).dict([["a", 1]]).op(Op.CMP_EQ).store("eq"),
    );
    expect(vm.variables["eq"]).toBe(false);
  });

  it("CWE-913: an empty dict stays falsy whatever its keys are called", () => {
    expect(isTruthy({} as unknown as VMValue)).toBe(false);
    const vm = run((a) => a.dict([["constructor", 1]]).store("d"));
    expect(isTruthy(vm.variables["d"])).toBe(true);
  });

  it("CWE-20: a dict cannot be used as a dict key", () => {
    expect(() => run((a) => a.dict([]).dict([]).op(Op.CMP_IN))).not.toThrow(TypeError);
    expect(() => run((a) => a.dict([]).dict([]).op(Op.CMP_IN))).toThrow(VMTypeError);
  });
});

// =========================================================================
// Sequences: an index is a number, never a property name
// =========================================================================

describe("CWE-1321: sequence indexes are integers", () => {
  const sequences: [string, (a: Asm) => void][] = [
    ["list", (a) => a.op(Op.BUILD_LIST, 0)],
    ["string", (a) => a.const("")],
  ];
  for (const [kind, push] of sequences) {
    for (const key of ["constructor", "__proto__", "length", 0.5, null]) {
      it(`CWE-913: ${kind}[${String(key)}] is a type error`, () => {
        expect(() =>
          run((a) => (push(a), a.const(key).op(Op.LOAD_SUBSCRIPT))),
        ).toThrow(VMTypeError);
      });
    }
  }

  it("CWE-1321: list[__proto__] = v does not replace the list's prototype", () => {
    expect(() =>
      run((a) =>
        a.op(Op.BUILD_LIST, 0).const("__proto__").dict([]).op(Op.STORE_SUBSCRIPT),
      ),
    ).toThrow(VMTypeError);
  });

  it("CWE-20: assigning outside a list is an error", () => {
    for (const index of [0, -1]) {
      expect(() =>
        run((a) => a.op(Op.BUILD_LIST, 0).const(index).const(1).op(Op.STORE_SUBSCRIPT)),
      ).toThrow(VMError);
    }
  });

  it("CWE-20: slice bounds are integers or None", () => {
    expect(() =>
      run((a) => a.const("abc").const("constructor").op(Op.LOAD_SLICE, 0x01)),
    ).toThrow(VMTypeError);
    const vm = run((a) => a.const("abc").const(null).op(Op.LOAD_SLICE, 0x01).store("s"));
    expect(vm.variables["s"]).toBe("abc");
  });
});

// =========================================================================
// Values that are not dicts are opaque
// =========================================================================

describe("CWE-913: built-ins, functions and host objects are opaque", () => {
  class HostThing {
    secret = "s3cret";
  }
  const hostFunction = () => "host";

  const opaque: [string, (a: Asm) => void][] = [
    ["a builtin", (a) => a.load("len")],
    ["a bound method", (a) => a.const("x").attr("upper")],
    ["a user function", (a) => a.const({ instructions: [], constants: [], names: [] }).op(Op.MAKE_FUNCTION, 0)],
    ["a host class instance", (a) => a.const(new HostThing())],
    ["a raw host function", (a) => a.const(hostFunction)],
  ];

  for (const [kind, push] of opaque) {
    for (const key of ["implementation", "name", "code", "secret", "constructor"]) {
      it(`CWE-913: ${kind} has no [${key}]`, () => {
        expect(() => run((a) => (push(a), a.const(key).op(Op.LOAD_SUBSCRIPT)))).toThrow(
          VMError,
        );
      });
    }

    it(`CWE-913: ${kind} cannot be written, iterated or measured`, () => {
      expect(() =>
        run((a) => (push(a), a.const("implementation").const(1).op(Op.STORE_SUBSCRIPT))),
      ).toThrow(VMError);
      expect(() => run((a) => (push(a), a.op(Op.GET_ITER)))).toThrow(VMTypeError);
      expect(() => run((a) => (a.load("len"), push(a), a.op(Op.CALL_FUNCTION, 1)))).toThrow(
        VMTypeError,
      );
      expect(() => run((a) => (push(a), a.attr("keys")))).toThrow(VMError);
    });

    it(`CWE-913: getattr and hasattr see nothing inside ${kind}`, () => {
      const vm = run((a) => {
        a.load("hasattr");
        push(a);
        a.const("implementation").op(Op.CALL_FUNCTION, 2).store("has");
        a.load("getattr");
        push(a);
        a.const("constructor").const("dflt").op(Op.CALL_FUNCTION, 3).store("got");
      });
      expect(vm.variables["has"]).toBe(false);
      expect(vm.variables["got"]).toBe("dflt");
    });
  }

  it("CWE-200: a host object's fields are not printed", () => {
    const vm = run((a) => {
      a.const(new HostThing()).op(Op.PRINT);
      a.load("repr").const(new HostThing()).op(Op.CALL_FUNCTION, 1).store("r");
      a.load("type").load("len").op(Op.CALL_FUNCTION, 1).store("t");
      a.const(hostFunction).op(Op.PRINT);
    });
    expect(vm.output).toEqual(["<host object>", "<host function>"]);
    expect(vm.variables["r"]).toBe("<host object>");
    expect(vm.variables["t"]).toBe("builtin_function_or_method");
  });

  it("CWE-674: a list that contains itself converts to text", () => {
    const vm = run((a) => {
      a.op(Op.BUILD_LIST, 0).store("l");
      a.load("l").attr("append").load("l").op(Op.CALL_FUNCTION, 1).op(Op.POP);
      a.const("%s").load("l").op(Op.BUILD_LIST, 1).op(Op.MOD).store("m");
    });
    expect(vm.variables["m"]).toBe("[...]");
  });

  it("CWE-20: tuples are hashable, functions are not", () => {
    const vm = run((a) => {
      a.dict([]).store("d");
      a.load("d").const([1, "a"]).const(2).op(Op.STORE_SUBSCRIPT);
      a.load("d").const([1, "a"]).op(Op.LOAD_SUBSCRIPT).store("got");
    });
    expect(vm.variables["got"]).toBe(2);
    expect(() =>
      run((a) => a.const(hostFunction).dict([]).op(Op.CMP_IN)),
    ).toThrow(VMTypeError);
  });

  it("CWE-835: count() of a non-string terminates", () => {
    const vm = run((a) =>
      a.const("a5b5").attr("count").const(5).op(Op.CALL_FUNCTION, 1).store("n"),
    );
    expect(vm.variables["n"]).toBe(2);
  });

  it("CWE-913: ordering comparisons never call a program value as a hook", () => {
    const vm = run((a) => {
      a.dict([["toString", 1], ["valueOf", 2]]).store("d");
      for (const [name, opcode] of [
        ["lt", Op.CMP_LT],
        ["gt", Op.CMP_GT],
        ["le", Op.CMP_LE],
        ["ge", Op.CMP_GE],
      ] as const) {
        a.load("d").load("d").op(opcode).store(name);
      }
    });
    const results = ["lt", "gt", "le", "ge"].map((n) => vm.variables[n]);
    expect(results).toEqual([false, false, true, true]);
  });

  it("CWE-913: a dict with an 'implementation' key is not callable", () => {
    expect(() =>
      run((a) => a.dict([["implementation", "x"]]).op(Op.CALL_FUNCTION, 0)),
    ).toThrow(VMTypeError);
    expect(() =>
      run((a) =>
        a.dict([["implementation", "x"]]).const([]).op(Op.CALL_FUNCTION_KW, 0),
      ),
    ).toThrow(VMTypeError);
  });

  it("CWE-200: text of a built-in does not disclose host source", () => {
    const vm = run((a) => {
      a.load("str").load("len").op(Op.CALL_FUNCTION, 1).store("s");
      a.load("repr").load("len").op(Op.CALL_FUNCTION, 1).store("r");
      a.load("len").op(Op.PRINT);
      a.load("print").load("len").op(Op.CALL_FUNCTION, 1).op(Op.POP);
      a.const("%s").load("len").op(Op.MOD).store("m");
      a.load("repr").load("len").op(Op.BUILD_LIST, 1).op(Op.CALL_FUNCTION, 1).store("l");
    });
    const texts = [vm.variables["s"], vm.variables["r"], vm.variables["m"], vm.variables["l"], ...vm.output];
    for (const text of texts) {
      expect(String(text)).not.toContain("=>");
      expect(String(text)).not.toContain("function builtin");
      expect(String(text)).not.toContain("implementation");
    }
  });

  it("CWE-913: text conversion never calls a program value as a hook", () => {
    const vm = run((a) => {
      a.dict([["toString", 1], ["valueOf", 2]]).store("d");
      a.load("str").load("d").op(Op.CALL_FUNCTION, 1).store("s");
      a.const("%s").load("d").op(Op.MOD).store("m");
      a.const("{}").attr("format").load("d").op(Op.CALL_FUNCTION, 1).store("f");
      a.const(",").attr("join").load("d").op(Op.BUILD_LIST, 1)
        .op(Op.CALL_FUNCTION, 1).store("j");
      a.load("print").load("d").op(Op.CALL_FUNCTION, 1).op(Op.POP);
    });
    for (const variable of ["s", "m", "f", "j"]) {
      expect(vm.variables[variable]).toBe('{"toString": 1, "valueOf": 2}');
    }
    expect(vm.output).toEqual(['{"toString": 1, "valueOf": 2}']);
  });
});

// =========================================================================
// Keyword arguments and load()
// =========================================================================

describe("CWE-1321: keyword names and load() symbols", () => {
  for (const name of HOSTILE) {
    it(`CWE-1321: f(${name}=1) is an unexpected keyword argument`, () => {
      expect(() =>
        run((a) => {
          a.const({ instructions: [], constants: [], names: ["x"] });
          a.const(["x"]);
          a.op(Op.MAKE_FUNCTION, 0x08);
          a.const(1).const([name]).op(Op.CALL_FUNCTION_KW, 1);
        }),
      ).toThrow(`unexpected keyword argument '${name}'`);
    });

    it(`CWE-913: load(..., "${name}") finds no such symbol`, () => {
      expect(() =>
        run((a) => a.op(Op.LOAD_MODULE, 0).importFrom(name)),
      ).toThrow(VMError);
      expect(() => run((a) => a.dict([]).importFrom(name))).toThrow(VMError);
    });
  }
});

// =========================================================================
// Generated identifiers (property-based)
// =========================================================================

describe("CWE-913: random identifiers never resolve to host values", () => {
  const ALPHABET = "_abcdefghijklmnopqrstuvwxyzOPT";
  const identifier = Gen.oneOf(
    // Real host property names, so the interesting cases are frequent.
    ...[
      ...Object.getOwnPropertyNames(Object.prototype),
      ...Object.getOwnPropertyNames(Array.prototype),
      ...Object.getOwnPropertyNames(String.prototype),
      ...Object.getOwnPropertyNames(Function.prototype),
    ].map((name) => Gen.constant(name)),
    Gen.list(1, 8, Gen.integer(0, ALPHABET.length - 1)).map((indexes) =>
      indexes.map((i) => ALPHABET[Number(i)]).join(""),
    ),
  );

  /** The value the program leaves in ``out``, or ``undefined`` if refused. */
  function attempt(build: (a: Asm) => void): unknown {
    try {
      return run((a) => (build(a), a.store("out"))).variables["out"];
    } catch (error) {
      if (error instanceof VMError || error instanceof UndefinedNameError) return undefined;
      throw error;
    }
  }

  it("CWE-913: lookups yield nothing, or a value Starlark defines", () => {
    const before = hostPrototypeNames();
    const builtins = new Set([
      "type", "bool", "int", "float", "str", "len", "list", "dict", "tuple",
      "range", "sorted", "reversed", "enumerate", "zip", "min", "max", "abs",
      "all", "any", "repr", "hasattr", "getattr", "print",
    ]);
    assertProperty(
      identifier,
      (name) => {
        if (!builtins.has(name)) {
          expect(attempt((a) => a.load(name))).toBe(undefined);
        }
        expect(attempt((a) => a.dict([]).const(name).op(Op.LOAD_SUBSCRIPT))).toBe(undefined);
        expect(attempt((a) => a.op(Op.BUILD_LIST, 0).const(name).op(Op.LOAD_SUBSCRIPT))).toBe(undefined);
        expect(attempt((a) => a.load("len").const(name).op(Op.LOAD_SUBSCRIPT))).toBe(undefined);
        // A method may exist under this name; if so it is a Starlark record.
        for (const push of [(a: Asm) => a.const("s"), (a: Asm) => a.op(Op.BUILD_LIST, 0), (a: Asm) => a.dict([])]) {
          const method = attempt((a) => (push(a), a.attr(name)));
          if (method !== undefined) {
            expect(own(method, "name")).toBe(true);
            expect((method as { name: string }).name).toBe(name);
          }
        }
        attempt((a) => {
          a.dict([]).store("d");
          a.load("d").const(name).const(1).op(Op.STORE_SUBSCRIPT);
          a.const(2).store(name);
          a.load("d");
        });
      },
      { numTests: 500, seed: 1321n },
    );
    expect(hostPrototypeNames()).toEqual(before);
  });
});
