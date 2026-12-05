/** Source-run implementation of the shared four v1 and applicable v2 kit categories. */
import { createHash } from "node:crypto";
import { lstatSync } from "node:fs";
import { join } from "node:path";
import { relativeInside } from "../containment.ts";
import { CorpusError } from "../errors.ts";
import { parseJson, readConfinedBytes, renderJson } from "../jsonio.ts";
import { manifestLabelDigest } from "../labels.ts";
import { StreamHasher, decodeJson, fromHex, parseType } from "../values.ts";
import { runKit, type KitReport } from "./kit.ts";

const V1 = ["json", "tagged", "containment", "label-digest"] as const;
type Row = Record<string, unknown>;
function fail(message: string): never { throw new Error(`conformance: ${message}`); }
function hash(data: Uint8Array | string): string { return createHash("sha256").update(data).digest("hex"); }
function freezeJson(value: unknown): void {
  const stack: unknown[] = [value];
  while (stack.length > 0) {
    const current = stack.pop();
    if (typeof current !== "object" || current === null || Object.isFrozen(current)) continue;
    Object.freeze(current);
    if (Array.isArray(current)) stack.push(...current);
    else stack.push(...Object.values(current as Row));
  }
}

/** Validate the fixture index and execute every v1 case plus each applicable v2 case. */
export function runConformance(dir: string, levels: readonly string[]): {
  readonly sha256: string; readonly run: Record<string, number>; readonly v2: KitReport; readonly cases: number;
} {
  const indexPath = join(dir, "index.json");
  const indexStat = lstatSync(indexPath);
  if (!indexStat.isFile() || indexStat.isSymbolicLink() || indexStat.size > 1 << 20) fail("index is not a bounded regular file");
  const indexBytes = readConfinedBytes(indexPath, dir, 1 << 20);
  const index = parseJson(indexBytes) as Row;
  if (index["schema"] !== "warrant-corpus-conformance-v1" || !Array.isArray(index["files"]) || !Number.isSafeInteger(index["total_cases"])) fail("index schema is invalid");
  const indexedRows = index["files"] as Row[];
  const categories = indexedRows.map((row) => row["category"]);
  if (categories.some((name) => typeof name !== "string") || new Set(categories).size !== categories.length) fail("index categories are malformed or duplicated");
  for (const required of V1) if (!categories.includes(required)) fail(`required v1 category ${required} is missing`);
  const allCases: { category: string; row: Row }[] = [];
  const fixtureFiles = new Map<string, Uint8Array>();
  const documents = new Map<string, Row>();
  const v1Run: Record<string, number> = {};
  const seenIds = new Set<string>();
  const labelDigests = new Map<string, string>();
  let total = 0;
  for (const row of indexedRows) {
    if (typeof row["category"] !== "string") fail("index category is text");
    const category = row["category"] as string;
    const path = row["path"];
    if (!/^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/.test(category) || path !== `${category}.json` || (!V1.includes(category as typeof V1[number]) && !category.startsWith("v2-"))) fail("index contains an unknown category or unsafe path");
    const file = join(dir, path);
    const stat = lstatSync(file);
    if (!stat.isFile() || stat.isSymbolicLink() || stat.size > 64 * 1024 * 1024) fail(`${category} file is not a bounded regular file`);
    const bytes = readConfinedBytes(file, dir, 64 * 1024 * 1024);
    fixtureFiles.set(category, bytes.slice());
    if (hash(bytes) !== row["sha256"]) fail(`${category} file digest differs from index`);
    const body = parseJson(bytes) as Row;
    freezeJson(body);
    if (body["schema"] !== "warrant-corpus-conformance-v1" || body["category"] !== category || !Array.isArray(body["cases"]) || body["cases"].length !== row["cases"]) fail(`${category} envelope/count differs from index`);
    documents.set(category, body);
    total += body["cases"].length;
    for (const item of body["cases"] as Row[]) {
      const id = item["id"];
      if (typeof id !== "string" || !/^[\x21-\x7e]+$/.test(id)) fail(`${category} has an invalid case id`);
      if (seenIds.has(id)) fail("case ids are duplicated across categories");
      seenIds.add(id);
      if (V1.includes(category as typeof V1[number])) {
        try {
          const label = executeV1(category, item);
          if (label !== undefined) labelDigests.set(id, label);
        } catch {
          fail(`${id} did not match its conformance outcome`);
        }
        allCases.push({ category, row: item });
      }
    }
    if (V1.includes(category as typeof V1[number])) v1Run[category] = body["cases"].length;
  }
  const labels = documents.get("label-digest");
  if (labels === undefined) fail("label-digest category is missing");
  for (const item of labels["cases"] as Row[]) {
    const actual = labelDigests.get(item["id"] as string);
    if (("same_as" in item && actual !== labelDigests.get(item["same_as"] as string)) ||
        ("differs_from" in item && actual === labelDigests.get(item["differs_from"] as string))) fail(`${String(item["id"])} relation differs`);
  }
  if (total !== index["total_cases"]) fail("total_cases differs from indexed rows");
  const v2 = runKit(dir, { levels, sequential: true, fixtureSnapshot: { indexBytes, files: fixtureFiles } });
  if (v2.failed !== 0 || v2.unrunnable !== 0) fail("v2 category failed or has an applicable unknown case");
  for (const item of v2.executed) allCases.push({ category: item.category, row: item.row as Row });
  for (const [category, count] of Object.entries(v2.executed.reduce<Record<string, number>>((counts, item) => { counts[item.category] = (counts[item.category] ?? 0) + 1; return counts; }, {}))) v1Run[category] = count;
  allCases.sort((a, b) => String(a.row["id"]) < String(b.row["id"]) ? -1 : String(a.row["id"]) > String(b.row["id"]) ? 1 : 0);
  const ids = allCases.map((item) => item.row["id"]);
  if (new Set(ids).size !== ids.length) fail("case ids are duplicated across categories");
  const joined = allCases.map((item) => renderJson(item.row)).join("");
  return { sha256: hash(joined), run: Object.fromEntries(Object.entries(v1Run).sort(([a], [b]) => a < b ? -1 : 1)), v2, cases: allCases.length };
}

