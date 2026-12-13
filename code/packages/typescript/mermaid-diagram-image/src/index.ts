/**
 * @coding-adventures/mermaid-diagram-image — MD05 path (a), the pure half.
 *
 *   MD04 envelope JSON ──readEnvelope──▶ GraphDiagram        (validated, bounded)
 *     ──layoutGraphDiagram──▶ layout ──diagramToPaint──▶ PaintScene
 *     ──renderToSvgString──▶ SVG text ──validateSvgDialect──▶ DiagramArtifact
 *
 * Every function here is a pure function of its arguments: no files, no
 * processes, no clocks.  The one thing that needs the outside world — getting
 * the envelope for a piece of Mermaid source — is the injected
 * {@link MermaidIrSource}.  A build tool binds it at the application boundary
 * (read a committed envelope, or spawn `mermaid-to-diagram-ir`); this package
 * never does, which is also why its `required_capabilities.json` is empty.
 *
 * The artifact keeps the `PaintScene` next to the SVG text on purpose.  An SVG
 * file is just one surface encoding; a native surface (Skia, Metal, Direct2D…)
 * can take the same scene.  See MD05 §2.
 */

import { layoutGraphDiagram } from "@coding-adventures/diagram-layout-graph";
import { diagramToPaint } from "@coding-adventures/diagram-to-paint";
import type { PaintScene } from "@coding-adventures/paint-instructions";
import { renderToSvgString } from "@coding-adventures/paint-vm-svg";
import { sha256Hex } from "@coding-adventures/sha256";
import { DEFAULT_BOUNDS, readEnvelope, type Accepted, type Bounds, type FallbackReason } from "./envelope.js";
import { describeAlt, describeDescription, describeRelations, semanticTitle } from "./summary.js";
import { validateSvgDialect } from "./svg-dialect.js";

export const VERSION = "0.1.0";
/** Participates in every image identity: change it when output bytes may change. */
export const RENDERER_VERSION = "md05-3";

export { DEFAULT_BOUNDS, readEnvelope, describeAlt, describeDescription, describeRelations, semanticTitle, validateSvgDialect };
export type { Bounds, FallbackReason };

/** A diagram that became an image. */
export interface DiagramArtifact {
  readonly kind: "image";
  readonly family: "flowchart" | "state";
  readonly scene: PaintScene;
  readonly svg: string;
  /** `<first 16 hex of sha256(svg)>.svg` — changes iff the bytes change. */
  readonly fileName: string;
  readonly width: number;
  readonly height: number;
  readonly alt: string;
  readonly description: string;
  readonly relations: readonly string[];
  readonly title: string | null;
  /** Natural width is past the readable-at-320px threshold (MD05 §3.8). */
  readonly dense: boolean;
}

/** A diagram that could not become an image; never an `<img>`. */
export interface DiagramFallback {
  readonly kind: "fallback";
  readonly reason: FallbackReason;
  readonly message: string;
}

/** Natural widths above this need the local scroll region at 320 CSS px (labels would be < 7 px). */
/** At a 320px viewport the article column is 288px, with about 270px for the image. */
export const DENSE_WIDTH = 270;

/** Longest Mermaid fence source accepted (64 KiB), matching the MD04 CLI's input bound. */
export const MAX_SOURCE_BYTES = 64 * 1024;

/** Font stack used for labels.  An `<img>` SVG cannot load web fonts, so only generic families are safe. */
const FONT_FAMILY = "sans-serif";

/** Mermaid's classic flowchart vocabulary for the qualified graph subset. */
function withMermaidDefaults(diagram: Accepted["diagram"]): Accepted["diagram"] {
  return {
    ...diagram,
    nodes: diagram.nodes.map(node => ({
      ...node,
      style: {
        fill: "#ECECFF",
        stroke: "#9370DB",
        strokeWidth: 1.5,
        textColor: "#333333",
        fontSize: 16,
        cornerRadius: 8,
        ...node.style,
      },
    })),
    edges: diagram.edges.map(edge => ({
      ...edge,
      style: {
        stroke: "#333333",
        textColor: "#333333",
        fontSize: 16,
        strokeWidth: 1.5,
        ...edge.style,
      },
    })),
  };
}

/** SHA-256 of the UTF-8 bytes of `text`, lowercase hex (the same hash MD04 records for the source). */
export function sourceSha256(text: string): string {
  return sha256Hex(new TextEncoder().encode(text));
}

