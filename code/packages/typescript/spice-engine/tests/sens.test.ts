import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Circuit,
  SpiceError,
  SensResult,
  cccs,
  ccvs,
  currentSource,
  formatCornerSensTable,
  formatSensTable,
  resistor,
  sensDc,
  sensDcCorners,
  vccs,
  voltageSource,
} from "../src/index.js";

function expectClose(actual: number | undefined, expected: number): void {
  expect(actual).not.toBeUndefined();
  expect(actual!).toBeCloseTo(expected, 6);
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

function entry(
  result: SensResult,
  elementName: string,
  parameter: string,
) {
  const sensitivity = result.entry(elementName, parameter);
  expect(sensitivity).not.toBeUndefined();
  return sensitivity!;
}

describe("sensDc", () => {
  it("reports divider source and resistor sensitivities", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "vin", "0", 10.0));
    circuit.add(resistor("Rtop", "vin", "out", 1_000.0));
    circuit.add(resistor("Rbot", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expect(result.outputNode).toBe("out");
    expectClose(result.nominalVoltage, 5.0);
    expect(result.entries).toHaveLength(3);
    expectClose(entry(result, "Vin", "voltage").sensitivity, 0.5);
    expectClose(entry(result, "Vin", "voltage").relativeSensitivity, 1.0);
    expectClose(
      entry(result, "Rtop", "resistanceOhms").sensitivity,
      -0.0025,
    );
    expectClose(
      entry(result, "Rtop", "resistanceOhms").relativeSensitivity,
      -0.5,
    );
    expectClose(
      entry(result, "Rbot", "resistanceOhms").sensitivity,
      0.0025,
    );
    expectClose(
      entry(result, "Rbot", "resistanceOhms").relativeSensitivity,
      0.5,
    );
    expect(formatSensTable(result).split("\n")[0]).toBe(
      "OutputNode\tNominalVoltage\tElement\tParameter\tNominalValue\tSensitivity\tRelativeSensitivity",
    );
  });

  it("reports current source and load resistance sensitivities", () => {
    const circuit = new Circuit();
    circuit.add(currentSource("Iin", "0", "out", 1.0e-3));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expectClose(result.nominalVoltage, 1.0);
    expectClose(entry(result, "Iin", "current").sensitivity, 1_000.0);
    expectClose(entry(result, "Iin", "current").relativeSensitivity, 1.0);
    expectClose(
      entry(result, "Rload", "resistanceOhms").sensitivity,
      1.0e-3,
    );
    expectClose(
      entry(result, "Rload", "resistanceOhms").relativeSensitivity,
      1.0,
    );
  });

  it("reports VCCS transconductance sensitivity", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "in", "0", 1.0));
    circuit.add(vccs("Gm", "0", "out", "in", "0", 2.0e-3));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expectClose(result.nominalVoltage, 2.0);
    expectClose(
      entry(result, "Gm", "transconductanceSiemens").sensitivity,
      1_000.0,
    );
    expectClose(
      entry(result, "Gm", "transconductanceSiemens").relativeSensitivity,
      1.0,
    );
  });

  it("reports CCCS gain sensitivity", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "in", "0", 1.0));
    circuit.add(resistor("Rsense", "in", "sense", 1_000.0));
    circuit.add(voltageSource("Vsense", "sense", "0", 0.0));
    circuit.add(cccs("F1", "0", "out", "Vsense", 2.0));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expectClose(result.nominalVoltage, 2.0);
    expectClose(entry(result, "F1", "gain").sensitivity, 1.0);
    expectClose(entry(result, "F1", "gain").relativeSensitivity, 1.0);
  });

  it("reports CCVS transresistance sensitivity", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "in", "0", 1.0));
    circuit.add(resistor("Rsense", "in", "sense", 1_000.0));
    circuit.add(voltageSource("Vsense", "sense", "0", 0.0));
    circuit.add(ccvs("H1", "out", "0", "Vsense", 2_000.0));
    circuit.add(resistor("Rload", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expectClose(result.nominalVoltage, 2.0);
    expectClose(entry(result, "H1", "transresistanceOhms").sensitivity, 1.0e-3);
    expectClose(entry(result, "H1", "transresistanceOhms").relativeSensitivity, 1.0);
  });

  it("sorts entries by absolute relative sensitivity", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "vin", "0", 10.0));
    circuit.add(resistor("Rtop", "vin", "out", 1_000.0));
    circuit.add(resistor("Rbot", "out", "0", 1_000.0));

    const result = sensDc(circuit, "out");

    expect(result.entries[0].elementName).toBe("Vin");
    expect(Math.abs(result.entries[0].relativeSensitivity)).toBeGreaterThanOrEqual(
      Math.abs(result.entries[1].relativeSensitivity),
    );
  });

  it("rejects missing output nodes", () => {
    const circuit = new Circuit();

    expectThrowsSpiceError(() => sensDc(circuit, "missing"));
    expect(() => sensDc(circuit, "missing")).toThrow(
      "output node was not found in circuit",
    );
  });

  it("runs sensitivity analysis at each named corner and formats stable tables", () => {
    const circuit = new Circuit();
    circuit.add(voltageSource("Vin", "vin", "0", 10.0));
    circuit.add(resistor("Rtop", "vin", "out", 1_000.0));
    circuit.add(resistor("Rbot", "out", "0", 1_000.0));

    const result = sensDcCorners(circuit, "out", [
      { name: "nominal", overrides: [] },
      {
        name: "rbot-fast",
        overrides: [{ elementName: "Rbot", parameter: "resistance", value: 500.0 }],
      },
    ]);
    const cornerTable = formatCornerSensTable(result);

    expect(result.outputNode).toBe("out");
    expect(result.points.map((point) => point.cornerName)).toEqual([
      "nominal",
      "rbot-fast",
    ]);
    expect(result.points[0].result.nominalVoltage).toBeCloseTo(5.0, 9);
    expect(result.points[1].result.nominalVoltage).toBeCloseTo(10.0 / 3.0, 9);
    expect(cornerTable.split("\n")[0]).toBe(
      "Corner\tOutputNode\tNominalVoltage\tElement\tParameter\tNominalValue\tSensitivity\tRelativeSensitivity",
    );
    expect(cornerTable).toContain(
      "nominal\tout\t5.000000e+00\tVin\tvoltage\t1.000000e+01\t5.000000e-01\t1.000000e+00\n",
    );
    expect(cornerTable).toContain(
      "rbot-fast\tout\t3.333333e+00\tVin\tvoltage\t1.000000e+01\t3.333333e-01\t1.000000e+00\n",
    );
  });
});
