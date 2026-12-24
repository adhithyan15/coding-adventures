/**
 * Zero-regex incremental Audacity Label Track (`.txt`) parser and formatter (`AUD06`).
 *
 * Format: `start_sec\tend_sec\tlabel` per line.
 *
 * ## Security & Performance Guarantees
 * - **CWE-1333 (ReDoS)**: Zero regular expressions; timestamps are validated
 *   character-by-character via a deterministic state machine (`<= 64` chars).
 * - **CWE-400 / CWE-835 (Resource Exhaustion)**: Scans incrementally with
 *   `indexOf("\n")` without materializing unbounded line arrays upfront,
 *   charging `WorkBudget` per line and capping `MAX_LABELS` (`16,384`),
 *   line length (`MAX_TEXT_BYTES + 128`), and cumulative UTF-8 bytes
 *   (`MAX_CONTAINER_BYTES`).
 * - **CWE-674 (Recursion)**: Zero recursion.
 */

import {
  ContainerError,
  MAX_CONTAINER_BYTES,
  MAX_LABELS,
  MAX_TEXT_BYTES,
  WorkBudget,
  copyDenseArray,
  resolveWorkBudget,
  safeFormatValue,
  utf8DecodeStrict,
  utf8EncodeClean,
  validateBytesInput,
  validateCleanText,
} from "./error.js";
import { validateLabelCount } from "./warrant_ops.js";

const MAX_LINE_BYTES = MAX_TEXT_BYTES + 128;
const MAX_TIMESTAMP_CHARS = 64;
const utf8Counter = new TextEncoder();

const validAudioLabels = new WeakSet<AudioLabel>();

function validateNonNegativeFiniteFloat(field: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0.0) {
    throw ContainerError.invalidParameter(
      field,
      `label ${field} must be finite and >= 0.0, got ${safeFormatValue(value)}`,
    );
  }
  return value === 0.0 ? 0.0 : value;
}

function validateLabelFields(
  startSec: unknown,
  endSec: unknown,
  label: unknown,
): readonly [number, number, string] {
  const s = validateNonNegativeFiniteFloat("start_sec", startSec);
  const e = validateNonNegativeFiniteFloat("end_sec", endSec);
  if (e < s) {
    throw ContainerError.invalidParameter(
      "end_sec",
      `label end_sec (${e}) must be finite and >= start_sec (${s})`,
    );
  }
  const lbl = validateCleanText("audacity label", label);
  return [s, e, lbl];
}

/**
 * Validated, immutable Audacity label entry (`startSec`, `endSec`, `label`).
 */
export class AudioLabel {
  readonly startSec: number;
  readonly endSec: number;
  readonly label: string;

  constructor(startSec: number, endSec: number, label: string) {
    const [s, e, lbl] = validateLabelFields(startSec, endSec, label);
    this.startSec = s;
    this.endSec = e;
    this.label = lbl;
    validAudioLabels.add(this);
    Object.freeze(this);
  }
}

