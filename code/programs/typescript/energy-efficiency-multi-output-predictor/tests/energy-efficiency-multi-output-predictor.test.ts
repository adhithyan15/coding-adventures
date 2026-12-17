import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { fileURLToPath } from "node:url";
import {
  VERSION,
  inverseStandardRow,
  loadEnergyEfficiencyRows,
  prepareEnergyData,
  runEnergyEfficiencyDemo,
  type CsvSource,
} from "../src/index";
import { fileCsvSource } from "../src/file-csv-source";

const HEADER = "X1,X2,X3,X4,X5,X6,X7,X8,Y1,Y2";

/** A deterministic in-memory CSV with `count` data rows (no file system). */
function syntheticCsv(count: number, eol = "\n"): string {
  const lines = [HEADER];
  for (let i = 0; i < count; i++) {
    const f = [0.5 + i * 0.01, 500 + i * 7, 250 + i * 3, 100 + (i % 5) * 9, 3.5 + (i % 2) * 3.5, 2 + (i % 4), 0.1 * (i % 4), i % 6, 0, 0];
    f[8] = 10 + 0.5 * i + (i % 3);
    f[9] = 15 + 0.25 * i + (i % 4);
    lines.push(f.join(","));
  }
  return lines.join(eol) + eol;
}

function memorySource(text: string): CsvSource {
  return { readText: () => text };
}

describe("energy-efficiency-multi-output-predictor", () => {
  it("has a version", () => {
    expect(VERSION).toBe("0.1.0");
  });

  it("loads the included UCI energy efficiency data", () => {
    const csvPath = fileURLToPath(new URL("../src/data/energy-efficiency.csv", import.meta.url));
    const rows = loadEnergyEfficiencyRows(fileCsvSource(csvPath));

    expect(rows).toHaveLength(768);
    expect(rows[0].features).toHaveLength(8);
    expect(rows[0].targets).toEqual([15.55, 21.33]);
  });

  it("prepares m input and n output matrices", () => {
    const csvPath = fileURLToPath(new URL("../src/data/energy-efficiency.csv", import.meta.url));
    const data = prepareEnergyData(loadEnergyEfficiencyRows(fileCsvSource(csvPath)).slice(0, 8));

    expect(data.normalizedFeatures[0]).toHaveLength(8);
    expect(data.normalizedTargets[0]).toHaveLength(2);
    expect(inverseStandardRow(data.normalizedTargets[0], data.targetScaler)[0]).toBeCloseTo(15.55);
  });

  it("parses rows from an in-memory source, tolerating CRLF line endings", () => {
    const rows = loadEnergyEfficiencyRows(memorySource(syntheticCsv(3, "\r\n")));
    expect(rows).toHaveLength(3);
    expect(rows[0].features).toHaveLength(8);
    expect(rows[0].targets).toEqual([10, 15]);
  });

  it("rejects a CSV with an unexpected header", () => {
    expect(() => loadEnergyEfficiencyRows(memorySource("a,b,c\n1,2,3\n"))).toThrow(
      "unexpected energy-efficiency CSV header",
    );
  });

  it("reads the source exactly once per load", () => {
    let reads = 0;
    const source: CsvSource = {
      readText: () => {
        reads++;
        return syntheticCsv(2);
      },
    };
    loadEnergyEfficiencyRows(source);
    expect(reads).toBe(1);
  });
});

describe("runEnergyEfficiencyDemo", () => {
  it("runs both training demos and reports through the injected writer", () => {
    const lines: string[] = [];
    runEnergyEfficiencyDemo(memorySource(syntheticCsv(12)), (line) => lines.push(line));
    const text = lines.join("\n");

    expect(lines[0]).toContain("Energy Efficiency Multi-Output Predictor");
    expect(text).toContain("X shape: 12 x 8");
    expect(text).toContain("Y shape: 12 x 2");
    expect(text).toContain("W shape: 8 x 2");
    expect(text).toContain("b shape: 2");
    expect(text).toContain("Epoch 2000");
    expect(text).toContain("First five predictions in original units");
    expect(text).toContain("Learned W matrix shape: 8 x 2");
  });

  it("runs the explicit-matrix demo before the fit/predict demo", () => {
    const lines: string[] = [];
    runEnergyEfficiencyDemo(memorySource(syntheticCsv(12)), (line) => lines.push(line));
    const v1 = lines.findIndex((l) => l.includes("Version 1"));
    const v2 = lines.findIndex((l) => l.includes("Version 2"));
    expect(v1).toBeGreaterThan(-1);
    expect(v2).toBeGreaterThan(v1);
  });

  it("converges: the final normalized MSE is below the first", () => {
    const lines: string[] = [];
    runEnergyEfficiencyDemo(memorySource(syntheticCsv(12)), (line) => lines.push(line));
    const mses = lines
      .filter((l) => l.includes("normalized MSE") && l.includes("dW shape"))
      .map((l) => Number(/normalized MSE ([0-9.]+)/.exec(l)![1]));
    expect(mses.length).toBeGreaterThan(1);
    expect(mses[mses.length - 1]).toBeLessThan(mses[0]);
  });
});
