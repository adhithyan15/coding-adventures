/**
 * Fault and CWE emulation tests for the ports the components take (BR05 §8.1,
 * §10.2): a canvas that is missing or breaks, a pixel ratio that is nonsense,
 * a clock that is wrong. The components render text through React only, so
 * CWE-79 and CWE-1333 do not arise from what they are given.
 */
import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import { render, screen, cleanup, fireEvent, act } from "@testing-library/react";
import { CanvasTable } from "./CanvasTable.js";
import { DataTable } from "./DataTable.js";
import { Table } from "./Table.js";
import { CalendarView } from "./CalendarView.js";
import { fakeCanvas, fakeDragTarget, fakeResize, fakeStyle, fakeTableHost } from "../testing/fakes.js";
import {
  backingRatio,
  initialCanvasWidth,
  MAX_BACKING_SIDE,
  MAX_CANVAS_WIDTH,
  MAX_STYLE_VALUE_LENGTH,
  safeCanvasWidth,
  safeStyleValue,
  type CanvasSurface,
  type ComputedStyle,
  type ObserveResize,
} from "../ports.js";

afterEach(cleanup);

const columns = [{ id: "name", header: "Name", accessor: "name" as const, width: 100 }];
const data = [{ name: "<img src=x onerror=alert(1)>" }];
const lost = (): never => {
  throw new Error("surface lost");
};