function executeV1(category: string, item: Row): string | undefined {
  switch (category) {
    case "json": {
      const expected = item["expect"] as Row;
      if (!expected || typeof expected !== "object") fail("case has no expected result");
      const bytes = fromHex(item["input_hex"] as string);
      if (bytes === undefined) fail("input is not lowercase hex");
      if (expected["outcome"] === "reject") {
        let code: string | undefined;
        try { parseJson(bytes); } catch (error) { if (error instanceof CorpusError) code = error.code; }
        if (code !== expected["error"]) fail("JSON refusal code differs");
      } else {
        const text = renderJson(parseJson(bytes));
        if (hash(text) !== expected["canonical_sha256"] || ("canonical" in expected && text !== expected["canonical"])) fail("canonical JSON differs");
      }
      return undefined;
    }
    case "tagged": {
      const expected = item["expect"] as Row;
      if (!expected || typeof expected !== "object") fail("case has no expected result");
      const errors = new Map<string, string[]>(Object.entries((item["errors"] ?? {}) as Record<string, string[]>));
      try {
        const ty = parseType(item["type"] as string);
        const value = decodeJson(parseJson(fromHex(item["input_hex"] as string) as Uint8Array), ty, errors);
        const hasher = new StreamHasher(new Uint8Array(0));
        hasher.write(value, ty);
        if (expected["outcome"] !== "accept" || hasher.hexdigest() !== expected["stream_sha256"]) fail("tagged stream differs");
      } catch (error) {
        if (expected["outcome"] !== "reject" || !(error instanceof CorpusError) || error.code !== expected["error"]) fail("tagged refusal differs");
      }
      return undefined;
    }
    case "containment": {
      const expected = item["expect"] as Row;
      if (!expected || typeof expected !== "object") fail("case has no expected result");
      const mod = item["flavor"] === "win32" ? PATH_WIN32 : PATH_POSIX;
      const result = relativeInside(item["root"] as string, item["child"] as string, mod);
      if ((result !== null) !== (expected["inside"] as boolean) || (result === "") !== (expected["same"] as boolean)) fail("containment result differs");
      return undefined;
    }
    case "label-digest": {
      const actual = manifestLabelDigest(item["manifest"] as Record<string, unknown>);
      if (actual !== item["sha256"]) fail("label digest differs");
      return actual;
    }
    default: fail("unknown v1 category");
  }
}

import { posix as PATH_POSIX, win32 as PATH_WIN32 } from "node:path";
