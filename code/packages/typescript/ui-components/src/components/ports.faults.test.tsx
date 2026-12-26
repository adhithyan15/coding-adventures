/**
 * Fault and CWE emulation tests for the ports the components take (BR05 §8.1,
 * §10.2): a canvas that is missing or breaks, a pixel ratio that is nonsense,
 * a clock that is wrong. The components render text through React only, so
 * CWE-79 and CWE-1333 do not arise from what they are given.
 */
import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { render, screen, cleanup } from "@testing-library/react";
import { CanvasTable } from "./CanvasTable.js";
import { Table } from "./Table.js";
import { CalendarView } from "./CalendarView.js";
import { fakeCanvas, fakeDragTarget } from "../testing/fakes.js";
import type { CanvasSurface } from "../ports.js";

afterEach(cleanup);

const columns = [{ id: "name", header: "Name", accessor: "name" as const, width: 100 }];
const data = [{ name: "<img src=x onerror=alert(1)>" }];
const lost = (): never => {
  throw new Error("surface lost");
};

function shown(canvas: CanvasSurface): HTMLCanvasElement {
  const { container } = render(
    <CanvasTable host={{ dragTarget: fakeDragTarget(), canvas }} columns={columns} data={data} />,
  );
  // Whatever the surface did, the grid that assistive technology reads is there.
  expect(screen.getByRole("grid")).toBeTruthy();
  expect(container.querySelector("img")).toBeNull();
  return container.querySelector("canvas")!;
}

describe("canvas surface faults", () => {
  it("CWE-476: no context draws nothing", () => {
    shown({ context: () => null, pixelRatio: () => 1 });
  });

  it("CWE-755: a surface that throws leaves the grid", () => {
    shown({ context: lost, pixelRatio: () => 1 });
    cleanup();
    shown({ context: fakeCanvas().canvas.context, pixelRatio: lost });
  });

  it("CWE-755: a drawing call that throws part way leaves the grid", () => {
    const host = fakeCanvas({ failOn: "fillText" });
    shown(host.canvas);
    expect(host.calls.some(([name]) => name === "fillText")).toBe(false);
    expect(host.calls.length > 0).toBe(true);
  });

  it("CWE-20, CWE-1284: a pixel ratio of 0, NaN or a billion keeps the canvas bounded", () => {
    for (const [ratio, scale] of [[0, 1], [Number.NaN, 1], [1e9, 4], [2, 2]] as const) {
      const host = fakeCanvas({ ratio });
      const canvas = shown(host.canvas);
      expect(canvas.width).toBe(parseFloat(canvas.style.width) * scale);
      expect(host.calls.find(([name]) => name === "setTransform")![1]).toEqual([scale, 0, 0, scale, 0, 0]);
      cleanup();
    }
  });

  it("Table passes the surface to the canvas renderer", () => {
    const host = fakeCanvas();
    render(<Table renderer="canvas" host={host} columns={columns} data={data} />);
    expect(host.calls.some(([name]) => name === "fillText")).toBe(true);
  });
});

describe("clock faults: CalendarView", () => {
  const heading = (now: () => Date): string | null => {
    render(<CalendarView items={[]} granularity="month" renderItem={() => null} now={now} />);
    const text = screen.getByRole("heading", { level: 2 }).textContent;
    cleanup();
    return text;
  };

  it("CWE-20, CWE-755: an invalid or throwing clock shows the epoch, not NaN", () => {
    const epoch = heading(() => new Date(0));
    expect(heading(() => new Date(Number.NaN))).toBe(epoch);
    expect(heading(lost)).toBe(epoch);
  });

  it("CWE-682: a clock that jumps does not move the month being read", () => {
    let time = new Date(2026, 2, 15);
    const now = (): Date => time;
    const ui = () => <CalendarView items={[]} granularity="month" renderItem={() => null} now={now} />;
    const { rerender } = render(ui());
    time = new Date(1999, 0, 1);
    rerender(ui());
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("March 2026");
  });
});
