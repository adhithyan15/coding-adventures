import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Circuit,
  SpiceError,
  cccs,
  ccvs,
  currentSource,
  formatCornerMcTable,
  formatMcTable,
  mcDc,
  mcDcCorners,
  resistor,
  vccs,
  voltageSource,
} from "../src/index.js";

function divider(): Circuit {
  const circuit = new Circuit();
  circuit.add(voltageSource("Vin", "in", "0", 10.0));
  circuit.add(resistor("Rtop", "in", "mid", 1_000.0));
  circuit.add(resistor("Rbot", "mid", "0", 1_000.0));
  return circuit;
}

function voltages(result: ReturnType<typeof mcDc>): number[] {
  return result.points.map((point) => point.voltage("mid") ?? Number.NaN);
}

function expectThrowsSpiceError(fn: () => unknown): void {
  let caught: unknown;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  expect(caught instanceof SpiceError).toBe(true);
}

describe("mcDc", () => {
  it("returns trial-indexed operating points and zero spread at zero tolerance", () => {
    const result = mcDc(divider(), "mid", 8, { seed: 7, tolerance: 0.0 });

    expect(result.outputNode).toBe("mid");
    expect(result.nTrials).toBe(8);
    expect(result.points).toHaveLength(8);
    expect(result.points.map((point) => point.trial)).toEqual([
      0, 1, 2, 3, 4, 5, 6, 7,
    ]);
    expect(result.points.every((point) => point.converged)).toBe(true);
    expect(result.mean).toBeCloseTo(5.0, 12);
    expect(result.stdDev).toBe(0.0);
    for (const point of result.points) {
      expect(point.voltage("mid")).toBeCloseTo(5.0, 12);
      expect(point.voltage("0")).toBe(0.0);
      expect(point.branchCurrent("Vin")).toBeDefined();
    }
  });

  it("formats stable text output tables for Monte Carlo results", () => {
    const result = mcDc(divider(), "mid", 2, { seed: 7, tolerance: 0.0 });

    expect(formatMcTable(result)).toBe(
      "Trial\tOutputNode\tOutputValue\tMean\tStdDev\tConverged\n" +
        "0\tmid\t5.000000e+00\t5.000000e+00\t0.000000e+00\ttrue\n" +
        "1\tmid\t5.000000e+00\t5.000000e+00\t0.000000e+00\ttrue\n",
    );
  });

  it("runs Monte Carlo trials at each named corner and formats stable tables", () => {
    const result = mcDcCorners(
      divider(),
      "mid",
      [
        { name: "nominal", overrides: [] },
        {
          name: "rbot-fast",
          overrides: [{ elementName: "Rbot", parameter: "resistance", value: 500.0 }],
        },
      ],
      2,
      { seed: 7, tolerance: 0.0 },
    );

    expect(result.outputNode).toBe("mid");
    expect(result.points.map((point) => point.cornerName)).toEqual([
      "nominal",
      "rbot-fast",
    ]);
    expect(result.points[0].result.mean).toBeCloseTo(5.0, 12);
    expect(result.points[1].result.mean).toBeCloseTo(10.0 / 3.0, 12);
    expect(formatCornerMcTable(result)).toBe(
      "Corner\tTrial\tOutputNode\tOutputValue\tMean\tStdDev\tConverged\n" +
        "nominal\t0\tmid\t5.000000e+00\t5.000000e+00\t0.000000e+00\ttrue\n" +
        "nominal\t1\tmid\t5.000000e+00\t5.000000e+00\t0.000000e+00\ttrue\n" +
        "rbot-fast\t0\tmid\t3.333333e+00\t3.333333e+00\t0.000000e+00\ttrue\n" +
        "rbot-fast\t1\tmid\t3.333333e+00\t3.333333e+00\t0.000000e+00\ttrue\n",
    );
  });

  it("is reproducible with the same seed", () => {
    const left = mcDc(divider(), "mid", 20, {
      seed: 42,
      tolerance: 0.05,
      distribution: "uniform",
    });
    const right = mcDc(divider(), "mid", 20, {
      seed: 42,
      tolerance: 0.05,
      distribution: "uniform",
    });

    expect(left.mean).toBe(right.mean);
    expect(left.stdDev).toBe(right.stdDev);
    expect(voltages(left)).toEqual(voltages(right));
  });

  it("uses different seeds for different trial vectors", () => {
    const left = mcDc(divider(), "mid", 20, {
      seed: 1,
      tolerance: 0.05,
      distribution: "uniform",
    });
    const right = mcDc(divider(), "mid", 20, {
      seed: 2,
      tolerance: 0.05,
      distribution: "uniform",
    });

    expect(voltages(left)).not.toEqual(voltages(right));
  });

  it("reports a spread near the nominal divider voltage", () => {
    const result = mcDc(divider(), "mid", 200, {
      seed: 3,
      tolerance: 0.05,
      distribution: "gaussian",
    });

    expect(result.points.every((point) => point.converged)).toBe(true);
    expect(result.mean).toBeGreaterThan(4.5);
    expect(result.mean).toBeLessThan(5.5);
    expect(result.stdDev).toBeGreaterThan(0.0);
  });

  it("varies current source and VCCS DC parameters", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vctrl", "ctrl", "0", 1.0));
    circuit.add(vccs("Gm", "0", "out", "ctrl", "0", 1.0e-3));
    circuit.add(currentSource("Ibias", "0", "out", 1.0e-3));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = mcDc(circuit, "out", 40, {
      seed: 9,
      tolerance: 0.05,
      distribution: "uniform",
    });

    expect(result.mean).toBeGreaterThan(1.5);
    expect(result.mean).toBeLessThan(2.5);
    expect(result.stdDev).toBeGreaterThan(0.0);
  });

  it("varies CCCS gain in DC Monte Carlo trials", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "in", "0", 1.0));
    circuit.add(resistor("Rsense", "in", "sense", 1_000.0));
    circuit.add(voltageSource("Vsense", "sense", "0", 0.0));
    circuit.add(cccs("F1", "0", "out", "Vsense", 2.0));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = mcDc(circuit, "out", 40, {
      seed: 11,
      tolerance: 0.05,
      distribution: "uniform",
    });

    expect(result.mean).toBeGreaterThan(1.8);
    expect(result.mean).toBeLessThan(2.2);
    expect(result.stdDev).toBeGreaterThan(0.0);
  });

  it("varies CCVS transresistance in DC Monte Carlo trials", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "in", "0", 1.0));
    circuit.add(resistor("Rsense", "in", "sense", 1_000.0));
    circuit.add(voltageSource("Vsense", "sense", "0", 0.0));
    circuit.add(ccvs("H1", "out", "0", "Vsense", 2_000.0));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = mcDc(circuit, "out", 40, {
      seed: 13,
      tolerance: 0.05,
      distribution: "uniform",
    });

    expect(result.mean).toBeGreaterThan(1.8);
    expect(result.mean).toBeLessThan(2.2);
    expect(result.stdDev).toBeGreaterThan(0.0);
  });

  it("rejects invalid inputs", () => {
    const circuit = divider();

    expectThrowsSpiceError(() => mcDc(circuit, "missing"));
    expect(() => mcDc(circuit, "missing")).toThrow(
      "output node was not found in circuit",
    );
    expect(() => mcDc(circuit, "mid", 0)).toThrow(
      "nTrials must be a positive integer",
    );
    expect(() =>
      mcDc(circuit, "mid", 1, { tolerance: Number.NaN }),
    ).toThrow("tolerance must be finite and non-negative");
    expect(() =>
      mcDc(circuit, "mid", 1, { distribution: "triangular" as never }),
    ).toThrow("distribution must be 'gaussian' or 'uniform'");
  });
});
