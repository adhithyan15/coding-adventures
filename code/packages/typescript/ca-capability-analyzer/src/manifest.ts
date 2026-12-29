/**
 * Manifest parsing and capability normalization for required_capabilities.json.
 */

import * as fs from "node:fs";
import * as path from "node:path";
import type { CapabilityManifest, BannedConstructException } from "./types.js";
import { CAPABILITY_RULES } from "./rules.js";
import {
  WEB_STORAGE_PREFIX,
  isDeviceCategory,
  isValidPair,
  isValidTarget,
} from "./taxonomy.js";

export const MAX_MANIFEST_BYTES = 1024 * 1024;
export const MAX_MANIFEST_ITEMS = 4096;
export const MAX_CAP_TOKEN_LEN = 128;

export interface ParsedManifest {
  readonly manifestPath?: string;
  readonly packageName?: string;
  readonly declaredCapabilities: Set<string>;
  readonly exceptions: Map<string, BannedConstructException>;
  readonly raw?: CapabilityManifest;
}

export function loadManifest(packageDir: string): ParsedManifest {
  if (typeof packageDir !== "string" || packageDir.length === 0 || packageDir.includes("\0")) {
    throw new Error("Invalid package directory path");
  }
  const manifestPath = path.join(packageDir, "required_capabilities.json");
  let stat: fs.Stats;
  try {
    stat = fs.lstatSync(manifestPath);
  } catch (err) {
    if ((err as NodeJS.ErrnoException)?.code === "ENOENT") {
      return {
        declaredCapabilities: new Set<string>(),
        exceptions: new Map(),
      };
    }
    throw new Error(`Failed to stat manifest at ${manifestPath}: ${String(err)}`);
  }

  if (stat.isSymbolicLink() || !stat.isFile()) {
    throw new Error(`Manifest at ${manifestPath} must be a regular non-symlink file`);
  }
  if (stat.size > MAX_MANIFEST_BYTES) {
    throw new Error(
      `Manifest at ${manifestPath} exceeds maximum size of ${MAX_MANIFEST_BYTES} bytes`
    );
  }

  let content: string;
  try {
    content = fs.readFileSync(manifestPath, "utf-8");
  } catch (err) {
    throw new Error(`Failed to read manifest at ${manifestPath}: ${String(err)}`);
  }

  let json: unknown;
  try {
    json = JSON.parse(content);
  } catch (err) {
    throw new Error(`Malformed JSON in required_capabilities.json at ${manifestPath}: ${String(err)}`);
  }

  if (typeof json !== "object" || json === null) {
    throw new Error(`Malformed manifest root in required_capabilities.json at ${manifestPath}`);
  }

  const declared = new Set<string>();
  const exceptions = new Map<string, BannedConstructException>();

  if (Array.isArray(json)) {
    if (json.length > MAX_MANIFEST_ITEMS) {
      throw new Error(`Manifest capability list exceeds ${MAX_MANIFEST_ITEMS} entries`);
    }
    // Legacy string array format: ["fs:read", "net:socket"]
    for (const item of json) {
      if (typeof item !== "string") {
        throw new Error("Legacy capability list entries must be strings");
      }
      addStringCapability(item, declared);
    }
    return {
      manifestPath,
      declaredCapabilities: declared,
      exceptions,
    };
  }

  const record = json as Record<string, unknown>;
  // Fail closed: one entry outside the taxonomy rejects the whole manifest,
  // so a declaration is never silently dropped or weakened.
  if (record.capabilities !== undefined) {
    if (!Array.isArray(record.capabilities)) {
      throw new Error("Manifest capabilities must be an array");
    }
    if (record.capabilities.length > MAX_MANIFEST_ITEMS) {
      throw new Error(`Manifest capabilities list exceeds ${MAX_MANIFEST_ITEMS} entries`);
    }
    for (const cap of record.capabilities) {
      if (typeof cap === "string") {
        addStringCapability(cap, declared);
      } else {
        addObjectCapability(cap, declared);
      }
    }
  }

  if (Array.isArray(record.banned_construct_exceptions)) {
    if (record.banned_construct_exceptions.length > MAX_MANIFEST_ITEMS) {
      throw new Error(`Manifest exceptions list exceeds ${MAX_MANIFEST_ITEMS} entries`);
    }
    for (const exc of record.banned_construct_exceptions) {
      if (exc && typeof exc === "object") {
        const excObj = exc as Record<string, unknown>;
        if (
          typeof excObj.construct === "string" &&
          excObj.construct.length <= MAX_CAP_TOKEN_LEN
        ) {
          exceptions.set(
            excObj.construct.toLowerCase(),
            exc as BannedConstructException
          );
        }
      }
    }
  }

  const packageName =
    typeof record.package === "string" && record.package.length <= 256
      ? record.package
      : undefined;

  return {
    manifestPath,
    packageName,
    declaredCapabilities: declared,
    exceptions,
    raw: json as CapabilityManifest,
  };
}