function shown(canvas: CanvasSurface): HTMLCanvasElement {
  const { container } = render(
    <CanvasTable host={{ ...fakeCanvas(), canvas }} columns={columns} data={data} />,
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

const resizableProps = { columns, data, resizable: true } as const;

/** Every colour and font the surface was given. */
function painted(style: Record<string, unknown>): { fills: unknown[]; fonts: unknown[]; numbers: number[] } {
  const host = fakeCanvas({ style });
  const context = host.canvas.context(document.createElement("canvas")) as unknown as Record<string, unknown>;
  const fills: unknown[] = [];
  const fonts: unknown[] = [];
  const recorded = new Proxy(context, {
    set: (kept, name: string, value) => {
      if (name === "fillStyle") fills.push(value);
      if (name === "font") fonts.push(value);
      kept[name] = value;
      return true;
    },
  });
  const canvas = { context: () => recorded as unknown as CanvasRenderingContext2D, pixelRatio: () => 1 };
  render(<CanvasTable host={{ ...host, canvas }} columns={columns} data={data} />);
  const numbers = host.calls
    .filter(([name]) => name !== "fillText")
    .flatMap(([, args]) => args.filter((arg): arg is number => typeof arg === "number"));
  cleanup();
  return { fills, fonts, numbers };
}

describe("computedStyle faults", () => {
  it("CWE-755: a read that throws reaches the caller", () => {
    const broken: ComputedStyle = lost;
    const unreadable: ComputedStyle = () => ({ getPropertyValue: lost });
    for (const computedStyle of [broken, unreadable]) {
      for (const table of [
        <DataTable key="d" host={{ ...fakeTableHost(), computedStyle }} columns={columns} data={data} />,
        <CanvasTable key="c" host={{ ...fakeCanvas(), computedStyle }} columns={columns} data={data} />,
      ]) {
        expect(() => render(table)).toThrow("surface lost");
        cleanup();
      }
    }
  });

  it("CWE-20: an empty value is the default theme", () => {
    const { fills, fonts } = painted({});
    expect(fills).toContain("#16213e");
    expect(fills).toContain("#e0e0e0");
    expect(String(fonts[0])).toContain("system-ui");
  });

  it("uses what the theme says", () => {
    const { fills, fonts } = painted({ "--panel-bg": " #000000 ", "--sans": "serif" });
    expect(fills).toContain("#000000");
    expect(String(fonts[0])).toContain("serif");
  });

  it("CWE-20, CWE-1284: a huge value or one that is no string is not used", () => {
    const huge = "x".repeat(MAX_STYLE_VALUE_LENGTH + 1);
    const { fills, fonts } = painted({ "--panel-bg": huge, "--sans": huge, "--body-text": Number.NaN });
    expect(fills).toContain("#16213e");
    expect(fills).toContain("#e0e0e0");
    expect(String(fonts[0]).length < MAX_STYLE_VALUE_LENGTH).toBe(true);
    expect([safeStyleValue(" ", "d"), safeStyleValue("y".repeat(MAX_STYLE_VALUE_LENGTH), "d").length]).toEqual([
      "d",
      MAX_STYLE_VALUE_LENGTH,
    ]);
  });

  it("CWE-20, CWE-74: calc() garbage, NaN and injected CSS do not reach the geometry or break the font", () => {
    const garbage = "calc(NaN * 1e999px); } body { x: url(javascript:alert(1)) @99:900:italic";
    const { fonts, numbers } = painted({ "--panel-bg": "NaN", "--sans": garbage, direction: garbage });
    expect(numbers.every(Number.isFinite)).toBe(true);
    expect(fonts.length > 0).toBe(true);
    expect(fonts.some((font) => /[;{}]/.test(String(font)))).toBe(false);
  });

  it("only rtl turns the columns round", () => {
    for (const [direction, width] of [["rtl", "90"], ["ltr", "110"], ["RTL; x", "110"]] as const) {
      render(<DataTable host={fakeTableHost({ direction })} {...resizableProps} />);
      fireEvent.keyDown(screen.getByRole("separator"), { key: "ArrowRight" });
      expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe(width);
      cleanup();
    }
  });

  it("CWE-835: a host rebuilt on every render does not read for ever", () => {
    let reads = 0;
    const style = fakeStyle({ "--panel-bg": "red" });
    const ui = () => (
      <CanvasTable host={{ ...fakeCanvas(), computedStyle: (el) => (reads++, style(el)) }} columns={columns} data={data} />
    );
    const { rerender } = render(ui());
    rerender(ui());
    expect(reads).toBe(2);
  });
});

describe("observeResize faults", () => {
  const widthAfter = (width: number): number => {
    const observeResize = fakeResize();
    const host = { ...fakeCanvas(), observeResize };
    const { container, rerender } = render(<CanvasTable host={host} columns={[{ id: "n", header: "N", accessor: "name" }]} data={data} />);
    act(() => observeResize.report(width));
    rerender(<CanvasTable host={host} columns={[{ id: "n", header: "N", accessor: "name" }]} data={[...data, ...data]} />);
    const drawn = parseFloat(container.querySelector("canvas")!.style.width);
    cleanup();
    return drawn;
  };

  it("CWE-20, CWE-1284: a width that is negative, NaN or infinite is ignored, a huge one capped", () => {
    expect([640, -5, Number.NaN, Infinity, 1e12].map(widthAfter)).toEqual([640, 800, 800, 800, MAX_CANVAS_WIDTH]);
    expect([safeCanvasWidth(0, 7), safeCanvasWidth(-1, 7)]).toEqual([0, 7]);
  });

  const draws = (host: ReturnType<typeof fakeCanvas>): number =>
    host.calls.filter(([name]) => name === "setTransform").length;
  const flexible = [{ id: "n", header: "N", accessor: "name" as const }];

  it("one resize redraws once, at the new width, when the frame runs", () => {
    const host = fakeCanvas();
    const { container } = render(<CanvasTable host={host} columns={flexible} data={data} />);
    const before = draws(host);
    act(() => host.observeResize.report(640));
    expect([draws(host) - before, host.frames.pending()]).toEqual([0, 1]);
    act(() => host.frames.step(16));
    expect([draws(host) - before, host.frames.pending()]).toEqual([1, 0]);
    expect(container.querySelector("canvas")!.style.width).toBe("640px");
  });

  it("CWE-400: a storm of 100,000 reports in one frame redraws once, clamped", () => {
    const host = fakeCanvas();
    const { container } = render(<CanvasTable host={host} columns={flexible} data={data} />);
    const before = draws(host);
    act(() => {
      for (let width = 0; width < 100_000; width++) host.observeResize.report(width);
    });
    expect(host.frames.pending()).toBe(1);
    act(() => host.frames.step(16));
    expect(draws(host) - before).toBe(1);
    expect(container.querySelector("canvas")!.style.width).toBe(`${MAX_CANVAS_WIDTH}px`);
    act(() => host.observeResize.report(500));
    act(() => host.frames.step(16));
    expect(draws(host) - before).toBe(2);
  });

  it("CWE-20: a report that changes nothing, or is not a width, asks for no frame", () => {
    const host = fakeCanvas();
    render(<CanvasTable host={host} columns={flexible} data={data} />);
    act(() => {
      for (const width of [800, -1, Number.NaN, Infinity]) host.observeResize.report(width);
    });
    expect(host.frames.pending()).toBe(0);
  });

  it("CWE-404, CWE-672: unmounting withdraws the frame, and one that runs anyway does nothing", () => {
    for (const honoured of [true, false]) {
      const host = fakeCanvas();
      const frames = honoured ? host.frames : { ...host.frames, cancel: () => {} };
      const { unmount } = render(<CanvasTable host={{ ...host, frames }} columns={flexible} data={data} />);
      act(() => host.observeResize.report(640));
      const before = draws(host);
      unmount();
      expect(host.frames.pending()).toBe(honoured ? 0 : 1);
      act(() => host.frames.step(16));
      expect(draws(host)).toBe(before);
    }
  });

  it("CWE-755: a frame that cannot be had is reported, and the next resize asks again", () => {
    const host = fakeCanvas();
    let requests = 0;
    const request = (callback: (time: number) => void): number => (++requests === 1 ? lost() : host.frames.request(callback));
    render(<CanvasTable host={{ ...host, frames: { ...host.frames, request } }} columns={flexible} data={data} />);
    expect(() => host.observeResize.report(640)).toThrow("surface lost");
    act(() => host.observeResize.report(500));
    expect(host.frames.pending()).toBe(1);
  });

  it("CWE-404, CWE-672: one subscription, stopped once, and a late report or second stop is harmless", () => {
    const observeResize = fakeResize();
    const stops: (() => void)[] = [];
    const reports: ((width: number) => void)[] = [];
    const recording: ObserveResize = (element, onWidth) => {
      reports.push(onWidth);
      const stop = observeResize(element, onWidth);
      stops.push(stop);
      return stop;
    };
    const host = () => ({ ...fakeCanvas(), observeResize: recording });
    // The component takes the frame port of the host it was mounted with.
    const first = host();
    const { rerender, unmount } = render(<CanvasTable host={first} columns={columns} data={data} />);
    rerender(<CanvasTable host={host()} columns={columns} data={data} />);
    expect([stops.length, observeResize.listening()]).toEqual([1, 1]);
    unmount();
    expect([observeResize.stopped(), observeResize.listening()]).toEqual([1, 0]);
    stops[0]!();
    reports[0]!(10);
    expect([observeResize.listening(), first.frames.pending()]).toEqual([0, 0]);
  });

  it("CWE-755: a subscribe or a stop that throws reaches the caller", () => {
    expect(() => render(<CanvasTable host={{ ...fakeCanvas(), observeResize: lost }} columns={columns} data={data} />))
      .toThrow("surface lost");
    cleanup();
    const { unmount } = render(
      <CanvasTable host={{ ...fakeCanvas(), observeResize: () => lost }} columns={columns} data={data} />,
    );
    expect(() => unmount()).toThrow("surface lost");
  });
});

describe("canvas header hit testing over the drag target", () => {
  it("a press near a column edge drags it; elsewhere nothing starts", () => {
    const dragTarget = fakeDragTarget();
    render(<CanvasTable host={{ ...fakeCanvas(), dragTarget }} {...resizableProps} />);
    const grid = screen.getByRole("grid");
    for (const [clientX, clientY, cursor] of [[100, 5, "col-resize"], [50, 5, ""], [100, 500, ""]] as const) {
      fireEvent.mouseMove(grid, { clientX, clientY });
      expect(grid.style.cursor).toBe(cursor);
    }
    fireEvent.mouseDown(grid, { clientX: 50, clientY: 5 });
    fireEvent.mouseDown(grid, { clientX: 100, clientY: 500 });
    expect(dragTarget.count()).toBe(0);
    fireEvent.mouseDown(grid, { clientX: 100, clientY: 5 });
    expect(dragTarget.count()).toBe(2);
    act(() => dragTarget.fire("mousemove", 130));
    expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe("130");
    act(() => dragTarget.fire("mouseup"));
    expect(dragTarget.count()).toBe(0);
  });
});

describe("canvas width limits", () => {
  it("CWE-1284: the first width read from the container is capped like a reported one", () => {
    expect([0, 640, 1e12, -1, Number.NaN].map((clientWidth) => initialCanvasWidth({ clientWidth }))).toEqual([
      800,
      640,
      MAX_CANVAS_WIDTH,
      800,
      800,
    ]);
  });

  it("CWE-400, CWE-1284: a wide canvas lowers its ratio so the backing store fits", () => {
    for (const [width, scale] of [[20_000, MAX_BACKING_SIDE / 20_000], [1000, 4]] as const) {
      const host = fakeCanvas({ ratio: 4 });
      const { container } = render(
        <CanvasTable host={host} columns={[{ id: "n", header: "N", accessor: "name", width }]} data={data} />,
      );
      const canvas = container.querySelector("canvas")!;
      const logical = parseFloat(canvas.style.width);
      expect(canvas.width <= MAX_BACKING_SIDE).toBe(true);
      expect(canvas.width).toBe(Math.floor(logical * Math.min(4, MAX_BACKING_SIDE / logical)));
      if (width === 20_000) {
        expect(host.calls.find(([name]) => name === "setTransform")![1]).toEqual([scale, 0, 0, scale, 0, 0]);
      }
      cleanup();
    }
    expect(backingRatio(2, 0, 0)).toBe(2);
  });

  it("CWE-400, CWE-1284: a tall table, and a wide and tall one, fit on both sides", () => {
    const rows = (count: number) => Array.from({ length: count }, (_, i) => ({ name: `${i}` }));
    for (const [width, count] of [[100, 1000], [40_000, 1000], [20_000, 2000]] as const) {
      const host = fakeCanvas({ ratio: 4 });
      const { container } = render(
        <CanvasTable host={host} columns={[{ id: "n", header: "N", accessor: "name", width }]} data={rows(count)} />,
      );
      const canvas = container.querySelector("canvas")!;
      const [logicalW, logicalH] = [parseFloat(canvas.style.width), parseFloat(canvas.style.height)];
      const scale = MAX_BACKING_SIDE / Math.max(logicalW, logicalH);
      expect(logicalH * 4 > MAX_BACKING_SIDE).toBe(true);
      expect(host.calls.find(([name]) => name === "setTransform")![1]).toEqual([scale, 0, 0, scale, 0, 0]);
      expect([canvas.width, canvas.height]).toEqual([Math.floor(logicalW * scale), Math.floor(logicalH * scale)]);
      expect(canvas.width <= MAX_BACKING_SIDE && canvas.height <= MAX_BACKING_SIDE).toBe(true);
      cleanup();
    }
  });
});