/** Validate that `value` is a genuine `AudioLabel` instance. */
export function assertAudioLabel(value: unknown): AudioLabel {
  if (!(value instanceof AudioLabel) || !validAudioLabels.has(value)) {
    throw ContainerError.invalidParameter(
      "label",
      `expected AudioLabel, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Zero-regex decimal/scientific finite timestamp parser (`<= 64` ASCII chars).
 * Rejects leading/trailing whitespace, underscores, `0x`/`0b`/`0o`, `NaN`, `Inf`,
 * and negative values.
 */
function parseFiniteTimestamp(field: string, raw: string): number {
  const len = raw.length;
  if (len === 0 || len > MAX_TIMESTAMP_CHARS) {
    throw ContainerError.invalidText(
      field,
      "timestamp must be non-empty <= 64 chars",
    );
  }
  let idx = 0;
  const first = raw.charCodeAt(0);
  if (first === 0x2b /* + */ || first === 0x2d /* - */) {
    idx++;
    if (idx >= len) {
      throw ContainerError.invalidText(field, `invalid floating-point timestamp '${raw}'`);
    }
  }
  let intDigits = 0;
  while (idx < len) {
    const c = raw.charCodeAt(idx);
    if (c >= 0x30 && c <= 0x39) {
      intDigits++;
      idx++;
    } else {
      break;
    }
  }
  let fracDigits = 0;
  if (idx < len && raw.charCodeAt(idx) === 0x2e /* . */) {
    idx++;
    while (idx < len) {
      const c = raw.charCodeAt(idx);
      if (c >= 0x30 && c <= 0x39) {
        fracDigits++;
        idx++;
      } else {
        break;
      }
    }
  }
  if (intDigits === 0 && fracDigits === 0) {
    throw ContainerError.invalidText(field, `invalid floating-point timestamp '${raw}'`);
  }
  if (idx < len) {
    const expCh = raw.charCodeAt(idx);
    if (expCh !== 0x65 /* e */ && expCh !== 0x45 /* E */) {
      throw ContainerError.invalidText(
        field,
        "timestamp contains invalid character",
      );
    }
    idx++;
    if (idx < len && (raw.charCodeAt(idx) === 0x2b || raw.charCodeAt(idx) === 0x2d)) {
      idx++;
    }
    let expDigits = 0;
    while (idx < len) {
      const c = raw.charCodeAt(idx);
      if (c >= 0x30 && c <= 0x39) {
        expDigits++;
        idx++;
      } else {
        break;
      }
    }
    if (expDigits === 0 || idx !== len) {
      throw ContainerError.invalidText(field, `invalid floating-point timestamp '${raw}'`);
    }
  }
  const val = Number(raw);
  if (!Number.isFinite(val) || val < 0.0) {
    throw ContainerError.invalidParameter(
      field,
      `timestamp must be finite and >= 0.0, got ${val}`,
    );
  }
  return val === 0.0 ? 0.0 : val;
}

/**
 * Incrementally parse an Audacity Label Track `.txt` string into a frozen array
 * of `AudioLabel` entries without materializing an unbounded line array.
 */
export function parseAudacityLabels(
  text: string,
  budget?: WorkBudget,
): readonly AudioLabel[] {
  if (typeof text !== "string") {
    throw ContainerError.invalidText(
      "audacity label track",
      `expected string, got ${safeFormatValue(text)}`,
    );
  }
  const work = resolveWorkBudget(budget);
  if (text.length > MAX_CONTAINER_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      text.length,
      MAX_CONTAINER_BYTES,
    );
  }

  let endLimit = text.length;
  if (text.endsWith("\r\n")) {
    endLimit -= 2;
  } else if (text.endsWith("\n")) {
    endLimit -= 1;
  }
  if (endLimit === 0) {
    return Object.freeze([]);
  }

  const labels: AudioLabel[] = [];
  let totalUtf8Bytes = text.length - endLimit;
  let pos = 0;

  while (pos <= endLimit) {
    work.charge(1);
    const nl = text.indexOf("\n", pos);
    const hasNewline = nl >= 0 && nl < endLimit;
    const lineEnd = hasNewline ? nl : endLimit;
    const rawLine = text.slice(pos, lineEnd);
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;

    if (line.length === 0) {
      throw ContainerError.invalidText(
        "audacity label line",
        "unexpected empty line in label track",
      );
    }
    if (line.length > MAX_LINE_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_TEXT_BYTES",
        line.length,
        MAX_TEXT_BYTES,
      );
    }
    const lineUtf8Len = utf8Counter.encode(line).byteLength;
    if (lineUtf8Len > MAX_LINE_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_TEXT_BYTES",
        lineUtf8Len,
        MAX_TEXT_BYTES,
      );
    }
    const rawLineBytes =
      rawLine.length === line.length ? lineUtf8Len : lineUtf8Len + 1;
    totalUtf8Bytes += rawLineBytes + (hasNewline ? 1 : 0);
    if (totalUtf8Bytes > MAX_CONTAINER_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_CONTAINER_BYTES",
        totalUtf8Bytes,
        MAX_CONTAINER_BYTES,
      );
    }

    const t1 = line.indexOf("\t");
    if (t1 < 0) {
      throw ContainerError.invalidText(
        "audacity label line",
        "missing end_sec column",
      );
    }
    const t2 = line.indexOf("\t", t1 + 1);
    if (t2 < 0) {
      throw ContainerError.invalidText(
        "audacity label line",
        "missing label column",
      );
    }
    if (line.indexOf("\t", t2 + 1) >= 0) {
      throw ContainerError.invalidText(
        "audacity label line",
        "unexpected extra tab column",
      );
    }

    const startSec = parseFiniteTimestamp("start_sec", line.slice(0, t1));
    const endSec = parseFiniteTimestamp("end_sec", line.slice(t1 + 1, t2));
    if (endSec < startSec) {
      throw ContainerError.invalidParameter(
        "end_sec",
        `end_sec (${endSec}) < start_sec (${startSec})`,
      );
    }
    const labelStr = validateCleanText("audacity label", line.slice(t2 + 1));
    validateLabelCount(BigInt(labels.length), 1n);
    labels.push(new AudioLabel(startSec, endSec, labelStr));

    if (!hasNewline) {
      break;
    }
    pos = nl + 1;
  }

  return Object.freeze(labels);
}

/**
 * Parse UTF-8 Audacity Label Track bytes into validated frozen `AudioLabel` list.
 */
export function parseAudacityLabelsBytes(
  data: Uint8Array,
  budget?: WorkBudget,
): readonly AudioLabel[] {
  const bytes = validateBytesInput(data, "audacity label track");
  const work = resolveWorkBudget(budget);
  const text = utf8DecodeStrict("audacity label track", bytes);
  return parseAudacityLabels(text, work);
}

/**
 * Format validated `AudioLabel` entries into canonical `.txt` format.
 */
export function formatAudacityLabels(
  labels: readonly AudioLabel[],
  budget?: WorkBudget,
): string {
  const work = resolveWorkBudget(budget);
  const seq = copyDenseArray(labels, "MAX_LABELS", MAX_LABELS, "MAX_LABELS");
  const lines: string[] = new Array(seq.length);
  let totalBytes = 0;

  for (let i = 0; i < seq.length; i++) {
    work.charge(1);
    const entry = assertAudioLabel(seq[i]);
    const [s, e, lbl] = validateLabelFields(
      entry.startSec,
      entry.endSec,
      entry.label,
    );
    const line = `${s.toFixed(6)}\t${e.toFixed(6)}\t${lbl}\n`;
    totalBytes += utf8EncodeClean("audacity label line", lbl).byteLength + 32;
    if (totalBytes > MAX_CONTAINER_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_CONTAINER_BYTES",
        totalBytes,
        MAX_CONTAINER_BYTES,
      );
    }
    lines[i] = line;
  }
  return lines.join("");
}