/** Hash a fence only after its UTF-8 size has been checked within the byte cap. */
export function boundedSourceSha256(text: string): string | null {
  // UTF-8 uses at least one byte per UTF-16 code unit. This fast path prevents
  // an oversized string from causing a correspondingly large encoded copy.
  if (text.length > MAX_SOURCE_BYTES) return null;
  const bytes = new TextEncoder().encode(text);
  if (bytes.byteLength > MAX_SOURCE_BYTES) return null;
  return sha256Hex(bytes);
}

/**
 * Turn envelope text into an artifact or a fallback.  Total: it never throws
 * on bad input, so a page build can always choose what to do next.
 */
export function renderEnvelope(envelopeText: string, bounds: Bounds = DEFAULT_BOUNDS): DiagramArtifact | DiagramFallback {
  const accepted = readEnvelope(envelopeText, bounds);
  if (!accepted.ok) return { kind: "fallback", reason: accepted.reason, message: accepted.message };
  return renderAccepted(accepted, bounds);
}

/** The drawing half of {@link renderEnvelope}, for callers that already validated the envelope. */
export function renderAccepted(accepted: Accepted, bounds: Bounds = DEFAULT_BOUNDS): DiagramArtifact | DiagramFallback {
  const diagram = withMermaidDefaults(accepted.diagram);
  const layout = layoutGraphDiagram(diagram);
  if (!(layout.width > 0 && layout.height > 0) || layout.width > bounds.maxDimension || layout.height > bounds.maxDimension) {
    return { kind: "fallback", reason: "bound_exceeded", message: `the drawing would be ${layout.width}x${layout.height}, past ${bounds.maxDimension}` };
  }
  const scene = diagramToPaint(layout, { fontFamily: FONT_FAMILY });
  if (scene.instructions.length > bounds.maxInstructions) {
    return { kind: "fallback", reason: "bound_exceeded", message: "the drawing has too many shapes" };
  }
  const title = semanticTitle(diagram) ?? null;
  const description = describeDescription(diagram);
  const svg = renderToSvgString(scene, { title: title ?? undefined, description });
  if (new TextEncoder().encode(svg).length > bounds.maxSvgBytes) {
    return { kind: "fallback", reason: "bound_exceeded", message: "the image is larger than the size bound" };
  }
  const violation = validateSvgDialect(svg);
  if (violation !== null) return { kind: "fallback", reason: "invalid_svg", message: violation };

  return {
    kind: "image",
    family: accepted.family,
    scene,
    svg,
    fileName: `${sha256Hex(new TextEncoder().encode(svg)).slice(0, 16)}.svg`,
    width: scene.width,
    height: scene.height,
    alt: describeAlt(accepted.family, diagram),
    description: describeDescription(diagram),
    relations: describeRelations(diagram),
    title: semanticTitle(accepted.diagram) ?? title,
    dense: scene.width > DENSE_WIDTH,
  };
}

// ─── the provider: what a page renderer sees ─────────────────────────────

/**
 * Where envelopes come from.  Implementations live at the application
 * boundary and hold the only host authority (MD05 §3.9): a committed-cache
 * reader, or a process adapter that runs `mermaid-to-diagram-ir`.
 */
export interface MermaidIrSource {
  /** The MD04 envelope for exactly this source, or `null` when none is available. */
  envelopeFor(source: string, sourceSha256: string): string | null;
}

/** What the page renderer needs for one fence (MD05 §3.2). */
export type DiagramFigure =
  | (Pick<DiagramArtifact, "width" | "height" | "alt" | "description" | "relations" | "title" | "dense" | "family"> & {
      readonly kind: "image";
      /** URL of the asset, `<assetBase>/<fileName>`. */
      readonly src: string;
    })
  | DiagramFallback;

/** The narrow interface Forme code depends on. */
export interface DiagramProvider {
  figure(source: string): DiagramFigure;
  /** Every image produced so far, sorted by file name; deterministic. */
  assets(): readonly { readonly fileName: string; readonly svg: string }[];
}

export interface ProviderOptions {
  readonly irSource: MermaidIrSource;
  /** URL prefix for assets, without a trailing slash (e.g. `/products/diagrams`). */
  readonly assetBase: string;
  readonly bounds?: Bounds;
  /** Release builds: a fallback is a build error (MD03). */
  readonly requireDiagrams?: boolean;
  /** Release builds: diagrams without authored meaningful semantics fail closed. */
  readonly requireAccessibleDiagrams?: boolean;
}

/** Thrown only when a release build requires a diagram or its accessible semantics. */
export class DiagramBuildError extends Error {
  constructor(readonly reason: FallbackReason, message: string) {
    super(`mermaid diagram could not be rendered (${reason}): ${message}`);
    this.name = "DiagramBuildError";
  }
}

/**
 * Create a provider.  Results are memoised by source hash, so a diagram that
 * appears twice is rendered once and produces one asset.
 */
