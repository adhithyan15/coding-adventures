import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, createExpect, describe, it } from "@coding-adventures/test-bootstrap";
import * as dom from "@testing-library/jest-dom/matchers";
import { App } from "./App.js";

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
