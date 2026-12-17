/**
 * main.ts - program entry point (the application boundary).
 *
 * Wires the real host services (the bundled CSV file and stdout) into the
 * library's demo runner.
 */

import { join } from "node:path";
import { fileCsvSource } from "./file-csv-source";
import { runEnergyEfficiencyDemo } from "./index";

runEnergyEfficiencyDemo(
  fileCsvSource(join(__dirname, "data", "energy-efficiency.csv")),
  (line) => console.log(line),
);