export function createDiagramProvider(options: ProviderOptions): DiagramProvider {
  const bounds = options.bounds ?? DEFAULT_BOUNDS;
  const figures = new Map<string, DiagramFigure>();
  const svgs = new Map<string, string>();

  function build(source: string, hash: string): DiagramFigure {
    const envelope = options.irSource.envelopeFor(source, hash);
    if (envelope === null) return { kind: "fallback", reason: "no_ir", message: "no pre-built diagram data is available for this source" };

    // The envelope must describe *this* source.  A stale or swapped cache file
    // names a different hash and is refused rather than drawn.
    const accepted = readEnvelope(envelope, bounds);
    if (!accepted.ok) return { kind: "fallback", reason: accepted.reason, message: accepted.message };
    if (accepted.sourceSha256 !== hash) {
      return { kind: "fallback", reason: "invalid_envelope", message: "the diagram data was built from different source text" };
    }
    const artifact = renderAccepted(accepted, bounds);
    if (artifact.kind === "fallback") return artifact;
    if (options.requireAccessibleDiagrams === true) {
      const problems = validateDiagramAccessibility(artifact, accepted.diagram);
      if (problems.length > 0) throw new DiagramBuildError("invalid_accessibility", problems.join("; "));
    }
    svgs.set(artifact.fileName, artifact.svg);
    return {
      kind: "image",
      src: `${options.assetBase}/${artifact.fileName}`,
      width: artifact.width,
      height: artifact.height,
      alt: artifact.alt,
      description: artifact.description,
      relations: artifact.relations,
      title: artifact.title,
      dense: artifact.dense,
      family: artifact.family,
    };
  }

  return {
    figure(source: string): DiagramFigure {
      // Refuse oversized source *before hashing* or consulting the cache: the
      // same 64 KiB bound the MD04 CLI applies, so no later stage sees unbounded
      // text.  Not memoised (that would need the hash we are avoiding).
      const key = boundedSourceSha256(source);
      if (key === null) {
        const refused: DiagramFallback = { kind: "fallback", reason: "bound_exceeded", message: `the diagram source is larger than ${MAX_SOURCE_BYTES} bytes` };
        if (options.requireDiagrams === true) throw new DiagramBuildError(refused.reason, refused.message);
        return refused;
      }
      let figure = figures.get(key);
      if (figure === undefined) {
        figure = build(source, key);
        figures.set(key, figure);
      }
      if (figure.kind === "fallback" && options.requireDiagrams === true) throw new DiagramBuildError(figure.reason, figure.message);
      return figure;
    },
    assets() {
      return [...svgs.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([fileName, svg]) => ({ fileName, svg }));
    },
  };
}

/**
 * Release gate for semantic data: titles and alternatives must be authored, and
 * the relation list must be a complete projection of the accepted graph.
 */
export function validateDiagramAccessibility(
  artifact: Pick<DiagramArtifact, "alt" | "description" | "relations" | "family">,
  diagram: Accepted["diagram"],
): string[] {
  const problems: string[] = [];
  const title = semanticTitle(diagram);
  if (title === null) problems.push("diagram is missing an authored accessible title");
  const countOnlyAlt = genericCountAlternative(artifact.family, diagram);
  if (artifact.alt.trim() === "" || artifact.alt === countOnlyAlt || (diagram.accessibility?.alt !== undefined && diagram.accessibility.alt.trim() === "")) {
    problems.push("diagram alt text is missing or generic");
  }
  if (title !== null && diagram.accessibility?.alt === undefined && artifact.alt !== title) {
    problems.push("diagram alt text is not derived from its authored title");
  }
  if (artifact.description.trim() === "") problems.push("diagram description is empty");
  const expected = describeRelations(diagram);
  if (expected.length !== artifact.relations.length || expected.some((line, index) => artifact.relations[index] !== line)) {
    problems.push("diagram relationship explanation is incomplete or out of order");
  }
  if (diagram.nodes.length > 0 && artifact.relations.length === 0) problems.push("diagram has no relationship explanation");
  return problems;
}

function genericCountAlternative(family: "flowchart" | "state", diagram: Accepted["diagram"]): string {
  // Reject the exact generated count-only form rather than guessing whether
  // arbitrary authored English is meaningful.
  const things = diagram.nodes.length === 1 ? "node" : "nodes";
  const connections = diagram.edges.length === 1 ? "connection" : "connections";
  const heading = family === "state" ? "State diagram" : "Flowchart";
  return `${heading}: ${diagram.nodes.length} ${things}, ${diagram.edges.length} ${connections}.`;
}
