import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, createExpect, describe, it } from "@coding-adventures/test-bootstrap";
import * as dom from "@testing-library/jest-dom/matchers";
import { App } from "./App.js";
import { EXAMPLES } from "./examples.js";
import { compileNibToHex, loadHexForSimulation, WebPipelineError } from "./pipeline.js";

const expect = createExpect(dom);

afterEach(cleanup);

describe("Nib web playground", () => {
  it("compiles a valid Nib example and shows HEX output", () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "Compile to Intel 4004" }));

    expect(screen.getByText("Compilation succeeded")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Intel HEX" })).toBeInTheDocument();
    expect(screen.getByLabelText("Intel HEX output")).toHaveTextContent(":");
  });

  it("shows type-checking errors for invalid programs", () => {
    render(<App />);

    fireEvent.change(screen.getByLabelText("Nib Source"), {
      target: {
        value: `fn main() {
    let value: u4 = true;
}`,
      },
    });

    fireEvent.click(screen.getByRole("button", { name: "Compile to Intel 4004" }));

    expect(screen.getByText("Compilation failed")).toBeInTheDocument();
    expect(screen.getByLabelText("Diagnostics panel")).toHaveTextContent("type-check");
  });

  it("runs the compiled program in the simulator", () => {
    render(<App />);

    fireEvent.click(screen.getByRole("button", { name: "Compile to Intel 4004" }));
    fireEvent.click(screen.getByRole("button", { name: "Run to Halt" }));

    expect(screen.getByText("HALTED")).toBeInTheDocument();
    expect(screen.getByLabelText("Execution trace")).toHaveTextContent("BBL");
  });
});

describe("Nib web playground: driving the machine", () => {
  const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
  const trace = () => screen.getByLabelText("Execution trace");
  const compiled = () => {
    render(<App />);
    press("Compile to Intel 4004");
  };

  it("offers no machine controls before a program is compiled", () => {
    render(<App />);
    for (const name of ["Reset Machine", "Step", "Run 25", "Run to Halt"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    expect(screen.getByText("IDLE")).toBeInTheDocument();
  });

  it("steps one instruction at a time", () => {
    compiled();
    expect(trace()).toHaveTextContent("No instructions executed yet.");
    press("Step");
    expect(screen.getByText(/^Stepped /)).toBeInTheDocument();
    expect(trace().querySelectorAll(".trace-row").length).toBe(1);
    press("Step");
    expect(trace().querySelectorAll(".trace-row").length).toBe(2);
  });

  it("resets the machine to the loaded program", () => {
    compiled();
    press("Run to Halt");
    expect(screen.getByRole("button", { name: "Step" })).toBeDisabled();
    press("Reset Machine");
    expect(screen.getByText("Simulator reset and ready to step.")).toBeInTheDocument();
    expect(screen.getByText("READY")).toBeInTheDocument();
    expect(trace()).toHaveTextContent("No instructions executed yet.");
    expect(screen.getByRole("button", { name: "Step" })).toBeEnabled();
  });

  it("pauses a burst run after 25 instructions, then finishes", () => {
    render(<App />);
    fireEvent.change(screen.getByLabelText("Example"), { target: { value: "loop" } });
    press("Compile to Intel 4004");
    press("Run 25");
    expect(screen.getByText("Burst run paused after 25 steps.")).toBeInTheDocument();
    press("Run to Halt");
    expect(screen.getByText(/^Program halted after \d+ steps\.$/)).toBeInTheDocument();
  });

  it("loads the chosen example's source and summary", () => {
    render(<App />);
    for (const example of EXAMPLES) {
      fireEvent.change(screen.getByLabelText("Example"), { target: { value: example.id } });
      expect(screen.getByLabelText("Nib Source")).toHaveValue(example.source);
      expect(screen.getByText(example.summary)).toBeInTheDocument();
      press("Compile to Intel 4004");
      expect(screen.getByText("Compilation succeeded")).toBeInTheDocument();
    }
  });
});

describe("Nib web pipeline", () => {
  const source = EXAMPLES[0]!.source;
  const failure = (run: () => unknown): WebPipelineError => {
    try {
      run();
    } catch (error) {
      if (error instanceof WebPipelineError) return error;
      throw error;
    }
    throw new Error("expected the pipeline to fail");
  };

  it("packages a program that decodes back to the same bytes", () => {
    const result = compileNibToHex(source);
    expect([...loadHexForSimulation(result.hexText)]).toEqual([...result.binary]);
    expect(result.origin).toBe(0);
  });

  it("carries the origin into the HEX records, and keeps the IR when asked", () => {
    const moved = compileNibToHex(source, { origin: 0x100, optimizeIr: false });
    expect(moved.origin).toBe(0x100);
    expect(moved.hexText.slice(3, 7)).toBe("0100");
  });

  it("names the stage that failed", () => {
    expect(failure(() => compileNibToHex("fn")).stage).toBe("parse");
    expect(failure(() => compileNibToHex("fn main() { let x: u4 = true; }")).stage).toBe("type-check");
    expect(failure(() => compileNibToHex(source, { origin: 0x10000 })).stage).toBe("package");
  });
});

/*
 * The app takes no host capability: it reads its textarea and renders text. So
 * there is no port to fault. CWE-1333: `nib-lexer` tokenizes the source with
 * RegExp patterns; they were reviewed as linear, so no ReDoS was found.
 * CWE-835 has no way in: Nib's loops have fixed bounds and a run takes at most its
 * step limit.
 */
describe("Nib web playground: what a user types (BR05 §8.1)", () => {
  const compile = (source: string): HTMLElement => {
    const { container } = render(<App />);
    fireEvent.change(screen.getByLabelText("Nib Source"), { target: { value: source } });
    fireEvent.click(screen.getByRole("button", { name: "Compile to Intel 4004" }));
    return container;
  };

  it("CWE-79: markup in the source is shown as text, never built", () => {
    const hostile = '<img src=x onerror="alert(1)"><script>alert(2)</script>';
    const container = compile(hostile);
    expect(screen.getByText("Compilation failed")).toBeInTheDocument();
    expect(container.querySelector("img, script")).toBeNull();
    expect(screen.getByLabelText("Nib Source")).toHaveValue(hostile);
  });

  it("CWE-20: empty and binary input are diagnosed or compiled, not thrown", () => {
    for (const source of ["", "\u0000\u0001\ud800", "fn main() {"]) {
      compile(source);
      expect(screen.getByRole("button", { name: "Compile to Intel 4004" })).toBeInTheDocument();
      expect(screen.queryByText("Ready to compile")).toBeNull();
      cleanup();
    }
  });

  it("CWE-674: deeply nested input ends in a diagnostic", () => {
    compile(`fn main() { let x: u4 = ${"(".repeat(20_000)}1${")".repeat(20_000)}; }`);
    expect(screen.getByText("Compilation failed")).toBeInTheDocument();
  });

  it("CWE-400: a source far larger than the machine's memory ends in a diagnostic", () => {
    const lets = Array.from({ length: 3000 }, (_, i) => `    let v${i}: u4 = 1;`).join("\n");
    compile(`fn main() {\n${lets}\n}`);
    expect(screen.getByText("Compilation failed")).toBeInTheDocument();
  });
});
