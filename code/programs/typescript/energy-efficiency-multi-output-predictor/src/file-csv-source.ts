/**
 * file-csv-source.ts - the file-system adapter for CsvSource.
 *
 * This is application-boundary code: it is the only place that touches
 * node:fs. Library logic in index.ts receives a CsvSource and never knows
 * where the text came from.
 */

import { readFileSync } from "node:fs";
import type { CsvSource } from "./index";

export function fileCsvSource(path: string): CsvSource {
  return { readText: () => readFileSync(path, "utf8") };
}