function addObjectCapability(cap: unknown, set: Set<string>): void {
  if (typeof cap !== "object" || cap === null || Array.isArray(cap)) {
    throw new Error("Capability entry must be a string or an object");
  }
  const { category, action, target } = cap as Record<string, unknown>;
  if (typeof category !== "string" || typeof action !== "string") {
    throw new Error("Capability category and action must be strings");
  }
  if (category.length > MAX_CAP_TOKEN_LEN || action.length > MAX_CAP_TOKEN_LEN) {
    throw new Error("Capability category/action exceeds maximum token length");
  }
  const cat = category.trim();
  const act = action.trim();
  if (target !== undefined && typeof target !== "string") {
    throw new Error(`Capability ${cat}:${act} target must be a string`);
  }
  addPair(cat, act, target, set);
}

/**
 * A string entry is a legacy shorthand (a CAPABILITY_RULES key) or
 * `category:action[:target]` from the taxonomy. Anything else is rejected.
 */
function addStringCapability(capStr: string, set: Set<string>): void {
  if (capStr.length > MAX_CAP_TOKEN_LEN) {
    throw new Error("Capability entry exceeds maximum token length");
  }
  const trimmed = capStr.trim();
  if (Object.hasOwn(CAPABILITY_RULES, trimmed)) {
    const rule = CAPABILITY_RULES[trimmed as keyof typeof CAPABILITY_RULES];
    set.add(trimmed);
    addPair(rule.category, rule.action, undefined, set);
    return;
  }
  const [category = "", action = "", ...rest] = trimmed.split(":");
  const target = rest.length > 0 ? rest.join(":") : undefined;
  // A targeted string has only ever declared itself, never the whole pair.
  // Device pairs are the exception: they are covered per pair (Spec 13).
  const coversPair = target === undefined || isDeviceCategory(category);
  addPair(category, action, target, coversPair ? set : new Set<string>());
  set.add(trimmed);
}

/** Validate one declaration and record what it covers. */
function addPair(
  category: string,
  action: string,
  target: string | undefined,
  set: Set<string>
): void {
  const pair = `${category}:${action}`;
  if (!isValidPair(category, action)) {
    throw new Error(`Unknown capability ${JSON.stringify(pair)}`);
  }
  const needsTarget = isDeviceCategory(category) && target === undefined;
  if (
    needsTarget ||
    target === "" ||
    (target !== undefined && !isValidTarget(category, action, target))
  ) {
    throw new Error(`Capability ${pair} has an invalid target ${JSON.stringify(target)}`);
  }
  // Browser storage is not the filesystem: it declares only its exact triple,
  // so it can never cover a detected file read or write.
  if (category === "fs" && target !== undefined && target.startsWith(WEB_STORAGE_PREFIX)) {
    set.add(`${pair}:${target}`);
    return;
  }
  // A targeted string declares only itself for the other non-device
  // categories, which the caller adds.
  set.add(pair);
  for (const [shorthand, rule] of Object.entries(CAPABILITY_RULES)) {
    if (rule.category === category && rule.action === action) {
      set.add(shorthand);
    }
  }
}
