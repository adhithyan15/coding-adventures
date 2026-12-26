/**
 * Fault and CWE emulation tests for the ports the components take (BR05 §8.1,
 * §10.2): a canvas that is missing or breaks, a pixel ratio that is nonsense,
 * a clock that is wrong. The components render text through React only, so
 * CWE-79 and CWE-1333 do not arise from what they are given.
 */
import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { render, screen, cleanup, fireEvent } from "@testing-library/react";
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

  it("CWE-755: what the surface throws reaches the caller", () => {
    for (const canvas of [
      { context: lost, pixelRatio: () => 1 },
      { context: fakeCanvas().canvas.context, pixelRatio: lost },
      fakeCanvas({ failOn: "fillText" }).canvas,
    ]) {
      expect(() => shown(canvas)).toThrow("surface lost");
      cleanup();
    }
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

  it("CWE-755: what the clock throws reaches the caller", () => {
    expect(() => heading(lost)).toThrow("surface lost");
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

describe("CalendarView week and agenda navigation on an injected clock", () => {
  const heading = () => screen.getByRole("heading", { level: 2 }).textContent;
  const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

  it("moves by the week and returns to the clock's day", () => {
    for (const [granularity, start, back, today] of [
      ["week", "Mar – Apr 2026", "March 2026", "March 2026"],
      ["agenda", "Week of 2026-03-31", "Week of 2026-03-24", "Week of 2026-03-10"],
    ] as const) {
      render(
        <CalendarView items={[]} granularity={granularity} renderItem={() => null} initialDate="2026-03-31"
          now={() => new Date(2026, 2, 10, 12)} />,
      );
      expect(heading()).toBe(start);
      press("Previous week");
      expect(heading()).toBe(back);
      press("Next week");
      expect(heading()).toBe(start);
      press("Go to today");
      expect(heading()).toBe(today);
      cleanup();
    }
  });
});

describe("CalendarView: an invalid date is refused in every view", () => {
  const views = ["month", "week", "agenda", "day"] as const;
  const good = (): Date => new Date(2026, 2, 10, 12);
  const bad = (): Date => new Date(Number.NaN);
  const view = (granularity: (typeof views)[number], now: () => Date, initialDate?: string) => (
    <CalendarView items={[]} granularity={granularity} renderItem={() => null} now={now} initialDate={initialDate} />
  );

  it("CWE-20: an invalid clock is a RangeError, with or without an initial date", () => {
    for (const granularity of views) {
      for (const initialDate of [undefined, "2026-03-31"]) {
        expect(() => render(view(granularity, bad, initialDate))).toThrow("now() is not a valid date");
        cleanup();
      }
    }
  });

  it("CWE-20: an invalid initial date is a RangeError", () => {
    for (const granularity of views) {
      expect(() => render(view(granularity, good, "not-a-date"))).toThrow("initialDate is not a valid date");
      cleanup();
    }
  });

  it("CWE-20: the error is a RangeError", () => {
    expect(() => render(view("agenda", bad))).toThrow(RangeError);
  });

  it("CWE-20: a clock gone invalid is refused on Go to today", () => {
    for (const granularity of views) {
      let time = good();
      render(view(granularity, () => time, "2026-01-15"));
      time = bad();
      expect(() => fireEvent.click(screen.getByRole("button", { name: "Go to today" }))).toThrow(
        "now() is not a valid date",
      );
      cleanup();
    }
  });
});
