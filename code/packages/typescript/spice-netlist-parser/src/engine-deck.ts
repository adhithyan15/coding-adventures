/*
 * The text handed to the engine.
 *
 * `runDeck` reads analysis, output and control lines from the text it is given.
 * It must never be given the user's text: it reads that differently from this
 * parser (it does not skip `.control` blocks or unused `.subckt` bodies, and it
 * stops at any `.end`), so it could be made to solve work that was never
 * budgeted (CWE-436). Instead the deck is written again from what the parser
 * validated and counted:
 *
 *     user text --> parser --> plan, output cards, write markers
 *                                        |
 *                                        +--> engineDeck() --> runDeck
 */
import type { Analysis, OutputProbe } from "./index.js";

/** The `write`, `wrdata` and `set` lines of a deck's `.control` blocks. */
export interface ControlOutputs {
  readonly writes: readonly string[];
  readonly options: readonly string[];
}

const RAWFILE_OPTIONS = new Set(["filetype=ascii", "wr_vecnames", "wr_singlescale", "appendwrite"]);

/**
 * Collect the output commands of `.control` blocks. Every other command is
 * ignored, and nothing after the deck's `.end` is read.
 */
export function controlOutputs(text: string): ControlOutputs {
  const writes: string[] = [];
  const options: string[] = [];
  let inControl = false;
  let inSubckt = false;
  for (const rawLine of text.split(/\r?\n/)) {
    // A `;` starts a comment, so `.end;x` is `.end`.
    const line = rawLine.split(";", 1)[0]!.trim();
    const parts = line.split(/\s+/);
    const head = parts[0]!.toLowerCase();
    if (!inControl) {
      if (line.toLowerCase() === ".control") inControl = true;
      else if (head === ".subckt") inSubckt = true;
      else if (head === ".ends") inSubckt = false;
      // Only the top-level `.end` ends the deck, as in the parser.
      else if (head === ".end" && !inSubckt) break;
      continue;
    }
    if (line.toLowerCase() === ".endc") {
      inControl = false;
      continue;
    }
    const command = head.replace(/^\./, "");
    const rest = parts.slice(1);
    if ((command === "write" && rest.length >= 1) || (command === "wrdata" && rest.length >= 2)) {
      writes.push(`${command} ${rest.join(" ")}`);
    } else if (command === "set" && rest.length === 1 && RAWFILE_OPTIONS.has(rest[0]!.toLowerCase())) {
      options.push(`set ${rest[0]!.toLowerCase()}`);
    }
  }
  return { writes, options };
}

/** A probe as deck text: `V(a)`, `V(a,b)` or `I(element)`. */
export function probeText(probe: OutputProbe): string {
  if (probe.kind === "current") {
    return `I(${probe.target})`;
  }
  return probe.negativeTarget === undefined
    ? `V(${probe.target})`
    : `V(${probe.target},${probe.negativeTarget})`;
}

/** One validated card as the line the engine will read, or none. */
function cardLine(card: Analysis): string | undefined {
  switch (card.kind) {
    case "op":
      return ".op";
    case "dc": {
      const first = `.dc ${card.sourceName} ${card.start} ${card.stop} ${card.step}`;
      return card.secondarySourceName === undefined
        ? first
        : `${first} ${card.secondarySourceName} ${card.secondaryStart} ${card.secondaryStop} ${card.secondaryStep}`;
    }
    case "ac":
      return `.ac ${card.mode} ${card.points} ${card.startHz} ${card.stopHz}`;
    case "tran":
      // The engine refuses `method=`; it is passed on so that it still does.
      return `.tran ${card.timeStep} ${card.stopTime}${card.method === undefined ? "" : ` method=${card.method}`}`;
    case "tf":
      return `.tf V(${card.outputNode}) ${card.inputSource}`;
    case "sens":
      return `.sens V(${card.outputNode})`;
    case "noise":
      return [".noise", `V(${card.outputNode})`, card.inputSource, ...card.frequenciesHz, "temp", card.temperature]
        .join(" ");
    case "print":
    case "plot":
      return `.${card.kind} ${card.analysis} ${card.probes.map(probeText).join(" ")}`;
    case "save":
      return `.save ${card.probes.map(probeText).join(" ")}`;
    case "probe":
      return [".probe", ...(card.analysis === undefined ? [] : [card.analysis]), ...card.probes.map(probeText)]
        .join(" ");
    default:
      // Everything else (.measure and .four among them) is not the engine's job.
      return undefined;
  }
}

/** The deck the engine runs: the parser's cards and write markers, nothing else. */
export function engineDeck(cards: readonly Analysis[], control: ControlOutputs): string {
  const lines = cards.flatMap((card) => cardLine(card) ?? []);
  if (control.writes.length > 0 || control.options.length > 0) {
    lines.push(".control", ...control.options, ...control.writes, ".endc");
  }
  return `${lines.join("\n")}\n`;
}
