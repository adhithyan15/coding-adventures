import {
  Circuit,
  ExpWaveform,
  PulseWaveform,
  PwlWaveform,
  SinWaveform,
  bjt,
  capacitorWithInitialVoltage,
  cccs,
  ccvs,
  currentSource,
  currentSourceWithAc,
  currentSourceWithWaveform,
  diode,
  acSweep,
  circuitAtTemperature,
  dcOp,
  dcSweep,
  dcSweep2d,
  defaultMosfetLevel1Params,
  inductorWithInitialCurrent,
  jfet,
  mosfet,
  mosfetFromModelCard,
  mutualInductor,
  normalizeModelCard,
  noiseAc,
  formatDeckTableJson,
  runDeck,
  resistor,
  sensDc,
  transmissionLine,
  vccs,
  vcvs,
  voltageSource,
  voltageSourceWithAc,
  voltageSourceWithWaveform,
  transient,
  tf,
  type AdaptiveTransientOptions,
  type AcPoint,
  type Complex,
  type DcOpOptions,
  type DcResult,
  type DcSweepPoint,
  type Element,
  type JfetPolarity,
  type MosfetLevel1Params,
  type NoiseResult,
  type SensResult,
  type TransientPoint,
  type TransientMethod,
  type TfResult,
  type Waveform,
} from "@coding-adventures/spice-engine";
import { controlOutputs, engineDeck, probeText, type ControlOutputs } from "./engine-deck.js";

export class NetlistParseError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "NetlistParseError";
  }
}

/** A limit passed by the caller was not an acceptable number. */
export class NetlistLimitError extends NetlistParseError {
  constructor(message: string) {
    super(message);
    this.name = "NetlistLimitError";
  }
}

/** Budgets a caller may set when running a deck. */
export interface NetlistLimits {
  /**
   * Analysis points over the whole deck: step runs x temperatures x points of
   * every analysis. A whole number from 1 to 1,000,000; 100,000 by default.
   */
  readonly totalAnalysisPoints?: number;
  /**
   * Characters in one name: a node, element, model, parameter, `.measure` name
   * or written file. From 1 to 4,096; 256 by default.
   */
  readonly nameLength?: number;
  /** Characters in one `write`, `wrdata` or `set` line. From 1 to 16,384; 1,024 by default. */
  readonly controlLineLength?: number;
  /** Estimated characters of names in the results. From 1 to 500,000,000; 50,000,000 by default. */
  readonly outputCharacters?: number;
  /** Deck and expanded subcircuit text read over all `.step` runs. From 1 to 200,000,000; 20,000,000 by default. */
  readonly reparsedCharacters?: number;
}

/** Each limit a caller may set, with its default and the most it can be raised to. */
const LIMIT_RANGES: Readonly<Record<keyof NetlistLimits, { standard: number; ceiling: number }>> =
  Object.freeze({
    totalAnalysisPoints: { standard: 100_000, ceiling: 1_000_000 },
    nameLength: { standard: 256, ceiling: 4_096 },
    controlLineLength: { standard: 1_024, ceiling: 16_384 },
    outputCharacters: { standard: 50_000_000, ceiling: 500_000_000 },
    reparsedCharacters: { standard: 20_000_000, ceiling: 200_000_000 },
  });

export interface OpAnalysis {
  readonly kind: "op";
}

export interface TranAnalysis {
  readonly kind: "tran";
  readonly timeStep: number;
  readonly stopTime: number;
  readonly method?: TransientMethod;
}

export interface DcAnalysis {
  readonly kind: "dc";
  readonly sourceName: string;
  readonly start: number;
  readonly stop: number;
  readonly step: number;
  readonly secondarySourceName?: string;
  readonly secondaryStart?: number;
  readonly secondaryStop?: number;
  readonly secondaryStep?: number;
}

export interface AcAnalysis {
  readonly kind: "ac";
  readonly mode: string;
  readonly points: number;
  readonly startHz: number;
  readonly stopHz: number;
}

export interface TfAnalysis {
  readonly kind: "tf";
  readonly outputNode: string;
  readonly inputSource: string;
}

export interface SensAnalysis {
  readonly kind: "sens";
  readonly outputNode: string;
}

export interface McAnalysis {
  readonly kind: "mc";
  readonly outputNode: string;
  readonly nTrials: number;
  readonly tolerance: number;
  readonly distribution: "gaussian" | "uniform";
  readonly seed?: number;
}

export interface NoiseAnalysis {
  readonly kind: "noise";
  readonly outputNode: string;
  readonly inputSource: string;
  readonly frequenciesHz: readonly number[];
  readonly temperature: number;
  readonly temperatureIsExplicit?: boolean;
}

export interface TempAnalysis {
  readonly kind: "temp";
  readonly temperaturesCelsius: readonly number[];
}

export interface OutputProbe {
  readonly kind: "voltage" | "current";
  readonly target: string;
  readonly negativeTarget?: string;
}

export interface PrintAnalysis {
  readonly kind: "print";
  readonly analysis: string;
  readonly probes: readonly OutputProbe[];
}

export interface PlotAnalysis {
  readonly kind: "plot";
  readonly analysis: string;
  readonly probes: readonly OutputProbe[];
}

export interface SaveAnalysis {
  readonly kind: "save";
  readonly probes: readonly OutputProbe[];
}

export interface ProbeAnalysis {
  readonly kind: "probe";
  readonly analysis?: string;
  readonly probes: readonly OutputProbe[];
}

export type MeasureOperation = "find" | "max" | "min" | "avg" | "rms";

export interface MeasureAnalysis {
  readonly kind: "measure";
  readonly analysis: string;
  readonly name: string;
  readonly operation: MeasureOperation;
  readonly probe: OutputProbe;
  readonly at?: number;
  readonly start?: number;
  readonly stop?: number;
}

export interface FourAnalysis {
  readonly kind: "four";
  readonly frequencyHz: number;
  readonly probes: readonly OutputProbe[];
}

export interface DistortionAnalysis {
  readonly kind: "disto";
  readonly mode: string;
  readonly points: number;
  readonly startHz: number;
  readonly stopHz: number;
  readonly probes: readonly OutputProbe[];
}

export interface PoleZeroAnalysis {
  readonly kind: "pz";
  readonly outputNode: string;
  readonly inputSource: string;
  readonly poleZeroKind: "pole" | "zero" | "pz";
}

export type OptionValue = number | string | boolean;

export interface OptionsAnalysis {
  readonly kind: "options";
  readonly values: ReadonlyMap<string, OptionValue>;
}

export type Analysis =
  | OpAnalysis
  | TranAnalysis
  | DcAnalysis
  | AcAnalysis
  | TfAnalysis
  | SensAnalysis
  | McAnalysis
  | NoiseAnalysis
  | TempAnalysis
  | PrintAnalysis
  | PlotAnalysis
  | SaveAnalysis
  | ProbeAnalysis
  | MeasureAnalysis
  | FourAnalysis
  | DistortionAnalysis
  | PoleZeroAnalysis
  | OptionsAnalysis;

export type RunnableAnalysis = OpAnalysis | TranAnalysis | DcAnalysis | AcAnalysis | TfAnalysis | SensAnalysis | NoiseAnalysis;
export type AnalysisKind = RunnableAnalysis["kind"];
export type AnalysisResult =
  | DcResult
  | readonly DcSweepPoint[]
  | readonly AcPoint[]
  | readonly TransientPoint[]
  | TfResult
  | SensResult
  | NoiseResult;
export type SelectedOutputValue = number | Complex;

export interface AnalysisPlanStep {
  readonly index: number;
  readonly kind: AnalysisKind;
  readonly analysis: RunnableAnalysis;
}

export interface AnalysisExecutionResult {
  readonly index: number;
  readonly kind: AnalysisKind;
  readonly analysis: RunnableAnalysis;
  readonly result: AnalysisResult;
  readonly temperatureKelvin?: number;
  readonly stepValues?: ReadonlyMap<string, number>;
}

export interface SelectedOutputRow {
  readonly index: number;
  readonly axisName?: string;
  readonly axisValue?: number;
  readonly values: ReadonlyMap<string, SelectedOutputValue>;
  readonly secondaryAxisName?: string;
  readonly secondaryAxisValue?: number;
}

export interface SelectedAnalysisOutput {
  readonly index: number;
  readonly kind: AnalysisKind;
  readonly probes: readonly OutputProbe[];
  readonly rows: readonly SelectedOutputRow[];
  readonly temperatureKelvin?: number;
  readonly stepValues?: ReadonlyMap<string, number>;
}

export interface MeasureResult {
  readonly analysisIndex: number;
  readonly analysis: string;
  readonly name: string;
  readonly operation: MeasureOperation;
  readonly probe: OutputProbe;
  readonly value: number;
  readonly temperatureKelvin?: number;
  readonly stepValues?: ReadonlyMap<string, number>;
}

export interface ModelCard {
  readonly name: string;
  readonly kind: string;
  readonly params: ReadonlyMap<string, number>;
}

export interface StepCard {
  readonly parameter: string;
  readonly values: readonly number[];
}

interface TableParameter {
  readonly parameter: string;
  readonly selector: string;
  readonly entries: readonly (readonly [number, number])[];
}

export class ParsedNetlist {
  constructor(
    readonly circuit = new Circuit(),
    readonly analyses: Analysis[] = [],
    readonly models: ReadonlyMap<string, ModelCard> = new Map(),
    readonly title?: string,
    readonly sourceText = "",
    readonly parameters: ReadonlyMap<string, number> = new Map(),
    readonly stepCards: readonly StepCard[] = [],
    readonly control: ControlOutputs = { writes: [], options: [] },
    /** Subcircuit instances the parse expanded, empty ones included. */
    readonly subcircuitInstances = 0,
    /** Characters of the lines that expansion produced. */
    readonly expandedCharacters = 0,
  ) {}

  opCards(): OpAnalysis[] {
    return this.analyses.filter((analysis): analysis is OpAnalysis => analysis.kind === "op");
  }

  tranCards(): TranAnalysis[] {
    return this.analyses.filter((analysis): analysis is TranAnalysis => analysis.kind === "tran");
  }

  dcCards(): DcAnalysis[] {
    return this.analyses.filter((analysis): analysis is DcAnalysis => analysis.kind === "dc");
  }

  acCards(): AcAnalysis[] {
    return this.analyses.filter((analysis): analysis is AcAnalysis => analysis.kind === "ac");
  }

  tfCards(): TfAnalysis[] {
    return this.analyses.filter((analysis): analysis is TfAnalysis => analysis.kind === "tf");
  }

  sensCards(): SensAnalysis[] {
    return this.analyses.filter((analysis): analysis is SensAnalysis => analysis.kind === "sens");
  }

  mcCards(): McAnalysis[] {
    return this.analyses.filter((analysis): analysis is McAnalysis => analysis.kind === "mc");
  }

  noiseCards(): NoiseAnalysis[] {
    return this.analyses.filter(
      (analysis): analysis is NoiseAnalysis => analysis.kind === "noise",
    );
  }

  optionsCards(): OptionsAnalysis[] {
    return this.analyses.filter((analysis): analysis is OptionsAnalysis => analysis.kind === "options");
  }

  tempCards(): TempAnalysis[] {
    return this.analyses.filter((analysis): analysis is TempAnalysis => analysis.kind === "temp");
  }

  printCards(): PrintAnalysis[] {
    return this.analyses.filter((analysis): analysis is PrintAnalysis => analysis.kind === "print");
  }

  plotCards(): PlotAnalysis[] {
    return this.analyses.filter((analysis): analysis is PlotAnalysis => analysis.kind === "plot");
  }

  saveCards(): SaveAnalysis[] {
    return this.analyses.filter((analysis): analysis is SaveAnalysis => analysis.kind === "save");
  }

  probeCards(): ProbeAnalysis[] {
    return this.analyses.filter((analysis): analysis is ProbeAnalysis => analysis.kind === "probe");
  }

  measureCards(): MeasureAnalysis[] {
    return this.analyses.filter(
      (analysis): analysis is MeasureAnalysis => analysis.kind === "measure",
    );
  }

  fourCards(): FourAnalysis[] {
    return this.analyses.filter((analysis): analysis is FourAnalysis => analysis.kind === "four");
  }

  distortionCards(): DistortionAnalysis[] {
    return this.analyses.filter(
      (analysis): analysis is DistortionAnalysis => analysis.kind === "disto",
    );
  }

  poleZeroCards(): PoleZeroAnalysis[] {
    return this.analyses.filter((analysis): analysis is PoleZeroAnalysis => analysis.kind === "pz");
  }

  analysisPlan(): AnalysisPlanStep[] {
    return buildAnalysisPlan(this);
  }

  runAnalysisPlan(plan?: readonly AnalysisPlanStep[]): AnalysisExecutionResult[] {
    return runAnalysisPlan(this, plan);
  }

  selectOutputs(results?: readonly AnalysisExecutionResult[]): SelectedAnalysisOutput[] {
    return selectOutputs(this, results);
  }

  measureResults(results?: readonly AnalysisExecutionResult[]): MeasureResult[] {
    return measureResults(this, results);
  }

  transientMethod(tran?: TranAnalysis): TransientMethod | undefined {
    if (tran?.method !== undefined) {
      return tran.method;
    }
    for (const options of this.optionsCards()) {
      const value = options.values.get("method");
      if (typeof value === "string") {
        return parseTransientMethod(value, ".options method");
      }
    }
    return undefined;
  }

  dcOpOptions(): DcOpOptions {
    const values = this.mergedOptions();
    const options: {
      maxIterations?: number;
      tolerance?: number;
      pseudoTransientConductance?: number;
      pseudoTransientSteps?: number;
      pseudoTransientMaxIterations?: number;
    } = {};
    const tolerance = optionNumber(values, ["reltol", "tol"]);
    if (tolerance !== undefined) {
      options.tolerance = tolerance;
    }
    const maxIterations = optionInteger(values, ["itl1", "maxiter", "maxiters", "maxiterations"]);
    if (maxIterations !== undefined) {
      options.maxIterations = maxIterations;
    }
    const gmin = optionNumber(values, ["gmin"]);
    if (gmin !== undefined) {
      options.pseudoTransientConductance = gmin;
    }
    const pseudoSteps = optionInteger(values, ["srcsteps", "pseudotransientsteps"]);
    if (pseudoSteps !== undefined) {
      options.pseudoTransientSteps = pseudoSteps;
    }
    const pseudoIterations = optionInteger(values, ["itl6", "pseudotransientmaxiterations"]);
    if (pseudoIterations !== undefined) {
      options.pseudoTransientMaxIterations = pseudoIterations;
    }
    return options;
  }

  adaptiveTransientOptions(tran?: TranAnalysis): AdaptiveTransientOptions {
    const values = this.mergedOptions();
    const options: {
      method?: TransientMethod;
      tolerance?: number;
      minStep?: number;
      maxStep?: number;
    } = {};
    const method = this.transientMethod(tran);
    if (method !== undefined) {
      options.method = method;
    }
    const tolerance = optionNumber(values, ["trtol", "lte", "tollte"]);
    if (tolerance !== undefined) {
      options.tolerance = tolerance;
    }
    const minStep = optionNumber(values, ["minstep", "tmin"]);
    if (minStep !== undefined) {
      options.minStep = minStep;
    }
    const maxStep = optionNumber(values, ["maxstep", "tmax"]);
    if (maxStep !== undefined) {
      options.maxStep = maxStep;
    }
    return options;
  }

  operatingTemperatureKelvin(
    temperatureIndex = 0,
    defaultTemperatureKelvin = 300.0,
  ): number {
    if (!Number.isInteger(temperatureIndex) || temperatureIndex < 0) {
      throw new NetlistParseError("temperature index must be non-negative");
    }
    const temperaturesCelsius = this.tempCards().flatMap((card) => card.temperaturesCelsius);
    if (temperaturesCelsius.length === 0) {
      return defaultTemperatureKelvin;
    }
    const temperature = temperaturesCelsius[temperatureIndex];
    if (temperature === undefined) {
      throw new NetlistParseError(`temperature index ${temperatureIndex} exceeds .temp entries`);
    }
    return temperature + 273.15;
  }

  noiseTemperatureKelvin(
    noise?: NoiseAnalysis,
    temperatureIndex = 0,
    defaultTemperatureKelvin = 300.0,
  ): number {
    if (noise?.temperatureIsExplicit === true) {
      return noise.temperature;
    }
    return this.operatingTemperatureKelvin(temperatureIndex, defaultTemperatureKelvin);
  }

  analysisTemperaturesKelvin(): readonly number[] | readonly [undefined] {
    const temperaturesKelvin = this.tempCards()
      .flatMap((card) => card.temperaturesCelsius)
      .map((temperature) => temperature + 273.15);
    if (temperaturesKelvin.length === 0) {
      return [undefined];
    }
    if (temperaturesKelvin.some((temperature) => !Number.isFinite(temperature) || temperature <= 0.0)) {
      throw new NetlistParseError(".temp values must convert to finite positive Kelvin temperatures");
    }
    return temperaturesKelvin;
  }

  private mergedOptions(): Map<string, OptionValue> {
    const values = new Map<string, OptionValue>();
    for (const options of this.optionsCards()) {
      for (const [key, value] of options.values) {
        values.set(key, value);
      }
    }
    return values;
  }
}

function optionNumber(
  values: ReadonlyMap<string, OptionValue>,
  keys: readonly string[],
): number | undefined {
  for (const key of keys) {
    const value = values.get(key);
    if (typeof value === "number") {
      return value;
    }
  }
  return undefined;
}

function optionInteger(
  values: ReadonlyMap<string, OptionValue>,
  keys: readonly string[],
): number | undefined {
  const value = optionNumber(values, keys);
  return value === undefined ? undefined : Math.trunc(value);
}

interface Statement {
  readonly lineNumber: number;
  readonly fields: string[];
}

interface LogicalCard {
  readonly lineNumber: number;
  readonly text: string;
}

interface SubcktDefinition {
  readonly name: string;
  readonly pins: string[];
  readonly body: Statement[];
  readonly lineNumber: number;
}

interface SourceSpec {
  readonly dcValue: number;
  readonly waveform?: Waveform;
  readonly ac?: {
    readonly magnitude: number;
    readonly phaseDegrees: number;
  };
}

/*
 * A deck is untrusted input, and a few short cards can ask for unlimited work:
 * `.dc V1 0 1 1p` is 10^12 solves, and thirty nested subcircuits that each
 * instantiate the next one twice are 2^30 parts. These limits are checked
 * before the work starts (CWE-400, CWE-770, CWE-776).
 */
const MAX_SWEEP_POINTS = 1_000_000;
const MAX_STEP_CARDS = 100;
/*
 * Each analysis card is solved again for every step run and temperature, and
 * the engine reads the whole list once per card, so cost grows with its square.
 * A hand-written deck has a handful.
 */
const MAX_ANALYSIS_CARDS = 100;
/*
 * Cards and `write` lines that copy or scan the results. A run usually writes
 * one or two files and prints a few dozen vectors.
 */
const MAX_OUTPUT_CARDS = 100;
const MAX_OUTPUT_PROBES = 1_000;
const MAX_WRITE_MARKERS = 16;
const MAX_WRITE_PROBES = 100;
const MAX_STEP_RUNS = 10_000;
const MAX_SUBCIRCUIT_DEPTH = 100;
const MAX_SUBCIRCUIT_INSTANCES = 100_000;

/*
 * Instances alone do not bound memory: one subcircuit of 3,000 parts used
 * 1,000 times is 3,000,000 parts. The solver is meant for circuits of at most
 * some thousands of nodes, so 100,000 parts leaves a wide margin and costs a
 * few tens of megabytes. Long names multiply the same way, so the text that
 * expansion produces is bounded too.
 */
const MAX_CIRCUIT_ELEMENTS = 100_000;
const MAX_EXPANDED_CHARACTERS = 50_000_000;

/*
 * Limits on the deck as a whole, because per-card limits multiply:
 *
 *     analysis points = step runs x temperatures x (points of every analysis)
 *     elements built  = step runs x temperatures x elements
 *
 *     values kept     = analysis points x (elements x (1 + write markers)
 *                       + probes written, printed or in .four + .measure cards)
 *
 * Every point is kept in the result and rendered again by `run --json`. On a
 * two-element circuit 100,000 points peak near 650 MB that way, and a million
 * do not fit in 3 GB. A point also grows with the circuit, hence the product.
 */
const MAX_RESULT_VALUES = 5_000_000;
const MAX_RUN_ELEMENTS = 10_000_000;

/** Frequencies outside this range make the sweep loop stop advancing. */
const MIN_FREQUENCY_HZ = 1e-300;
const MAX_FREQUENCY_HZ = 1e300;

/** What one parse has built so far. */
interface ParseBudget {
  instances: number;
  elements: number;
  characters: number;
  noisePoints: number;
  analysisCards: number;
  outputCards: number;
  outputProbes: number;
}

/**
 * The limits in force. They come only from the argument: nothing is read from
 * the environment or from shared state.
 */
function resolveLimits(limits: NetlistLimits): Required<NetlistLimits> {
  const resolved = {} as Record<keyof NetlistLimits, number>;
  for (const name of Object.keys(LIMIT_RANGES) as (keyof NetlistLimits)[]) {
    const { standard, ceiling } = LIMIT_RANGES[name];
    const value = Object.hasOwn(limits, name) ? limits[name] : undefined;
    if (value !== undefined && (!Number.isInteger(value) || value < 1 || value > ceiling)) {
      throw new NetlistLimitError(
        `${name} must be a whole number from 1 to ${ceiling}, got ${String(value)}`,
      );
    }
    resolved[name] = value ?? standard;
  }
  return resolved;
}

/** Like {@link requireAtMost}, for a limit the caller may set. */
function requireWithin(count: number, limit: number, what: string): void {
  if (count > limit) {
    throw new NetlistLimitError(`${what} exceeds the limit of ${limit}`);
  }
}

/**
 * Call `visit` for every string inside a parsed value. Elements, cards and
 * models are plain data, so this finds every name they carry, whatever kind of
 * object holds it.
 */
function forEachString(value: unknown, visit: (text: string) => void): void {
  if (typeof value === "string") {
    visit(value);
  } else if (Array.isArray(value)) {
    for (const item of value) forEachString(item, visit);
  } else if (typeof value === "object" && value !== null) {
    for (const item of Object.values(value)) forEachString(item, visit);
  }
}

/** Names are repeated in every result record, so each one is short. */
function requireShortNames(parsed: ParsedNetlist, limits: Required<NetlistLimits>): void {
  const check = (text: string) => requireWithin(text.length, limits.nameLength, "name length");
  forEachString(parsed.circuit.elements(), check);
  forEachString(parsed.analyses, check);
  forEachString([...parsed.models.values()], check);
  forEachString([...parsed.parameters.keys()], check);
  for (const line of [...parsed.control.writes, ...parsed.control.options]) {
    requireWithin(line.length, limits.controlLineLength, "control line length");
  }
  // The word after `write` or `wrdata` is a file name.
  for (const line of parsed.control.writes) check(line.split(" ")[1]!);
}

/** How long `text` is once written into JSON: a control character takes six. */
function jsonLength(text: string): number {
  return JSON.stringify(text).length - 2;
}

/** Room for the quotes, colon, comma and number beside a name in `stepValues`. */
const STEP_VALUE_CHARACTERS = 32;

/**
 * Upper estimate of the characters of names one run puts in the results: every
 * column header of every record, the marker lines repeated on each file, and
 * the `stepValues` object, which is written out again in every entry of the
 * run.
 */
function outputCharacters(
  parsed: ParsedNetlist,
  points: number,
  analyses: number,
  steppedNames: readonly string[],
): number {
  const columns = new Set<string>();
  forEachString(parsed.circuit.elements(), (text) => columns.add(text));
  let columnCharacters = 0;
  for (const name of columns) columnCharacters += jsonLength(name);
  let selected = 0;
  forEachString(parsed.analyses, (text) => {
    selected += jsonLength(text);
  });
  for (const name of parsed.parameters.keys()) selected += jsonLength(name);
  const { writes, options } = parsed.control;
  const writeCharacters = writes.reduce((sum, line) => sum + jsonLength(line), 0);
  const optionCharacters = options.reduce((sum, line) => sum + jsonLength(line), 0);
  const perPoint = columnCharacters * (1 + writes.length) + selected + writeCharacters;
  const perAnalysis = 3 * writeCharacters + writes.length * optionCharacters;
  // Each analysis has its records, its selected output and one file per write
  // line; each `.measure` card has one record per analysis at most.
  const stepValuesCharacters = steppedNames.reduce(
    (sum, name) => sum + jsonLength(name) + STEP_VALUE_CHARACTERS,
    0,
  );
  const measureCards = parsed.analyses.filter((card) => card.kind === "measure").length;
  const stepValuesCopies = analyses * (2 + writes.length) + measureCards;
  return points * perPoint + analyses * perAnalysis + stepValuesCharacters * stepValuesCopies;
}

function requireAtMost(count: number, limit: number, what: string): void {
  if (count > limit) {
    throw new NetlistParseError(`${what} exceeds the limit of ${limit}`);
  }
}

/** Points in one `.dc` axis. Non-finite bounds are left for the engine to report. */
function dcAxisPoints(start: number, stop: number, step: number): number {
  if (![start, stop, step].every(Number.isFinite) || step === 0) return 1;
  // A step too small to change the value would sweep for ever.
  if (start + step === start || (stop !== 0 && stop + step === stop)) {
    throw new NetlistParseError(".dc step is too small to advance the sweep");
  }
  return Math.floor(Math.abs((stop - start) / step)) + 1;
}

/** Points in a transient run. Invalid bounds are left for the engine to report. */
function tranPoints(timeStep: number, stopTime: number): number {
  const steps = timeStep > 0 ? stopTime / timeStep : 0;
  return Number.isNaN(steps) ? 1 : Math.floor(Math.max(0, steps)) + 1;
}

/** Points in a frequency sweep: `dec` counts per decade, `oct` per octave. */
function frequencyPoints(
  mode: string,
  points: number,
  startHz: number,
  stopHz: number,
  what: string,
): number {
  // The point count alone is bounded too: with start == stop a huge one gives
  // a ratio of exactly 1, and the loop never leaves the first frequency.
  requireAtMost(points, MAX_SWEEP_POINTS, what);
  if (mode === "lin") return points;
  // Non-positive or reversed bounds are left for the engine to report.
  if (startHz <= 0 || stopHz < startHz) return 1;
  if (stopHz === Infinity) requireAtMost(stopHz, MAX_SWEEP_POINTS, what);
  if (!(startHz >= MIN_FREQUENCY_HZ && stopHz <= MAX_FREQUENCY_HZ)) {
    throw new NetlistParseError(
      `frequencies must be between ${MIN_FREQUENCY_HZ} and ${MAX_FREQUENCY_HZ} Hz`,
    );
  }
  const spans = mode === "oct" ? Math.log2(stopHz / startHz) : Math.log10(stopHz / startHz);
  return Math.floor(Math.max(0, points * spans)) + 1;
}

/** An upper estimate of the solutions one analysis produces. */
function analysisPoints(analysis: Analysis, elements: number): number {
  switch (analysis.kind) {
    case "dc": {
      const inner = dcAxisPoints(analysis.start, analysis.stop, analysis.step);
      return analysis.secondarySourceName === undefined
        ? inner
        : inner * dcAxisPoints(analysis.secondaryStart!, analysis.secondaryStop!, analysis.secondaryStep!);
    }
    case "tran":
      return tranPoints(analysis.timeStep, analysis.stopTime);
    case "ac":
      return frequencyPoints(
        analysis.mode, analysis.points, analysis.startHz, analysis.stopHz, ".ac point count",
      );
    case "noise":
      return Math.max(1, analysis.frequenciesHz.length);
    case "sens":
      // One perturbed solve per element.
      return Math.max(1, elements);
    default:
      return 1;
  }
}

const VALUE_RE = /^\s*([+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)([a-zA-Z]*)\s*$/;
const SUFFIXES = new Map<string, number>([
  ["t", 1.0e12],
  ["g", 1.0e9],
  ["meg", 1.0e6],
  ["k", 1.0e3],
  ["", 1.0],
  ["m", 1.0e-3],
  ["u", 1.0e-6],
  ["n", 1.0e-9],
  ["p", 1.0e-12],
  ["f", 1.0e-15],
]);

export function parseNetlist(text: string, limits: NetlistLimits = {}): ParsedNetlist {
  return parseNetlistWithParameters(text, new Map(), true, resolveLimits(limits));
}

function parseNetlistWithParameters(
  text: string,
  parameterOverrides: ReadonlyMap<string, number>,
  captureSteps: boolean,
  limits: Required<NetlistLimits>,
): ParsedNetlist {
  const { parameters, stepCards, tableParameters } = parameterControls(text);
  for (const stepCard of stepCards) {
    if (!parameters.has(stepCard.parameter)) {
      parameters.set(stepCard.parameter, stepCard.values[0]!);
    }
  }
  for (const [name, value] of parameterOverrides) {
    parameters.set(name.toLowerCase(), value);
  }
  resolveTableParameters(tableParameters, parameters);
  const materializedText = materializeParameterText(text, parameters);
  const circuit = new Circuit();
  const analyses: Analysis[] = [];
  const models = new Map<string, ModelCard>();
  const statements: Statement[] = [];
  const subckts = new Map<string, SubcktDefinition>();
  let currentSubckt: SubcktDefinition | undefined;
  const { title, cards } = berkeleyLogicalCards(withoutControlBlocks(materializedText));

  let fields: string[];
  for (const card of cards) {
    try {
      fields = splitFields(card.text);
    } catch (error) {
      throw lineError(card.lineNumber, error);
    }
    if (fields.length === 0) {
      continue;
    }
    const head = fields[0];
    const headLower = head.toLowerCase();

    try {
      if (currentSubckt !== undefined) {
        if (headLower === ".ends") {
          finishSubckt(currentSubckt, fields);
          subckts.set(currentSubckt.name.toLowerCase(), currentSubckt);
          currentSubckt = undefined;
        } else if (headLower === ".subckt") {
          throw new NetlistParseError("nested .subckt definitions are not supported");
        } else {
          currentSubckt.body.push({ lineNumber: card.lineNumber, fields });
        }
        continue;
      }
      if (headLower === ".subckt") {
        currentSubckt = startSubckt(fields, card.lineNumber, subckts);
        continue;
      }
      if (headLower === ".ends") {
        throw new NetlistParseError(".ends without matching .subckt");
      }
    } catch (error) {
      throw lineError(card.lineNumber, error);
    }

    if (headLower === ".end") {
      break;
    }
    statements.push({ lineNumber: card.lineNumber, fields });
  }

  if (currentSubckt !== undefined) {
    throw new NetlistParseError(
      `line ${currentSubckt.lineNumber}: .subckt ${JSON.stringify(currentSubckt.name)} is missing .ends`,
    );
  }

  for (const statement of statements) {
    if (statement.fields[0].toLowerCase() !== ".model") {
      continue;
    }
    try {
      const model = parseModelCard(statement.fields);
      const key = model.name.toLowerCase();
      if (models.has(key)) {
        throw new NetlistParseError(`duplicate .model definition ${JSON.stringify(model.name)}`);
      }
      models.set(key, model);
    } catch (error) {
      throw lineError(statement.lineNumber, error);
    }
  }

  // Shared by every card, so the limits are on the whole deck.
  const budget: ParseBudget = {
    instances: 0, elements: 0, characters: 0, noisePoints: 0,
    analysisCards: 0, outputCards: 0, outputProbes: 0,
  };
  for (const statement of statements) {
    try {
      if (statement.fields[0].toLowerCase() === ".model") {
        continue;
      }
      if (statement.fields[0].startsWith(".")) {
        const card = parseDirective(statement.fields, budget);
        countCard(card, budget);
        analyses.push(card);
      } else if (statement.fields[0].toUpperCase().startsWith("X")) {
        for (const element of expandSubcktInstance(statement.fields, subckts, [], models, budget)) {
          circuit.add(element);
        }
      } else {
        budget.elements += 1;
        requireAtMost(budget.elements, MAX_CIRCUIT_ELEMENTS, "circuit element count");
        circuit.add(parseElement(statement.fields, models));
      }
    } catch (error) {
      throw lineError(statement.lineNumber, error);
    }
  }
  validateMutualInductors(circuit);
  validateTransmissionLines(circuit);

  const control = controlOutputs(materializedText);
  requireAtMost(control.writes.length, MAX_WRITE_MARKERS, "write marker count");
  requireAtMost(control.options.length, MAX_WRITE_MARKERS, "rawfile option count");
  requireAtMost(writeProbes(control), MAX_WRITE_PROBES, "probe count of write markers");

  const parsed = new ParsedNetlist(
    circuit, analyses, models, title, text, parameters, captureSteps ? stepCards : [], control,
    budget.instances, budget.characters,
  );
  requireShortNames(parsed, limits);
  return parsed;
}

function countCard(card: Analysis, budget: ParseBudget): void {
  if (analysisPlanStep(0, card) !== undefined) {
    budget.analysisCards += 1;
    requireAtMost(budget.analysisCards, MAX_ANALYSIS_CARDS, "analysis card count");
  } else if (
    card.kind === "print" || card.kind === "plot" || card.kind === "save" || card.kind === "probe" ||
    card.kind === "measure" || card.kind === "four"
  ) {
    budget.outputCards += 1;
    budget.outputProbes += card.kind === "measure" ? 1 : card.probes.length;
    requireAtMost(budget.outputCards, MAX_OUTPUT_CARDS, "output card count");
    requireAtMost(budget.outputProbes, MAX_OUTPUT_PROBES, "output probe count");
  }
}

/** Probes named by `write` and `wrdata` lines: the words after the file name. */
function writeProbes(control: ControlOutputs): number {
  return control.writes.reduce((sum, line) => sum + line.split(" ").length - 2, 0);
}

function parameterControls(text: string): {
  parameters: Map<string, number>;
  stepCards: StepCard[];
  tableParameters: TableParameter[];
} {
  const parameters = new Map<string, number>();
  const stepCards: StepCard[] = [];
  const tableParameters: TableParameter[] = [];
  const { cards } = berkeleyLogicalCards(withoutControlBlocks(text));
  for (const card of cards) {
    const fields = splitFields(card.text);
    if (fields.length === 0) {
      continue;
    }
    try {
      if (fields[0]!.toLowerCase() === ".param") {
        parseParameterCard(card.text, fields, parameters, tableParameters);
      } else if (fields[0]!.toLowerCase() === ".step") {
        addStepCard(stepCards, parseStepCard(fields));
      }
    } catch (error) {
      throw lineError(card.lineNumber, error);
    }
  }
  controlParameterStepCards(text, parameters, stepCards);
  return { parameters, stepCards, tableParameters };
}

function controlParameterStepCards(
  text: string,
  parameters: ReadonlyMap<string, number>,
  cards: StepCard[],
): void {
  let block: string[] = [];
  let inControl = false;
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!inControl) {
      if (line.toLowerCase() === ".control") {
        inControl = true;
        block = [];
      }
      continue;
    }
    if (line.toLowerCase() === ".endc") {
      controlParameterStepCardsInBlock(block, parameters, cards);
      inControl = false;
    } else {
      block.push(line);
    }
  }
}

function controlParameterStepCardsInBlock(
  block: readonly string[],
  parameters: ReadonlyMap<string, number>,
  cards: StepCard[],
): void {
  for (let index = 0; index < block.length; index++) {
    const fields = splitFields(block[index]!);
    if (fields.length < 3 || fields[0]!.replace(/^\./, "").toLowerCase() !== "foreach") {
      continue;
    }
    const tail = block.slice(index + 1);
    const assignmentIndex = tail.findIndex((line) => /^\.?alterparam\s/i.test(line));
    if (assignmentIndex === -1) {
      throw new NetlistParseError(".control foreach parameter runs require alterparam followed by reset and run");
    }
    const resetOffset = tail.slice(assignmentIndex + 1).findIndex((line) => line.replace(/^\./, "").toLowerCase() === "reset");
    const resetIndex = resetOffset === -1 ? -1 : assignmentIndex + resetOffset + 1;
    if (resetIndex === -1 || !tail.slice(resetIndex + 1).some((line) => line.replace(/^\./, "").toLowerCase() === "run")) {
      throw new NetlistParseError(".control foreach parameter runs require alterparam followed by reset and run");
    }
    const assignment = tail[assignmentIndex]!;
    const expression = assignment.replace(/^\.?alterparam\s+/i, "");
    const [name, value] = expression.split("=", 2).map((part) => part.trim());
    if (name === undefined || value === undefined) {
      throw new NetlistParseError(".control alterparam requires NAME=$foreach_variable");
    }
    if (value.replace(/^\$/, "") !== fields[1]!) {
      throw new NetlistParseError(".control alterparam must use its enclosing foreach variable");
    }
    const parameter = parameterName(name);
    if (!parameters.has(parameter)) {
      throw new NetlistParseError(`.control alterparam target ${JSON.stringify(parameter)} is not a top-level .param`);
    }
    addStepCard(cards, { parameter, values: fields.slice(2).map(parseValue) });
  }
}

/** Runs multiply with every card, so the product is checked as each arrives. */
function addStepCard(cards: StepCard[], card: StepCard): void {
  cards.push(card);
  requireAtMost(cards.length, MAX_STEP_CARDS, ".step card count");
  requireStepRuns(cards);
}

/** The number of runs the `.step` cards ask for, if that many are allowed. */
function requireStepRuns(cards: readonly StepCard[]): number {
  const runs = cards.reduce((product, card) => product * card.values.length, 1);
  requireAtMost(runs, MAX_STEP_RUNS, ".step run count");
  return runs;
}

function parseParameterCard(
  card: string,
  fields: readonly string[],
  parameters: Map<string, number>,
  tableParameters: TableParameter[],
): void {
  if (parseTableParameterCard(card, parameters, tableParameters)) {
    return;
  }
  requireMinFields(fields, 2, ".param");
  for (let index = 1; index < fields.length;) {
    let name: string;
    let value: string;
    const assignment = fields[index]!.split("=", 2);
    if (assignment.length === 2) {
      [name, value] = assignment as [string, string];
      index += 1;
    } else {
      if (index + 1 >= fields.length) {
        throw new NetlistParseError(".param expects NAME VALUE or NAME=VALUE");
      }
      name = fields[index]!;
      value = fields[index + 1]!;
      index += 2;
    }
    const normalized = parameterName(name);
    if (parameters.has(normalized)) {
      throw new NetlistParseError(`duplicate .param definition ${JSON.stringify(name)}`);
    }
    parameters.set(normalized, parseValue(value));
  }
}

function parseTableParameterCard(
  card: string,
  parameters: ReadonlyMap<string, number>,
  tableParameters: TableParameter[],
): boolean {
  const match = /^\.param\s+([A-Za-z_][A-Za-z0-9_]*)\s*=\s*table\s*\((.*)\)\s*$/i.exec(card.trim());
  if (match === null) {
    return false;
  }
  const parameter = parameterName(match[1]!);
  if (parameters.has(parameter) || tableParameters.some((table) => table.parameter === parameter)) {
    throw new NetlistParseError(`duplicate .param definition ${JSON.stringify(match[1])}`);
  }
  const values = match[2]!.split(",").map((value) => value.trim());
  if (values.length < 3 || values.length % 2 === 0) {
    throw new NetlistParseError(".param table requires a selector and key/value pairs");
  }
  tableParameters.push({
    parameter,
    selector: parameterName(values[0]!),
    entries: values.slice(1).reduce<readonly (readonly [number, number])[]>((entries, _value, index, source) => (
      index % 2 === 0 ? [...entries, [parseValue(source[index]!), parseValue(source[index + 1]!)] as const] : entries
    ), []),
  });
  return true;
}

function resolveTableParameters(
  tableParameters: readonly TableParameter[],
  parameters: Map<string, number>,
): void {
  for (const table of tableParameters) {
    const selector = parameters.get(table.selector);
    if (selector === undefined) {
      throw new NetlistParseError(`.param table selector ${JSON.stringify(table.selector)} is not a numeric parameter`);
    }
    const tolerance = Math.max(Math.abs(selector), 1) * 1e-12;
    const entry = table.entries.find(([key]) => Math.abs(selector - key) <= tolerance);
    if (entry === undefined) {
      throw new NetlistParseError(`.param table has no value for selector ${JSON.stringify(table.selector)}=${selector}`);
    }
    parameters.set(table.parameter, entry[1]);
  }
}

function parseStepCard(fields: readonly string[]): StepCard {
  requireMinFields(fields, 4, ".step");
  if (fields[1]!.toLowerCase() !== "param") {
    throw new NetlistParseError("LTspice v1 supports only .step param NAME ...");
  }
  const parameter = parameterName(fields[2]!);
  if (fields[3]!.toLowerCase() === "list") {
    if (fields.length < 5) {
      throw new NetlistParseError(".step param NAME list requires at least one value");
    }
    return { parameter, values: fields.slice(4).map(parseValue) };
  }
  requireFields(fields, 6, ".step param NAME START STOP INCREMENT");
  const start = parseValue(fields[3]!);
  const stop = parseValue(fields[4]!);
  const increment = parseValue(fields[5]!);
  if (![start, stop, increment].every(Number.isFinite)) {
    throw new NetlistParseError(".step param start, stop and increment must be finite");
  }
  if (increment === 0) {
    throw new NetlistParseError(".step param increment must be non-zero");
  }
  if ((stop - start) * increment < 0) {
    throw new NetlistParseError(".step param increment does not reach the stop value");
  }
  if (start + increment === start || (stop !== 0 && stop + increment === stop)) {
    throw new NetlistParseError(".step param increment is too small to advance the sweep");
  }
  // The count is fixed before the loop, which therefore always ends. The 1e-9
  // keeps a stop value that rounding left a hair short.
  const count = Math.floor((stop - start) / increment + 1e-9) + 1;
  requireAtMost(count, MAX_STEP_RUNS, ".step value count");
  return {
    parameter,
    values: Array.from({ length: count }, (_value, index) => start + index * increment),
  };
}

function parameterName(name: string): string {
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
    throw new NetlistParseError(`invalid parameter name ${JSON.stringify(name)}`);
  }
  return name.toLowerCase();
}

function materializeParameterText(text: string, parameters: ReadonlyMap<string, number>): string {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  return lines
    .map((line) => {
      const source = line.split(";", 1)[0]!.trim();
      const head = source.split(/\s+/, 1)[0]?.toLowerCase();
      if (head === ".param" || head === ".step") {
        return line.endsWith("\n") ? "\n" : "";
      }
      return line.replace(/\{([A-Za-z_][A-Za-z0-9_]*)\}/g, (_match, name: string) => {
      const value = parameters.get(name.toLowerCase());
      if (value === undefined) {
        throw new NetlistParseError(`unknown parameter ${JSON.stringify(name)}`);
      }
      return value.toPrecision(15);
      });
    })
    .join("");
}

function withoutControlBlocks(text: string): string {
  let inControl = false;
  return text.split("\n").map((line) => {
    const head = line.trim().toLowerCase();
    if (inControl) {
      if (head === ".endc") {
        inControl = false;
      }
      return "";
    }
    if (head === ".control") {
      inControl = true;
      return "";
    }
    return line;
  }).join("\n");
}

export const parse = parseNetlist;

export function buildAnalysisPlan(parsed: ParsedNetlist): AnalysisPlanStep[] {
  return parsed.analyses.flatMap((analysis, index): AnalysisPlanStep[] => {
    const step = analysisPlanStep(index, analysis);
    return step === undefined ? [] : [step];
  });
}

export function runAnalysisPlan(
  parsed: ParsedNetlist,
  plan: readonly AnalysisPlanStep[] = buildAnalysisPlan(parsed),
  limits: NetlistLimits = {},
): AnalysisExecutionResult[] {
  const resolved = resolveLimits(limits);
  // A caller may hand in any plan, so it is held to the same cap.
  requireAtMost(plan.length, MAX_ANALYSIS_CARDS, "analysis card count");
  if (parsed.stepCards.length > 0) {
    // Counted before any run is listed: the list itself costs time and memory.
    const runs = requireStepRuns(parsed.stepCards);
    // Stepping changes values, never the number of elements, so this much of
    // the element total is known before anything is read again.
    requireAtMost(
      runs * (parsed.circuit.elements().length + parsed.subcircuitInstances),
      MAX_RUN_ELEMENTS,
      "total element count over all runs",
    );
    // Every run reads the whole deck again, comments and option lines
    // included, and expands every subcircuit again, so that work is bounded
    // before it starts.
    const reparseCost = (deck: ParsedNetlist) => (
      parsed.sourceText.length + deck.expandedCharacters + deck.subcircuitInstances
    );
    const requireReparse = (characters: number) => requireWithin(
      characters,
      resolved.reparsedCharacters,
      "expanded and deck characters times .step runs",
    );
    requireReparse(runs * reparseCost(parsed));
    const combinations = stepValueCombinations(parsed.stepCards);
    const steppedNames = [...new Set(parsed.stepCards.map((card) => card.parameter))];
    const materialize = (stepValues: ReadonlyMap<string, number>) => (
      parseNetlistWithParameters(parsed.sourceText, stepValues, false, resolved)
    );
    // Stepped parameters can change point counts, so every run is costed
    // before the first one is solved.
    const budget: DeckBudget = { points: 0, elements: 0, values: 0, characters: 0 };
    // A stepped value can also name a different subcircuit, so each run adds
    // what it really expanded.
    let reparsed = 0;
    let instances = 0;
    for (const stepValues of combinations) {
      const materialized = materialize(stepValues);
      reparsed += reparseCost(materialized);
      requireReparse(reparsed);
      instances += materialized.circuit.elements().length + materialized.subcircuitInstances;
      requireAtMost(instances, MAX_RUN_ELEMENTS, "total element count over all runs");
      spendDeckBudget(budget, materialized, buildAnalysisPlan(materialized), resolved, steppedNames);
    }
    return combinations.flatMap((stepValues) => {
      const materialized = materialize(stepValues);
      return runAnalysisPlan(materialized, undefined, limits).map((result) => ({ ...result, stepValues }));
    });
  }
  spendDeckBudget({ points: 0, elements: 0, values: 0, characters: 0 }, parsed, plan, resolved);
  return parsed.analysisTemperaturesKelvin().flatMap((temperatureKelvin) => {
    const circuit = temperatureKelvin === undefined
      ? parsed.circuit
      : circuitAtTemperature(parsed.circuit, temperatureKelvin);
    return plan.map((step) => ({
      index: step.index,
      kind: step.kind,
      analysis: step.analysis,
      result: executeAnalysisStep(parsed, step, circuit, temperatureKelvin),
      ...(temperatureKelvin === undefined ? {} : { temperatureKelvin }),
    }));
  });
}

/** What the runs of a deck cost so far. */
interface DeckBudget {
  points: number;
  elements: number;
  values: number;
  characters: number;
}

/** Adds one run of the deck to `budget`, or refuses it. */
function spendDeckBudget(
  budget: DeckBudget,
  parsed: ParsedNetlist,
  plan: readonly AnalysisPlanStep[],
  limits: Required<NetlistLimits>,
  steppedNames: readonly string[] = [],
): void {
  const temperatures = parsed.analysisTemperaturesKelvin().length;
  const elements = parsed.circuit.elements().length;
  const points = plan.reduce((sum, step) => sum + analysisPoints(step.analysis, elements), 0);
  budget.points += temperatures * Math.max(1, points);
  // Each write marker copies the result table; the other outputs add columns or
  // another pass over it.
  const perPoint = elements * (1 + parsed.control.writes.length) +
    writeProbes(parsed.control) +
    parsed.analyses.reduce((sum, card) => (
      card.kind === "measure"
        ? sum + 1
        : card.kind === "print" || card.kind === "plot" || card.kind === "save" ||
            card.kind === "probe" || card.kind === "four"
          ? sum + card.probes.length
          : sum
    ), 0);
  budget.values += temperatures * points * perPoint;
  budget.elements += temperatures * elements;
  requireAtMost(budget.points, limits.totalAnalysisPoints, "total analysis point count of the deck");
  requireAtMost(budget.elements, MAX_RUN_ELEMENTS, "total element count over all runs");
  requireAtMost(budget.values, MAX_RESULT_VALUES, "analysis points times values kept per point");
  budget.characters += temperatures * outputCharacters(parsed, points, plan.length, steppedNames);
  requireWithin(budget.characters, limits.outputCharacters, "estimated characters of names in the results");
}

function stepValueCombinations(stepCards: readonly StepCard[]): Map<string, number>[] {
  const runs = requireStepRuns(stepCards);
  // Run `n` is `n` written in mixed radix, the last card turning fastest. Each
  // Map is built once, not copied card by card.
  return Array.from({ length: runs }, (_, run) => {
    let stride = runs;
    return new Map(stepCards.map((card): [string, number] => {
      stride /= card.values.length;
      return [card.parameter, card.values[Math.floor(run / stride) % card.values.length]!];
    }));
  });
}

export function runNetlist(text: string, limits: NetlistLimits = {}): AnalysisExecutionResult[] {
  return runAnalysisPlan(parseNetlist(text, limits), undefined, limits);
}

export const CLI_RESULT_SCHEMA_VERSION = 3;
export const CLI_INSPECTION_SCHEMA_VERSION = 1;
export const CLI_ERROR_CODE = "SPICE_CLI_ERROR";

/**
 * `run`, with the host's `RangeError` for a string or array it cannot hold
 * turned into a {@link NetlistLimitError}. The estimates above should refuse
 * such a deck first; this is for what they miss.
 */
function refuseOversize<T>(run: () => T): T {
  try {
    return run();
  } catch (error) {
    if (error instanceof RangeError) {
      throw new NetlistLimitError(`the results are too large to build: ${error.message}`);
    }
    throw error;
  }
}

export function runNetlistJson(
  text: string,
  limits: NetlistLimits = {},
  stringify: (value: unknown) => string = JSON.stringify,
): string {
  return refuseOversize(() => netlistJson(text, limits, stringify));
}

function netlistJson(
  text: string,
  limits: NetlistLimits,
  stringify: (value: unknown) => string,
): string {
  const resolved = resolveLimits(limits);
  const parsed = parseNetlist(text, limits);
  const plan = buildAnalysisPlan(parsed);
  // With no analysis card the engine would run one of its own.
  if (plan.length === 0) {
    throw new NetlistParseError("deck execution plan did not match the parser analysis plan");
  }
  const parserResults = runAnalysisPlan(parsed, plan, limits);
  const rawfiles: Record<string, unknown>[] = [];
  const wrdata: Record<string, unknown>[] = [];
  // One step run is materialised at a time.
  const stepRuns: readonly (ReadonlyMap<string, number> | undefined)[] = parsed.stepCards.length === 0
    ? [undefined]
    : stepValueCombinations(parsed.stepCards);
  const analyses = stepRuns.flatMap((stepValues) => {
    const materialized = stepValues === undefined
      ? parsed
      : parseNetlistWithParameters(parsed.sourceText, stepValues, false, resolved);
    const deck = engineDeck(materialized.analyses, materialized.control);
    return materialized.analysisTemperaturesKelvin().flatMap((temperatureKelvin) => {
    const circuit = temperatureKelvin === undefined
      ? materialized.circuit
      : circuitAtTemperature(materialized.circuit, temperatureKelvin);
    const execution = runDeck(circuit, deck);
    if (execution.executions.length !== plan.length) {
      throw new NetlistParseError("deck execution plan did not match the parser analysis plan");
    }
    return execution.executions.map((item, index) => {
      const step = plan[index]!;
      rawfiles.push(...cliRawfileArtifacts(step, item, temperatureKelvin, stepValues));
      wrdata.push(...cliWrdataArtifacts(step, item, temperatureKelvin, stepValues));
      return {
        index: step.index,
        kind: step.kind,
        temperatureKelvin: temperatureKelvin ?? null,
        ...(stepValues === undefined ? {} : { stepValues: Object.fromEntries(stepValues) }),
        records: cliTableRecords(item.plan.analysis, item.table),
      };
    });
    });
  });
  return `${stringify(canonicalJson({
    schemaVersion: CLI_RESULT_SCHEMA_VERSION,
    title: parsed.title ?? null,
    analyses,
    outputs: cliOutputArtifacts(selectOutputs(parsed, parserResults)),
    measures: cliMeasureArtifacts(measureResults(parsed, parserResults)),
    rawfiles,
    wrdata,
  }))}\n`;
}

export function inspectNetlistJson(text: string, limits: NetlistLimits = {}): string {
  const parsed = parseNetlist(text, limits);
  return `${JSON.stringify(canonicalJson({
    schemaVersion: CLI_INSPECTION_SCHEMA_VERSION,
    title: parsed.title ?? null,
    analyses: buildAnalysisPlan(parsed).map((step) => ({ index: step.index, kind: step.kind })),
  }))}\n`;
}

function cliTableRecords(analysis: string, table: string): unknown {
  const records = JSON.parse(formatDeckTableJson(table)) as Record<string, string>[];
  return analysis === "tran"
    ? records
      .filter((record) => record.Time !== "0.000000e+00")
      .map((record, index) => ({ ...record, Index: String(index) }))
    : records;
}

function cliOutputArtifacts(outputs: readonly SelectedAnalysisOutput[]): readonly Record<string, unknown>[] {
  return outputs.map((output) => ({
    analysisIndex: output.index,
    analysis: output.kind,
    temperatureKelvin: output.temperatureKelvin ?? null,
    ...(output.stepValues === undefined ? {} : { stepValues: Object.fromEntries(output.stepValues) }),
    probes: output.probes.map(probeText),
    records: output.rows.map((row) => ({
      index: row.index,
      axisName: row.axisName ?? null,
      axisValue: row.axisValue ?? null,
      secondaryAxisName: row.secondaryAxisName ?? null,
      secondaryAxisValue: row.secondaryAxisValue ?? null,
      values: Object.fromEntries(
        [...row.values.entries()].map(([name, value]) => [name, cliSelectedValue(value)]),
      ),
    })),
  }));
}

function cliMeasureArtifacts(measures: readonly MeasureResult[]): readonly Record<string, unknown>[] {
  return measures.map((measure) => ({
    analysisIndex: measure.analysisIndex,
    analysis: measure.analysis,
    name: measure.name,
    operation: measure.operation,
    probe: probeText(measure.probe),
    value: measure.value,
    temperatureKelvin: measure.temperatureKelvin ?? null,
    ...(measure.stepValues === undefined ? {} : { stepValues: Object.fromEntries(measure.stepValues) }),
  }));
}

function cliRawfileArtifacts(
  step: AnalysisPlanStep,
  execution: ReturnType<typeof runDeck>["executions"][number],
  temperatureKelvin: number | undefined,
  stepValues: ReadonlyMap<string, number> | undefined,
): Record<string, unknown>[] {
  return execution.rawfileArtifacts.map((artifact) => ({
    analysisIndex: step.index,
    analysis: step.kind,
    temperatureKelvin: temperatureKelvin ?? null,
    ...(stepValues === undefined ? {} : { stepValues: Object.fromEntries(stepValues) }),
    target: artifact.target,
    marker: artifact.marker,
    probes: artifact.probes,
    matchedProbes: artifact.matchedProbes,
    unmatchedProbes: artifact.unmatchedProbes,
    options: artifact.options,
    content: artifact.rawfile,
  }));
}

function cliWrdataArtifacts(
  step: AnalysisPlanStep,
  execution: ReturnType<typeof runDeck>["executions"][number],
  temperatureKelvin: number | undefined,
  stepValues: ReadonlyMap<string, number> | undefined,
): Record<string, unknown>[] {
  return execution.wrdataArtifacts.map((artifact) => ({
    analysisIndex: step.index,
    analysis: step.kind,
    temperatureKelvin: temperatureKelvin ?? null,
    ...(stepValues === undefined ? {} : { stepValues: Object.fromEntries(stepValues) }),
    target: artifact.target,
    marker: artifact.marker,
    probes: artifact.probes,
    matchedProbes: artifact.matchedProbes,
    unmatchedProbes: artifact.unmatchedProbes,
    options: artifact.options,
    content: artifact.datafile,
  }));
}

function cliSelectedValue(value: SelectedOutputValue): number | { real: number; imag: number } {
  return typeof value === "number" ? value : { real: value.real, imag: value.imag };
}

function canonicalJson(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(canonicalJson);
  }
  if (value !== null && typeof value === "object") {
    const record = value as Record<string, unknown>;
    return Object.fromEntries(
      Object.keys(record).sort().map((key) => [key, canonicalJson(record[key])]),
    );
  }
  return value;
}

export function selectOutputs(
  parsed: ParsedNetlist,
  results: readonly AnalysisExecutionResult[] = runAnalysisPlan(parsed),
): SelectedAnalysisOutput[] {
  const selected: SelectedAnalysisOutput[] = [];
  for (const result of results) {
    if (result.kind === "tf" || result.kind === "sens" || result.kind === "noise") {
      continue;
    }
    const probes = selectedOutputProbes(parsed, result.kind);
    if (probes.length === 0) {
      continue;
    }
    selected.push({
      index: result.index,
      kind: result.kind,
      probes,
      rows: selectedOutputRows(result, probes),
      ...(result.temperatureKelvin === undefined ? {} : { temperatureKelvin: result.temperatureKelvin }),
      ...(result.stepValues === undefined ? {} : { stepValues: result.stepValues }),
    });
  }
  return selected;
}

export function measureResults(
  parsed: ParsedNetlist,
  results: readonly AnalysisExecutionResult[] = runAnalysisPlan(parsed),
): MeasureResult[] {
  return parsed.measureCards().flatMap((card) => {
    const executionsSeen = new Set<string>();
    const matching = results.filter((result) => {
      const executionKey = JSON.stringify([
        result.temperatureKelvin,
        [...(result.stepValues ?? new Map()).entries()].sort(([left], [right]) => left.localeCompare(right)),
      ]);
      if (!analysisNameMatches(card.analysis, result.kind) || executionsSeen.has(executionKey)) {
        return false;
      }
      executionsSeen.add(executionKey);
      return true;
    });
    if (matching.length === 0) {
      findMeasureExecutionResult(card, results);
    }
    return matching.map((execution) => ({
      analysisIndex: execution.index,
      analysis: card.analysis,
      name: card.name,
      operation: card.operation,
      probe: card.probe,
      value: evaluateMeasure(card, execution),
      ...(execution.temperatureKelvin === undefined ? {} : { temperatureKelvin: execution.temperatureKelvin }),
      ...(execution.stepValues === undefined ? {} : { stepValues: execution.stepValues }),
    }));
  });
}

export function parseValue(token: string): number {
  const match = VALUE_RE.exec(token);
  if (match === null) {
    throw new NetlistParseError(`expected numeric value, got ${JSON.stringify(token)}`);
  }
  const suffix = match[2].toLowerCase();
  const multiplier = SUFFIXES.get(suffix);
  if (multiplier === undefined) {
    throw new NetlistParseError(`unsupported numeric suffix ${JSON.stringify(match[2])}`);
  }
  return Number.parseFloat(match[1]) * multiplier;
}

function analysisPlanStep(index: number, analysis: Analysis): AnalysisPlanStep | undefined {
  if (
    analysis.kind === "op" ||
    analysis.kind === "tran" ||
    analysis.kind === "dc" ||
    analysis.kind === "ac" ||
    analysis.kind === "tf" ||
    analysis.kind === "sens" ||
    analysis.kind === "noise"
  ) {
    return { index, kind: analysis.kind, analysis };
  }
  return undefined;
}

function executeAnalysisStep(
  parsed: ParsedNetlist,
  step: AnalysisPlanStep,
  circuit: Circuit,
  temperatureKelvin: number | undefined,
): AnalysisResult {
  const analysis = step.analysis;
  if (analysis.kind === "op") {
    return dcOp(circuit, parsed.dcOpOptions());
  }
  if (analysis.kind === "dc") {
    if (analysis.secondarySourceName !== undefined) {
      if (
        analysis.secondaryStart === undefined ||
        analysis.secondaryStop === undefined ||
        analysis.secondaryStep === undefined
      ) {
        throw new NetlistParseError("nested .dc analysis requires complete secondary sweep bounds");
      }
      return dcSweep2d(
        circuit,
        analysis.sourceName,
        analysis.start,
        analysis.stop,
        analysis.step,
        analysis.secondarySourceName,
        analysis.secondaryStart,
        analysis.secondaryStop,
        analysis.secondaryStep,
      );
    }
    return dcSweep(
      circuit,
      analysis.sourceName,
      analysis.start,
      analysis.stop,
      analysis.step,
    );
  }
  if (analysis.kind === "ac") {
    return acSweep(
      circuit,
      analysis.startHz,
      analysis.stopHz,
      executableAcPointsPerDecade(analysis),
    );
  }
  if (analysis.kind === "tran") {
    return transient(
      circuit,
      analysis.timeStep,
      analysis.stopTime,
      parsed.transientMethod(analysis) ?? "euler",
    );
  }
  if (analysis.kind === "tf") {
    return tf(circuit, analysis.outputNode, analysis.inputSource);
  }
  if (analysis.kind === "sens") {
    return sensDc(circuit, analysis.outputNode);
  }
  if (analysis.kind === "noise") {
    return noiseAc(
      circuit,
      analysis.outputNode,
      analysis.inputSource,
      analysis.frequenciesHz.length === 0 ? undefined : analysis.frequenciesHz,
      analysis.temperatureIsExplicit === true
        ? analysis.temperature
        : temperatureKelvin ?? analysis.temperature,
    );
  }
  throw new NetlistParseError(`analysis card at index ${step.index} is not executable`);
}

function executableAcPointsPerDecade(analysis: AcAnalysis): number {
  if (analysis.mode === "dec" || analysis.mode === "log") {
    return analysis.points;
  }
  throw new NetlistParseError(
    `.ac mode ${JSON.stringify(analysis.mode)} is not executable; supported modes are "dec" and "log"`,
  );
}

function selectedOutputProbes(parsed: ParsedNetlist, kind: AnalysisKind): OutputProbe[] {
  const probes: OutputProbe[] = [];
  const seen = new Set<string>();
  const add = (newProbes: readonly OutputProbe[]) => {
    for (const probe of newProbes) {
      const key = `${probe.kind}:${probe.target.toLowerCase()}:${probe.negativeTarget?.toLowerCase() ?? ""}`;
      if (!seen.has(key)) {
        probes.push(probe);
        seen.add(key);
      }
    }
  };

  for (const card of parsed.analyses) {
    if (card.kind === "save") {
      add(card.probes);
    } else if (card.kind === "probe") {
      if (card.analysis === undefined || analysisNameMatches(card.analysis, kind)) {
        add(card.probes);
      }
    } else if (card.kind === "print" || card.kind === "plot") {
      if (analysisNameMatches(card.analysis, kind)) {
        add(card.probes);
      }
    }
  }
  return probes;
}

function analysisNameMatches(requested: string, kind: AnalysisKind): boolean {
  const aliases = new Map<string, AnalysisKind>([
    ["op", "op"],
    ["dcop", "op"],
    ["dc", "dc"],
    ["ac", "ac"],
    ["tran", "tran"],
    ["transient", "tran"],
    ["tf", "tf"],
  ]);
  return (aliases.get(requested.toLowerCase()) ?? requested.toLowerCase()) === kind;
}

function selectedOutputRows(
  execution: AnalysisExecutionResult,
  probes: readonly OutputProbe[],
): SelectedOutputRow[] {
  if (execution.kind === "op") {
    const result = execution.result as DcResult;
    return [
      {
        index: 0,
        values: selectedOutputValues(
          result.nodeVoltages,
          result.branchCurrents,
          probes,
          ".op output selection",
        ),
      },
    ];
  }
  if (execution.kind === "dc") {
    return (execution.result as readonly DcSweepPoint[]).map((point, index) => ({
      index,
      axisName: "source",
      axisValue: point.value,
      secondaryAxisName: point.secondarySourceName,
      secondaryAxisValue: point.secondaryValue,
      values: selectedOutputValues(
        point.result.nodeVoltages,
        point.result.branchCurrents,
        probes,
        ".dc output selection",
      ),
    }));
  }
  if (execution.kind === "ac") {
    return (execution.result as readonly AcPoint[]).map((point, index) => ({
      index,
      axisName: "frequency",
      axisValue: point.frequencyHz,
      values: selectedOutputValues(
        point.nodeVoltages,
        point.branchCurrents,
        probes,
        ".ac output selection",
      ),
    }));
  }
  if (execution.kind === "tf") {
    throw new NetlistParseError(".tf output selection is not yet supported");
  }
  return (execution.result as readonly TransientPoint[]).map((point, index) => ({
    index,
    axisName: "time",
    axisValue: point.time,
    values: selectedOutputValues(
      point.nodeVoltages,
      point.branchCurrents,
      probes,
      ".tran output selection",
    ),
  }));
}

function selectedOutputValues(
  nodeVoltages: ReadonlyMap<string, SelectedOutputValue>,
  branchCurrents: ReadonlyMap<string, SelectedOutputValue>,
  probes: readonly OutputProbe[],
  context: string,
): ReadonlyMap<string, SelectedOutputValue> {
  const values = new Map<string, SelectedOutputValue>();
  for (const probe of probes) {
    values.set(probeLabel(probe), probeValue(probe, nodeVoltages, branchCurrents, context));
  }
  return values;
}

function findMeasureExecutionResult(
  card: MeasureAnalysis,
  results: readonly AnalysisExecutionResult[],
): AnalysisExecutionResult {
  const result = results.find((candidate) => analysisNameMatches(card.analysis, candidate.kind));
  if (result === undefined) {
    throw new NetlistParseError(
      `.measure ${JSON.stringify(card.name)} references missing ${card.analysis} analysis`,
    );
  }
  return result;
}

function evaluateMeasure(card: MeasureAnalysis, execution: AnalysisExecutionResult): number {
  const samples = measureSamples(card, execution);
  if (samples.length === 0) {
    throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} has no samples`);
  }
  if (execution.kind === "op" && card.operation === "find") {
    if (card.at !== undefined && card.at !== 0) {
      throw new NetlistParseError(
        `.measure ${JSON.stringify(card.name)} operating-point FIND AT must be 0`,
      );
    }
    return measureNumericValue(samples[0][1]);
  }
  if (card.operation === "find") {
    if (card.at === undefined) {
      throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} FIND requires AT=<value>`);
    }
    return measureNumericValue(interpolateMeasureValue(samples, card.at, card));
  }

  const ranged = rangeMeasureSamples(samples, card);
  const values = ranged.map((sample) => measureNumericValue(sample[1]));
  if (values.length === 0) {
    throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} range has no samples`);
  }
  if (card.operation === "max") {
    return Math.max(...values);
  }
  if (card.operation === "min") {
    return Math.min(...values);
  }
  if (card.operation === "avg") {
    return averageMeasureValue(ranged);
  }
  return rmsMeasureValue(ranged);
}

type MeasureSample = readonly [number | undefined, SelectedOutputValue];

function measureSamples(card: MeasureAnalysis, execution: AnalysisExecutionResult): MeasureSample[] {
  if (execution.kind === "op") {
    const result = execution.result as DcResult;
    return [[
      undefined,
      probeValue(card.probe, result.nodeVoltages, result.branchCurrents, `.measure ${card.name}`),
    ]];
  }
  if (execution.kind === "dc") {
    return (execution.result as readonly DcSweepPoint[]).map((point) => [
      point.value,
      probeValue(
        card.probe,
        point.result.nodeVoltages,
        point.result.branchCurrents,
        `.measure ${card.name}`,
      ),
    ]);
  }
  if (execution.kind === "ac") {
    return (execution.result as readonly AcPoint[]).map((point) => [
      point.frequencyHz,
      probeValue(card.probe, point.nodeVoltages, point.branchCurrents, `.measure ${card.name}`),
    ]);
  }
  if (execution.kind === "tf") {
    throw new NetlistParseError(".measure does not yet support .tf results");
  }
  return (execution.result as readonly TransientPoint[]).map((point) => [
    point.time,
    probeValue(card.probe, point.nodeVoltages, point.branchCurrents, `.measure ${card.name}`),
  ]);
}

function rangeMeasureSamples(samples: readonly MeasureSample[], card: MeasureAnalysis): MeasureSample[] {
  if (samples.some((sample) => sample[0] === undefined)) {
    if (card.start !== undefined || card.stop !== undefined) {
      throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} range requires swept samples`);
    }
    return [...samples];
  }
  const axisSamples = [...samples]
    .filter((sample): sample is readonly [number, SelectedOutputValue] => sample[0] !== undefined)
    .sort((left, right) => left[0] - right[0]);
  const lower = card.start ?? axisSamples[0][0];
  const upper = card.stop ?? axisSamples.at(-1)![0];
  if (lower > upper) {
    throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} FROM must be <= TO`);
  }
  const ranged: MeasureSample[] = [];
  if (card.start !== undefined) {
    ranged.push([lower, interpolateMeasureValue(samples, lower, card)]);
  }
  for (const sample of axisSamples) {
    if (sample[0] >= lower && sample[0] <= upper && !axisAlreadyPresent(ranged, sample[0])) {
      ranged.push(sample);
    }
  }
  if (card.stop !== undefined && !axisAlreadyPresent(ranged, upper)) {
    ranged.push([upper, interpolateMeasureValue(samples, upper, card)]);
  }
  return ranged.sort((left, right) => (left[0] ?? Number.NEGATIVE_INFINITY) - (right[0] ?? Number.NEGATIVE_INFINITY));
}

function axisAlreadyPresent(samples: readonly MeasureSample[], axis: number): boolean {
  return samples.some((sample) => sample[0] !== undefined && Math.abs(sample[0] - axis) <= 1.0e-12);
}

function interpolateMeasureValue(
  samples: readonly MeasureSample[],
  target: number,
  card: MeasureAnalysis,
): SelectedOutputValue {
  const axisSamples = [...samples]
    .filter((sample): sample is readonly [number, SelectedOutputValue] => sample[0] !== undefined)
    .sort((left, right) => left[0] - right[0]);
  if (axisSamples.length === 0) {
    throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} AT requires swept samples`);
  }
  if (target < axisSamples[0][0] || target > axisSamples.at(-1)![0]) {
    throw new NetlistParseError(`.measure ${JSON.stringify(card.name)} AT is outside the analysis range`);
  }
  for (const [axis, value] of axisSamples) {
    if (Math.abs(axis - target) <= 1.0e-12) {
      return value;
    }
  }
  for (let index = 0; index < axisSamples.length - 1; index += 1) {
    const [leftAxis, leftValue] = axisSamples[index];
    const [rightAxis, rightValue] = axisSamples[index + 1];
    if (leftAxis <= target && target <= rightAxis) {
      const fraction = (target - leftAxis) / (rightAxis - leftAxis);
      return interpolateOutputValues(leftValue, rightValue, fraction);
    }
  }
  return axisSamples.at(-1)![1];
}

function interpolateOutputValues(
  left: SelectedOutputValue,
  right: SelectedOutputValue,
  fraction: number,
): SelectedOutputValue {
  if (isComplex(left) || isComplex(right)) {
    const leftComplex = toComplex(left);
    const rightComplex = toComplex(right);
    return {
      real: leftComplex.real + (rightComplex.real - leftComplex.real) * fraction,
      imag: leftComplex.imag + (rightComplex.imag - leftComplex.imag) * fraction,
    };
  }
  return left + (right - left) * fraction;
}

function averageMeasureValue(samples: readonly MeasureSample[]): number {
  const numeric = samples.map((sample) => [sample[0], measureNumericValue(sample[1])] as const);
  if (numeric.length < 2 || numeric.some((sample) => sample[0] === undefined)) {
    return numeric.reduce((sum, sample) => sum + sample[1], 0.0) / numeric.length;
  }
  const span = numeric.at(-1)![0]! - numeric[0][0]!;
  if (span <= 0.0) {
    return numeric.reduce((sum, sample) => sum + sample[1], 0.0) / numeric.length;
  }
  let area = 0.0;
  for (let index = 0; index < numeric.length - 1; index += 1) {
    const [leftAxis, leftValue] = numeric[index];
    const [rightAxis, rightValue] = numeric[index + 1];
    area += 0.5 * (leftValue + rightValue) * (rightAxis! - leftAxis!);
  }
  return area / span;
}

function rmsMeasureValue(samples: readonly MeasureSample[]): number {
  const numeric = samples.map((sample) => [sample[0], measureNumericValue(sample[1])] as const);
  if (numeric.length < 2 || numeric.some((sample) => sample[0] === undefined)) {
    return Math.sqrt(
      numeric.reduce((sum, sample) => sum + sample[1] * sample[1], 0.0) / numeric.length,
    );
  }
  const span = numeric.at(-1)![0]! - numeric[0][0]!;
  if (span <= 0.0) {
    return Math.sqrt(
      numeric.reduce((sum, sample) => sum + sample[1] * sample[1], 0.0) / numeric.length,
    );
  }
  let area = 0.0;
  for (let index = 0; index < numeric.length - 1; index += 1) {
    const [leftAxis, leftValue] = numeric[index];
    const [rightAxis, rightValue] = numeric[index + 1];
    area += 0.5 * (leftValue * leftValue + rightValue * rightValue) * (rightAxis! - leftAxis!);
  }
  return Math.sqrt(area / span);
}

function measureNumericValue(value: SelectedOutputValue): number {
  return isComplex(value) ? Math.hypot(value.real, value.imag) : value;
}

function probeValue(
  probe: OutputProbe,
  nodeVoltages: ReadonlyMap<string, SelectedOutputValue>,
  branchCurrents: ReadonlyMap<string, SelectedOutputValue>,
  context: string,
): SelectedOutputValue {
  if (probe.kind === "voltage") {
    const voltage = (node: string): SelectedOutputValue => {
      if (node.toLowerCase() === "0" || node.toLowerCase() === "gnd") {
        return containsComplexValues(nodeVoltages) ? { real: 0.0, imag: 0.0 } : 0.0;
      }
      const value = caseInsensitiveGet(nodeVoltages, node);
      if (value === undefined) throw new NetlistParseError(`${context}: missing voltage probe V(${node})`);
      return value;
    };
    const positive = voltage(probe.target);
    if (probe.negativeTarget === undefined) return positive;
    const negative = voltage(probe.negativeTarget);
    if (!isComplex(positive) && !isComplex(negative)) return positive - negative;
    const left = isComplex(positive) ? positive : { real: positive, imag: 0 };
    const right = isComplex(negative) ? negative : { real: negative, imag: 0 };
    return { real: left.real - right.real, imag: left.imag - right.imag };
  }
  const key = probe.target.toLowerCase().startsWith("i(") ? probe.target : `I(${probe.target})`;
  const value = caseInsensitiveGet(branchCurrents, key);
  if (value === undefined) {
    throw new NetlistParseError(`${context}: missing branch current probe I(${probe.target})`);
  }
  return value;
}

function containsComplexValues(values: ReadonlyMap<string, SelectedOutputValue>): boolean {
  return Array.from(values.values()).some(isComplex);
}

function caseInsensitiveGet(
  values: ReadonlyMap<string, SelectedOutputValue>,
  key: string,
): SelectedOutputValue | undefined {
  const exact = values.get(key);
  if (exact !== undefined) {
    return exact;
  }
  const lowerKey = key.toLowerCase();
  for (const [candidate, value] of values) {
    if (candidate.toLowerCase() === lowerKey) {
      return value;
    }
  }
  return undefined;
}

function probeLabel(probe: OutputProbe): string {
  return probe.kind === "voltage"
    ? `V(${probe.target}${probe.negativeTarget === undefined ? "" : `,${probe.negativeTarget}`})`
    : `I(${probe.target})`;
}

function isComplex(value: SelectedOutputValue): value is Complex {
  return typeof value === "object";
}

function toComplex(value: SelectedOutputValue): Complex {
  return isComplex(value) ? value : { real: value, imag: 0.0 };
}

function parseModelCard(fields: readonly string[]): ModelCard {
  requireMinFields(fields, 3, ".model");
  const tail = fields.slice(2).join(" ").trim();
  const match = /^([A-Za-z][A-Za-z0-9_-]*)(?:\s*\((.*)\)|\s+(.*))?$/.exec(tail);
  if (match === null) {
    throw new NetlistParseError(`invalid .model kind ${JSON.stringify(tail)}`);
  }
  let paramsText = (match[2] ?? match[3] ?? "").trim();
  if (paramsText.startsWith("(") && paramsText.endsWith(")")) {
    paramsText = paramsText.slice(1, -1);
  }
  const rawKind = match[1].toUpperCase();
  const kindKey = rawKind.replace(/[-_]/g, "");
  let kind = rawKind;
  if (kindKey === "DIODE") {
    kind = "D";
  } else if (kindKey === "NJFET" || kindKey === "NJ") {
    kind = "NJF";
  } else if (kindKey === "PJFET" || kindKey === "PJ") {
    kind = "PJF";
  } else if (kindKey === "NCH") {
    kind = "NMOS";
  } else if (kindKey === "PCH") {
    kind = "PMOS";
  }
  const params = parseModelParams(paramsText);
  const diodeSaturationCurrent = params.get("IS") ?? params.get("JS");
  if (
    kind === "D" &&
    diodeSaturationCurrent !== undefined &&
    (!Number.isFinite(diodeSaturationCurrent) || diodeSaturationCurrent <= 0.0)
  ) {
    throw new NetlistParseError("diode IS must be finite and positive");
  }
  const diodeThermalVoltage = params.get("VT") ?? params.get("V_T");
  if (
    kind === "D" &&
    diodeThermalVoltage !== undefined &&
    (!Number.isFinite(diodeThermalVoltage) || diodeThermalVoltage <= 0.0)
  ) {
    throw new NetlistParseError("diode VT must be finite and positive");
  }
  const diodeEmissionCoefficient = params.get("N");
  if (
    kind === "D" &&
    diodeEmissionCoefficient !== undefined &&
    (!Number.isFinite(diodeEmissionCoefficient) || diodeEmissionCoefficient <= 0.0)
  ) {
    throw new NetlistParseError("diode N must be finite and positive");
  }
  const diodeBreakdownVoltage = params.get("BV");
  if (
    kind === "D" &&
    diodeBreakdownVoltage !== undefined &&
    (!Number.isFinite(diodeBreakdownVoltage) || diodeBreakdownVoltage <= 0.0)
  ) {
    throw new NetlistParseError("diode BV must be finite and positive");
  }
  const diodeBreakdownCurrent = params.get("IBV");
  if (
    kind === "D" &&
    diodeBreakdownCurrent !== undefined &&
    (!Number.isFinite(diodeBreakdownCurrent) || diodeBreakdownCurrent <= 0.0)
  ) {
    throw new NetlistParseError("diode IBV must be finite and positive");
  }
  const diodeJunctionCapacitance =
    params.get("CJO") ?? params.get("CJ") ?? params.get("CJ0");
  if (
    kind === "D" &&
    diodeJunctionCapacitance !== undefined &&
    (!Number.isFinite(diodeJunctionCapacitance) || diodeJunctionCapacitance < 0.0)
  ) {
    throw new NetlistParseError("diode CJO must be finite and non-negative");
  }
  const diodeTransitTime = params.get("TT");
  if (
    kind === "D" &&
    diodeTransitTime !== undefined &&
    (!Number.isFinite(diodeTransitTime) || diodeTransitTime < 0.0)
  ) {
    throw new NetlistParseError("diode TT must be finite and non-negative");
  }
  const diodeSeriesResistance = params.get("RS");
  if (
    kind === "D" &&
    diodeSeriesResistance !== undefined &&
    (!Number.isFinite(diodeSeriesResistance) || diodeSeriesResistance < 0.0)
  ) {
    throw new NetlistParseError("diode RS must be finite and non-negative");
  }
  const diodeJunctionPotential = params.get("VJ") ?? params.get("PB");
  if (
    kind === "D" &&
    diodeJunctionPotential !== undefined &&
    (!Number.isFinite(diodeJunctionPotential) || diodeJunctionPotential <= 0.0)
  ) {
    throw new NetlistParseError("diode VJ must be finite and positive");
  }
  const diodeGradingCoefficient = params.get("M") ?? params.get("MJ");
  if (
    kind === "D" &&
    diodeGradingCoefficient !== undefined &&
    (!Number.isFinite(diodeGradingCoefficient) || diodeGradingCoefficient < 0.0)
  ) {
    throw new NetlistParseError("diode M must be finite and non-negative");
  }
  const diodeDepletionCoefficient = params.get("FC");
  if (
    kind === "D" &&
    diodeDepletionCoefficient !== undefined &&
    (!Number.isFinite(diodeDepletionCoefficient) ||
      diodeDepletionCoefficient < 0.0 ||
      diodeDepletionCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("diode FC must be finite and in [0, 1)");
  }
  const diodeTemperatureExponent = params.get("XTI");
  if (
    kind === "D" &&
    diodeTemperatureExponent !== undefined &&
    !Number.isFinite(diodeTemperatureExponent)
  ) {
    throw new NetlistParseError("diode XTI must be finite");
  }
  const diodeEnergyGap = params.get("EG");
  if (
    kind === "D" &&
    diodeEnergyGap !== undefined &&
    (!Number.isFinite(diodeEnergyGap) || diodeEnergyGap <= 0.0)
  ) {
    throw new NetlistParseError("diode EG must be finite and positive");
  }
  const diodeFlickerNoiseCoefficient = params.get("KF");
  if (
    kind === "D" &&
    diodeFlickerNoiseCoefficient !== undefined &&
    (!Number.isFinite(diodeFlickerNoiseCoefficient) || diodeFlickerNoiseCoefficient < 0.0)
  ) {
    throw new NetlistParseError("diode KF must be finite and non-negative");
  }
  const diodeFlickerNoiseExponent = params.get("AF");
  if (
    kind === "D" &&
    diodeFlickerNoiseExponent !== undefined &&
    (!Number.isFinite(diodeFlickerNoiseExponent) || diodeFlickerNoiseExponent < 0.0)
  ) {
    throw new NetlistParseError("diode AF must be finite and non-negative");
  }
  const bjtForwardBeta =
    params.get("BF") ??
    params.get("BETA") ??
    params.get("BETA_F") ??
    params.get("HFE");
  const bjtSaturationCurrent = params.get("IS");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtSaturationCurrent !== undefined &&
    (!Number.isFinite(bjtSaturationCurrent) || bjtSaturationCurrent <= 0.0)
  ) {
    throw new NetlistParseError("BJT IS must be finite and positive");
  }
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardBeta !== undefined &&
    (!Number.isFinite(bjtForwardBeta) || bjtForwardBeta <= 0.0)
  ) {
    throw new NetlistParseError("BJT BF must be finite and positive");
  }
  const bjtThermalVoltage = params.get("VT") ?? params.get("V_T");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtThermalVoltage !== undefined &&
    (!Number.isFinite(bjtThermalVoltage) || bjtThermalVoltage <= 0.0)
  ) {
    throw new NetlistParseError("BJT VT must be finite and positive");
  }
  const bjtBaseEmitterCapacitance =
    params.get("CJE") ?? params.get("CJE0") ?? params.get("CBE");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseEmitterCapacitance !== undefined &&
    (!Number.isFinite(bjtBaseEmitterCapacitance) || bjtBaseEmitterCapacitance < 0.0)
  ) {
    throw new NetlistParseError("BJT CJE must be finite and non-negative");
  }
  const bjtBaseCollectorCapacitance =
    params.get("CJC") ?? params.get("CJC0") ?? params.get("CBC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorCapacitance !== undefined &&
    (!Number.isFinite(bjtBaseCollectorCapacitance) || bjtBaseCollectorCapacitance < 0.0)
  ) {
    throw new NetlistParseError("BJT CJC must be finite and non-negative");
  }
  for (const name of ["TF", "TR"] as const) {
    const transitTime = params.get(name);
    if (
      (kind === "NPN" || kind === "PNP") &&
      transitTime !== undefined &&
      (!Number.isFinite(transitTime) || transitTime < 0.0)
    ) {
      throw new NetlistParseError(`BJT ${name} must be finite and non-negative`);
    }
  }
  const bjtTemperatureExponent = params.get("XTI");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtTemperatureExponent !== undefined &&
    !Number.isFinite(bjtTemperatureExponent)
  ) {
    throw new NetlistParseError("BJT XTI must be finite");
  }
  const bjtEnergyGap = params.get("EG");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtEnergyGap !== undefined &&
    (!Number.isFinite(bjtEnergyGap) || bjtEnergyGap <= 0.0)
  ) {
    throw new NetlistParseError("BJT EG must be finite and positive");
  }
  const bjtForwardEarlyVoltage = params.get("VAF") ?? params.get("VA");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardEarlyVoltage !== undefined &&
    (!Number.isFinite(bjtForwardEarlyVoltage) || bjtForwardEarlyVoltage < 0.0)
  ) {
    throw new NetlistParseError("BJT VAF must be finite and non-negative");
  }
  const bjtReverseEarlyVoltage = params.get("VAR") ?? params.get("VB");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtReverseEarlyVoltage !== undefined &&
    (!Number.isFinite(bjtReverseEarlyVoltage) || bjtReverseEarlyVoltage < 0.0)
  ) {
    throw new NetlistParseError("BJT VAR must be finite and non-negative");
  }
  const bjtForwardEmissionCoefficient = params.get("NF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardEmissionCoefficient !== undefined &&
    (!Number.isFinite(bjtForwardEmissionCoefficient) || bjtForwardEmissionCoefficient <= 0.0)
  ) {
    throw new NetlistParseError("BJT NF must be finite and positive");
  }
  const bjtReverseEmissionCoefficient = params.get("NR");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtReverseEmissionCoefficient !== undefined &&
    (!Number.isFinite(bjtReverseEmissionCoefficient) || bjtReverseEmissionCoefficient <= 0.0)
  ) {
    throw new NetlistParseError("BJT NR must be finite and positive");
  }
  const bjtBaseEmitterJunctionPotential = params.get("VJE") ?? params.get("PE");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseEmitterJunctionPotential !== undefined &&
    (!Number.isFinite(bjtBaseEmitterJunctionPotential) || bjtBaseEmitterJunctionPotential <= 0.0)
  ) {
    throw new NetlistParseError("BJT VJE must be finite and positive");
  }
  const bjtBaseEmitterGradingCoefficient = params.get("MJE") ?? params.get("ME");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseEmitterGradingCoefficient !== undefined &&
    (!Number.isFinite(bjtBaseEmitterGradingCoefficient) ||
      bjtBaseEmitterGradingCoefficient < 0.0 ||
      bjtBaseEmitterGradingCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("BJT MJE must be finite and in [0, 1)");
  }
  const bjtBaseCollectorJunctionPotential = params.get("VJC") ?? params.get("PC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorJunctionPotential !== undefined &&
    (!Number.isFinite(bjtBaseCollectorJunctionPotential) || bjtBaseCollectorJunctionPotential <= 0.0)
  ) {
    throw new NetlistParseError("BJT VJC must be finite and positive");
  }
  const bjtBaseCollectorGradingCoefficient = params.get("MJC") ?? params.get("MC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorGradingCoefficient !== undefined &&
    (!Number.isFinite(bjtBaseCollectorGradingCoefficient) ||
      bjtBaseCollectorGradingCoefficient < 0.0 ||
      bjtBaseCollectorGradingCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("BJT MJC must be finite and in [0, 1)");
  }
  const bjtForwardBiasDepletionCoefficient = params.get("FC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardBiasDepletionCoefficient !== undefined &&
    (!Number.isFinite(bjtForwardBiasDepletionCoefficient) ||
      bjtForwardBiasDepletionCoefficient < 0.0 ||
      bjtForwardBiasDepletionCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("BJT FC must be finite and in [0, 1)");
  }
  const bjtForwardBetaRolloffCurrent = params.get("IKF") ?? params.get("IK");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardBetaRolloffCurrent !== undefined &&
    (!Number.isFinite(bjtForwardBetaRolloffCurrent) || bjtForwardBetaRolloffCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT IKF must be finite and non-negative");
  }
  const bjtBaseEmitterLeakageRatio = params.get("C2");
  const explicitBjtBaseEmitterLeakageCurrent = params.get("ISE");
  if (
    (kind === "NPN" || kind === "PNP") &&
    explicitBjtBaseEmitterLeakageCurrent === undefined &&
    bjtBaseEmitterLeakageRatio !== undefined &&
    (!Number.isFinite(bjtBaseEmitterLeakageRatio) || bjtBaseEmitterLeakageRatio < 0.0)
  ) {
    throw new NetlistParseError("BJT C2 must be finite and non-negative");
  }
  const bjtBaseEmitterLeakageCurrent = explicitBjtBaseEmitterLeakageCurrent ??
    (bjtBaseEmitterLeakageRatio === undefined
      ? undefined
      : bjtBaseEmitterLeakageRatio * (params.get("IS") ?? 1.0e-14));
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseEmitterLeakageCurrent !== undefined &&
    (!Number.isFinite(bjtBaseEmitterLeakageCurrent) || bjtBaseEmitterLeakageCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT ISE must be finite and non-negative");
  }
  const bjtBaseEmitterLeakageEmissionCoefficient = params.get("NE");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseEmitterLeakageEmissionCoefficient !== undefined &&
    (!Number.isFinite(bjtBaseEmitterLeakageEmissionCoefficient) ||
      bjtBaseEmitterLeakageEmissionCoefficient <= 0.0)
  ) {
    throw new NetlistParseError("BJT NE must be finite and positive");
  }
  const bjtBaseCollectorLeakageRatio = params.get("C4");
  const explicitBjtBaseCollectorLeakageCurrent = params.get("ISC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    explicitBjtBaseCollectorLeakageCurrent === undefined &&
    bjtBaseCollectorLeakageRatio !== undefined &&
    (!Number.isFinite(bjtBaseCollectorLeakageRatio) || bjtBaseCollectorLeakageRatio < 0.0)
  ) {
    throw new NetlistParseError("BJT C4 must be finite and non-negative");
  }
  const bjtBaseCollectorLeakageCurrent = explicitBjtBaseCollectorLeakageCurrent ??
    (bjtBaseCollectorLeakageRatio === undefined
      ? undefined
      : bjtBaseCollectorLeakageRatio * (params.get("IS") ?? 1.0e-14));
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorLeakageCurrent !== undefined &&
    (!Number.isFinite(bjtBaseCollectorLeakageCurrent) || bjtBaseCollectorLeakageCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT ISC must be finite and non-negative");
  }
  const bjtBaseCollectorLeakageEmissionCoefficient = params.get("NC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorLeakageEmissionCoefficient !== undefined &&
    (!Number.isFinite(bjtBaseCollectorLeakageEmissionCoefficient) ||
      bjtBaseCollectorLeakageEmissionCoefficient <= 0.0)
  ) {
    throw new NetlistParseError("BJT NC must be finite and positive");
  }
  const bjtForwardBetaTemperatureExponent = params.get("XTB");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardBetaTemperatureExponent !== undefined &&
    !Number.isFinite(bjtForwardBetaTemperatureExponent)
  ) {
    throw new NetlistParseError("BJT XTB must be finite");
  }
  const bjtReverseBeta = params.get("BR") ?? params.get("BETA_R");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtReverseBeta !== undefined &&
    (!Number.isFinite(bjtReverseBeta) || bjtReverseBeta <= 0.0)
  ) {
    throw new NetlistParseError("BJT BR must be finite and positive");
  }
  const bjtReverseBetaRolloffCurrent = params.get("IKR");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtReverseBetaRolloffCurrent !== undefined &&
    (!Number.isFinite(bjtReverseBetaRolloffCurrent) || bjtReverseBetaRolloffCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT IKR must be finite and non-negative");
  }
  const bjtNominalTemperature = params.get("TNOM") ?? params.get("T_NOM");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtNominalTemperature !== undefined &&
    (!Number.isFinite(bjtNominalTemperature) || bjtNominalTemperature <= 0.0)
  ) {
    throw new NetlistParseError("BJT TNOM must be finite and positive");
  }
  const bjtFlickerNoiseCoefficient = params.get("KF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtFlickerNoiseCoefficient !== undefined &&
    (!Number.isFinite(bjtFlickerNoiseCoefficient) || bjtFlickerNoiseCoefficient < 0.0)
  ) {
    throw new NetlistParseError("BJT KF must be finite and non-negative");
  }
  const bjtFlickerNoiseExponent = params.get("AF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtFlickerNoiseExponent !== undefined &&
    (!Number.isFinite(bjtFlickerNoiseExponent) || bjtFlickerNoiseExponent < 0.0)
  ) {
    throw new NetlistParseError("BJT AF must be finite and non-negative");
  }
  const bjtForwardExcessPhase = params.get("PTF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardExcessPhase !== undefined &&
    (!Number.isFinite(bjtForwardExcessPhase) || bjtForwardExcessPhase < 0.0)
  ) {
    throw new NetlistParseError("BJT PTF must be finite and non-negative");
  }
  const bjtForwardTransitTimeBiasCoefficient = params.get("XTF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardTransitTimeBiasCoefficient !== undefined &&
    (!Number.isFinite(bjtForwardTransitTimeBiasCoefficient) ||
      bjtForwardTransitTimeBiasCoefficient < 0.0)
  ) {
    throw new NetlistParseError("BJT XTF must be finite and non-negative");
  }
  const bjtForwardTransitTimeCurrent = params.get("ITF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardTransitTimeCurrent !== undefined &&
    (!Number.isFinite(bjtForwardTransitTimeCurrent) || bjtForwardTransitTimeCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT ITF must be finite and non-negative");
  }
  const bjtForwardTransitTimeVoltage = params.get("VTF");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtForwardTransitTimeVoltage !== undefined &&
    (!Number.isFinite(bjtForwardTransitTimeVoltage) || bjtForwardTransitTimeVoltage < 0.0)
  ) {
    throw new NetlistParseError("BJT VTF must be finite and non-negative");
  }
  const bjtEmitterResistance = params.get("RE");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtEmitterResistance !== undefined &&
    (!Number.isFinite(bjtEmitterResistance) || bjtEmitterResistance < 0.0)
  ) {
    throw new NetlistParseError("BJT RE must be finite and non-negative");
  }
  const bjtCollectorResistance = params.get("RC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtCollectorResistance !== undefined &&
    (!Number.isFinite(bjtCollectorResistance) || bjtCollectorResistance < 0.0)
  ) {
    throw new NetlistParseError("BJT RC must be finite and non-negative");
  }
  const bjtBaseResistance = params.get("RB");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseResistance !== undefined &&
    (!Number.isFinite(bjtBaseResistance) || bjtBaseResistance < 0.0)
  ) {
    throw new NetlistParseError("BJT RB must be finite and non-negative");
  }
  const bjtMinimumBaseResistance = params.get("RBM");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtMinimumBaseResistance !== undefined &&
    (!Number.isFinite(bjtMinimumBaseResistance) || bjtMinimumBaseResistance < 0.0)
  ) {
    throw new NetlistParseError("BJT RBM must be finite and non-negative");
  }
  const bjtBaseResistanceHalfCurrent = params.get("IRB");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseResistanceHalfCurrent !== undefined &&
    (!Number.isFinite(bjtBaseResistanceHalfCurrent) || bjtBaseResistanceHalfCurrent < 0.0)
  ) {
    throw new NetlistParseError("BJT IRB must be finite and non-negative");
  }
  const bjtBaseCollectorCapacitanceFraction = params.get("XCJC");
  if (
    (kind === "NPN" || kind === "PNP") &&
    bjtBaseCollectorCapacitanceFraction !== undefined &&
    (!Number.isFinite(bjtBaseCollectorCapacitanceFraction) ||
      bjtBaseCollectorCapacitanceFraction < 0.0 ||
      bjtBaseCollectorCapacitanceFraction > 1.0)
  ) {
    throw new NetlistParseError("BJT XCJC must be finite and between zero and one");
  }
  const jfetTransconductance = params.get("BETA") ?? params.get("BET");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetTransconductance !== undefined &&
    (!Number.isFinite(jfetTransconductance) || jfetTransconductance <= 0.0)
  ) {
    throw new NetlistParseError("JFET BETA must be finite and positive");
  }
  const jfetDopingTailParameter = params.get("B");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetDopingTailParameter !== undefined &&
    !Number.isFinite(jfetDopingTailParameter)
  ) {
    throw new NetlistParseError("JFET B must be finite");
  }
  const jfetThresholdVoltage =
    params.get("VTO") ?? params.get("VT0") ?? params.get("VTH");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetThresholdVoltage !== undefined &&
    !Number.isFinite(jfetThresholdVoltage)
  ) {
    throw new NetlistParseError("JFET VTO must be finite");
  }
  const jfetChannelLengthModulation = params.get("LAMBDA") ?? params.get("LAM");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetChannelLengthModulation !== undefined &&
    !Number.isFinite(jfetChannelLengthModulation)
  ) {
    throw new NetlistParseError("JFET LAMBDA must be finite");
  }
  const gateSourceCapacitance = params.get("CGS") ?? params.get("CGS0");
  if (
    (kind === "NJF" || kind === "PJF") &&
    gateSourceCapacitance !== undefined &&
    (!Number.isFinite(gateSourceCapacitance) || gateSourceCapacitance < 0.0)
  ) {
    throw new NetlistParseError("JFET CGS must be finite and non-negative");
  }
  const gateDrainCapacitance = params.get("CGD") ?? params.get("CGD0");
  if (
    (kind === "NJF" || kind === "PJF") &&
    gateDrainCapacitance !== undefined &&
    (!Number.isFinite(gateDrainCapacitance) || gateDrainCapacitance < 0.0)
  ) {
    throw new NetlistParseError("JFET CGD must be finite and non-negative");
  }
  const jfetFlickerNoiseCoefficient = params.get("KF");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetFlickerNoiseCoefficient !== undefined &&
    (!Number.isFinite(jfetFlickerNoiseCoefficient) || jfetFlickerNoiseCoefficient < 0.0)
  ) {
    throw new NetlistParseError("JFET KF must be finite and non-negative");
  }
  const jfetFlickerNoiseExponent = params.get("AF");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetFlickerNoiseExponent !== undefined &&
    (!Number.isFinite(jfetFlickerNoiseExponent) || jfetFlickerNoiseExponent < 0.0)
  ) {
    throw new NetlistParseError("JFET AF must be finite and non-negative");
  }
  const jfetJunctionPotential = params.get("PB") ?? params.get("VJ");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetJunctionPotential !== undefined &&
    (!Number.isFinite(jfetJunctionPotential) || jfetJunctionPotential <= 0.0)
  ) {
    throw new NetlistParseError("JFET PB must be finite and positive");
  }
  const jfetDepletionCoefficient = params.get("FC");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetDepletionCoefficient !== undefined &&
    (!Number.isFinite(jfetDepletionCoefficient) ||
      jfetDepletionCoefficient < 0.0 ||
      jfetDepletionCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("JFET FC must be finite and in [0, 1)");
  }
  const jfetSaturationCurrent = params.get("IS");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetSaturationCurrent !== undefined &&
    (!Number.isFinite(jfetSaturationCurrent) || jfetSaturationCurrent <= 0.0)
  ) {
    throw new NetlistParseError("JFET IS must be finite and positive");
  }
  const jfetTemperatureExponent = params.get("XTI");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetTemperatureExponent !== undefined &&
    !Number.isFinite(jfetTemperatureExponent)
  ) {
    throw new NetlistParseError("JFET XTI must be finite");
  }
  const jfetEnergyGap = params.get("EG");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetEnergyGap !== undefined &&
    (!Number.isFinite(jfetEnergyGap) || jfetEnergyGap <= 0.0)
  ) {
    throw new NetlistParseError("JFET EG must be finite and positive");
  }
  const jfetNoiseLevel = params.get("NLEV");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetNoiseLevel !== undefined &&
    (!Number.isFinite(jfetNoiseLevel) ||
      jfetNoiseLevel < 1.0 ||
      !Number.isInteger(jfetNoiseLevel))
  ) {
    throw new NetlistParseError(
      "JFET NLEV must be a finite integer greater than or equal to 1",
    );
  }
  const jfetChannelNoiseCoefficient = params.get("GDSNOI");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetChannelNoiseCoefficient !== undefined &&
    (!Number.isFinite(jfetChannelNoiseCoefficient) ||
      jfetChannelNoiseCoefficient < 0.0)
  ) {
    throw new NetlistParseError("JFET GDSNOI must be finite and non-negative");
  }
  const jfetDrainResistance = params.get("RD");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetDrainResistance !== undefined &&
    (!Number.isFinite(jfetDrainResistance) || jfetDrainResistance < 0.0)
  ) {
    throw new NetlistParseError("JFET RD must be finite and non-negative");
  }
  const jfetSourceResistance = params.get("RS");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetSourceResistance !== undefined &&
    (!Number.isFinite(jfetSourceResistance) || jfetSourceResistance < 0.0)
  ) {
    throw new NetlistParseError("JFET RS must be finite and non-negative");
  }
  const jfetThresholdVoltageTemperatureCoefficient = params.get("TCV");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetThresholdVoltageTemperatureCoefficient !== undefined &&
    !Number.isFinite(jfetThresholdVoltageTemperatureCoefficient)
  ) {
    throw new NetlistParseError("JFET TCV must be finite");
  }
  const jfetAlternativeThresholdVoltageTemperatureCoefficient = params.get("VTOTC");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetAlternativeThresholdVoltageTemperatureCoefficient !== undefined &&
    !Number.isFinite(jfetAlternativeThresholdVoltageTemperatureCoefficient)
  ) {
    throw new NetlistParseError("JFET VTOTC must be finite");
  }
  const jfetNominalTemperature = params.get("TNOM") ?? params.get("T_NOM");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetNominalTemperature !== undefined &&
    (!Number.isFinite(jfetNominalTemperature) || jfetNominalTemperature <= 0.0)
  ) {
    throw new NetlistParseError("JFET TNOM must be finite and positive");
  }
  const jfetMobilityTemperatureExponent = params.get("BEX");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetMobilityTemperatureExponent !== undefined &&
    !Number.isFinite(jfetMobilityTemperatureExponent)
  ) {
    throw new NetlistParseError("JFET BEX must be finite");
  }
  const jfetMobilityTemperatureCoefficient = params.get("BETATCE");
  if (
    (kind === "NJF" || kind === "PJF") &&
    jfetMobilityTemperatureCoefficient !== undefined &&
    !Number.isFinite(jfetMobilityTemperatureCoefficient)
  ) {
    throw new NetlistParseError("JFET BETATCE must be finite");
  }
  const level = params.get("LEVEL");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    level !== undefined &&
    (!Number.isFinite(level) || Math.abs(level - 1.0) > 1.0e-12)
  ) {
    throw new NetlistParseError("only MOS LEVEL=1 model cards are supported");
  }
  const oxideThickness = params.get("TOX");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    oxideThickness !== undefined &&
    (!Number.isFinite(oxideThickness) || oxideThickness <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET TOX must be finite and positive");
  }
  const substrateDoping = params.get("N_SUB") ?? params.get("NSUB") ?? params.get("N");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    substrateDoping !== undefined &&
    (!Number.isFinite(substrateDoping) || substrateDoping <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET NSUB must be finite and positive");
  }
  const surfaceStateDensity = params.get("NSS");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    surfaceStateDensity !== undefined &&
    (!Number.isFinite(surfaceStateDensity) || surfaceStateDensity < 0.0)
  ) {
    throw new NetlistParseError("MOSFET NSS must be finite and non-negative");
  }
  const gateType = params.get("TPG");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    gateType !== undefined &&
    gateType !== -1.0 &&
    gateType !== 0.0 &&
    gateType !== 1.0
  ) {
    throw new NetlistParseError("MOSFET TPG must be -1, 0, or 1");
  }
  const surfaceMobility = params.get("U0") ?? params.get("UO");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    surfaceMobility !== undefined &&
    (!Number.isFinite(surfaceMobility) || surfaceMobility < 0.0)
  ) {
    throw new NetlistParseError("MOSFET U0 must be finite and non-negative");
  }
  const transconductance = params.get("KP");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    transconductance !== undefined &&
    (!Number.isFinite(transconductance) || transconductance <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET KP must be finite and positive");
  }
  const thresholdVoltage = params.get("VT0") ?? params.get("VTO") ?? params.get("VTH");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    thresholdVoltage !== undefined &&
    !Number.isFinite(thresholdVoltage)
  ) {
    throw new NetlistParseError("MOSFET VT0 must be finite");
  }
  const channelModulation = params.get("LAMBDA") ?? params.get("LAM");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    channelModulation !== undefined &&
    !Number.isFinite(channelModulation)
  ) {
    throw new NetlistParseError("MOSFET LAMBDA must be finite");
  }
  const bodyEffect = params.get("GAMMA");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    bodyEffect !== undefined &&
    (!Number.isFinite(bodyEffect) || bodyEffect < 0.0)
  ) {
    throw new NetlistParseError("MOSFET GAMMA must be finite and non-negative");
  }
  const surfacePotential = params.get("PHI");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    surfacePotential !== undefined &&
    (!Number.isFinite(surfacePotential) || surfacePotential <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET PHI must be finite and positive");
  }
  const width = params.get("W");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    width !== undefined &&
    (!Number.isFinite(width) || width <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET W must be finite and positive");
  }
  const length = params.get("L");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    length !== undefined &&
    (!Number.isFinite(length) || length <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET L must be finite and positive");
  }
  const lateralDiffusion = params.get("LD");
  if (kind === "NMOS" || kind === "PMOS") {
    const effectiveLength = length ?? defaultMosfetLevel1Params().L;
    if (
      lateralDiffusion !== undefined &&
      (!Number.isFinite(lateralDiffusion) ||
        lateralDiffusion < 0.0 ||
        effectiveLength - 2.0 * lateralDiffusion <= 0.0)
    ) {
      throw new NetlistParseError(
        "MOSFET LD must be finite and non-negative with L - 2*LD > 0",
      );
    }
  }
  const saturationCurrent = params.get("IS");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    saturationCurrent !== undefined &&
    (!Number.isFinite(saturationCurrent) || saturationCurrent <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET IS must be finite and positive");
  }
  const drainResistance = params.get("RD");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    drainResistance !== undefined &&
    (!Number.isFinite(drainResistance) || drainResistance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET RD must be finite and non-negative");
  }
  const sourceResistance = params.get("RS");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    sourceResistance !== undefined &&
    (!Number.isFinite(sourceResistance) || sourceResistance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET RS must be finite and non-negative");
  }
  const sheetResistance = params.get("RSH");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    sheetResistance !== undefined &&
    (!Number.isFinite(sheetResistance) || sheetResistance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET RSH must be finite and non-negative");
  }
  const junctionCapacitance = params.get("CJ");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    junctionCapacitance !== undefined &&
    (!Number.isFinite(junctionCapacitance) || junctionCapacitance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET CJ must be finite and non-negative");
  }
  const sidewallCapacitance = params.get("CJSW");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    sidewallCapacitance !== undefined &&
    (!Number.isFinite(sidewallCapacitance) || sidewallCapacitance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET CJSW must be finite and non-negative");
  }
  const gateSourceOverlapCapacitance = params.get("CGSO");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    gateSourceOverlapCapacitance !== undefined &&
    (!Number.isFinite(gateSourceOverlapCapacitance) || gateSourceOverlapCapacitance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET CGSO must be finite and non-negative");
  }
  const gateDrainOverlapCapacitance = params.get("CGDO");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    gateDrainOverlapCapacitance !== undefined &&
    (!Number.isFinite(gateDrainOverlapCapacitance) || gateDrainOverlapCapacitance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET CGDO must be finite and non-negative");
  }
  const gateBodyOverlapCapacitance = params.get("CGBO");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    gateBodyOverlapCapacitance !== undefined &&
    (!Number.isFinite(gateBodyOverlapCapacitance) || gateBodyOverlapCapacitance < 0.0)
  ) {
    throw new NetlistParseError("MOSFET CGBO must be finite and non-negative");
  }
  for (const [name, canonical] of [
    ["CBS", "CBS"],
    ["CJS", "CBS"],
    ["CBD", "CBD"],
    ["CJD", "CBD"],
  ] as const) {
    const capacitance = params.get(name);
    if (
      (kind === "NMOS" || kind === "PMOS") &&
      capacitance !== undefined &&
      (!Number.isFinite(capacitance) || capacitance < 0.0)
    ) {
      throw new NetlistParseError(`MOSFET ${canonical} must be finite and non-negative`);
    }
  }
  const junctionCurrent = params.get("JS");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    junctionCurrent !== undefined &&
    (!Number.isFinite(junctionCurrent) || junctionCurrent < 0.0)
  ) {
    throw new NetlistParseError("MOSFET JS must be finite and non-negative");
  }
  const bulkPotential = params.get("PB");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    bulkPotential !== undefined &&
    (!Number.isFinite(bulkPotential) || bulkPotential <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET PB must be finite and positive");
  }
  const gradingCoefficient = params.get("MJ");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    gradingCoefficient !== undefined &&
    (!Number.isFinite(gradingCoefficient) || gradingCoefficient < 0.0)
  ) {
    throw new NetlistParseError("MOSFET MJ must be finite and non-negative");
  }
  const sidewallGradingCoefficient = params.get("MJSW");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    sidewallGradingCoefficient !== undefined &&
    (!Number.isFinite(sidewallGradingCoefficient) || sidewallGradingCoefficient < 0.0)
  ) {
    throw new NetlistParseError("MOSFET MJSW must be finite and non-negative");
  }
  const forwardBiasCoefficient = params.get("FC");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    forwardBiasCoefficient !== undefined &&
    (!Number.isFinite(forwardBiasCoefficient) ||
      forwardBiasCoefficient < 0.0 ||
      forwardBiasCoefficient >= 1.0)
  ) {
    throw new NetlistParseError("MOSFET FC must be finite and in [0, 1)");
  }
  const flickerNoiseCoefficient = params.get("KF");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    flickerNoiseCoefficient !== undefined &&
    (!Number.isFinite(flickerNoiseCoefficient) || flickerNoiseCoefficient < 0.0)
  ) {
    throw new NetlistParseError("MOSFET KF must be finite and non-negative");
  }
  const flickerNoiseExponent = params.get("AF");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    flickerNoiseExponent !== undefined &&
    (!Number.isFinite(flickerNoiseExponent) || flickerNoiseExponent < 0.0)
  ) {
    throw new NetlistParseError("MOSFET AF must be finite and non-negative");
  }
  const nominalTemperature = params.get("T_NOM") ?? params.get("TNOM");
  if (
    (kind === "NMOS" || kind === "PMOS") &&
    nominalTemperature !== undefined &&
    (!Number.isFinite(nominalTemperature) || nominalTemperature <= 0.0)
  ) {
    throw new NetlistParseError("MOSFET TNOM must be finite and positive");
  }
  return {
    name: fields[1],
    kind,
    params,
  };
}

function parseModelParams(paramsText: string): ReadonlyMap<string, number> {
  const params = new Map<string, number>();
  if (paramsText.trim().length === 0) {
    return params;
  }
  // The lookbehind makes a match start only where a name starts. Without it a
  // long name with no `=` is rescanned from every position, which is quadratic
  // (CWE-1333).
  const pattern = /(?<![A-Za-z0-9_-])([A-Za-z][A-Za-z0-9_-]*)\s*=\s*([^,\s)]+)/g;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(paramsText)) !== null) {
    params.set(match[1].toUpperCase().replace(/-/g, "_"), parseValue(match[2]));
  }
  const leftover = paramsText.replace(pattern, "").replace(/[,\s]/g, "");
  if (leftover.length > 0 || params.size === 0) {
    throw new NetlistParseError(
      `invalid .model parameter syntax ${JSON.stringify(paramsText)}`,
    );
  }
  return params;
}

function parseElementParams(tokens: readonly string[], label: string): ReadonlyMap<string, number> {
  const params = new Map<string, number>();
  for (const token of tokens) {
    const equals = token.indexOf("=");
    if (equals <= 0 || equals === token.length - 1) {
      throw new NetlistParseError(`invalid ${label} parameter syntax ${JSON.stringify(token)}`);
    }
    params.set(token.slice(0, equals).toUpperCase(), parseValue(token.slice(equals + 1)));
  }
  return params;
}

const MOSFET_PARAM_ALIASES = new Map<string, keyof MosfetLevel1Params>([
  ["VTO", "VT0"],
  ["VTH", "VT0"],
  ["LAM", "LAMBDA"],
  ["NSUB", "N_SUB"],
  ["N", "N_SUB"],
  ["TNOM", "T_NOM"],
  ["UO", "U0"],
  ["CJS", "CBS"],
  ["CJD", "CBD"],
]);

function mosfetParams(
  model: ModelCard,
  instanceParams: ReadonlyMap<string, number>,
): Partial<MosfetLevel1Params> {
  const modelParams = new Map(model.params);
  if (modelParams.has("T_NOM")) modelParams.delete("TNOM");
  if (modelParams.has("LAMBDA")) modelParams.delete("LAM");
  if (modelParams.has("U0")) modelParams.delete("UO");
  if (modelParams.has("VT0")) {
    modelParams.delete("VTO");
    modelParams.delete("VTH");
  }
  if (modelParams.has("N_SUB")) {
    modelParams.delete("NSUB");
    modelParams.delete("N");
  }
  if (modelParams.has("CBS")) modelParams.delete("CJS");
  if (modelParams.has("CBD")) modelParams.delete("CJD");
  const params: Record<string, number> = {};
  for (const [name, value] of [...modelParams, ...instanceParams]) {
    const key = MOSFET_PARAM_ALIASES.get(name) ?? (name as keyof MosfetLevel1Params);
    if (isMosfetParam(key)) {
      params[key] = value;
    }
  }
  const canonicalParams = new Set(
    [...modelParams, ...instanceParams].map(([name]) => MOSFET_PARAM_ALIASES.get(name) ?? name),
  );
  if (modelParams.has("TOX")) {
    const derivationParams = Object.fromEntries(modelParams);
    derivationParams.U0 = params.U0 ?? 600.0;
    const normalized = normalizeModelCard(model.name, model.kind, derivationParams);
    const derived = mosfetFromModelCard("M", "d", "g", "s", "b", normalized).params;
    for (const key of ["KP", "VT0", "GAMMA", "PHI"] as const) {
      if (!canonicalParams.has(key)) params[key] = derived[key];
    }
  }
  return params;
}

function isMosfetParam(name: keyof MosfetLevel1Params): boolean {
  return [
    "VT0",
    "KP",
    "LAMBDA",
    "GAMMA",
    "PHI",
    "W",
    "L",
    "LD",
    "TOX",
    "U0",
    "RD",
    "RS",
    "RSH",
    "NRD",
    "NRS",
    "AD",
    "AS",
    "PD",
    "PS",
    "CJ",
    "CJSW",
    "JS",
    "PB",
    "MJ",
    "MJSW",
    "FC",
    "KF",
    "AF",
    "IS",
    "N_SUB",
    "T_NOM",
    "CGSO",
    "CGDO",
    "CGBO",
    "CBS",
    "CBD",
  ].includes(name);
}

function parseElement(fields: readonly string[], models: ReadonlyMap<string, ModelCard>): Element {
  const name = fields[0];
  const prefix = elementPrefix(name);
  if (prefix === "R") {
    requireFields(fields, 4, "resistor");
    return resistor(name, fields[1], fields[2], parseValue(fields[3]));
  }
  if (prefix === "C") {
    requireMinFields(fields, 4, "capacitor");
    const params = parseElementParams(fields.slice(4), "capacitor");
    for (const paramName of params.keys()) {
      if (paramName !== "IC") {
        throw new NetlistParseError(
          `unsupported capacitor parameter ${JSON.stringify(paramName)}`,
        );
      }
    }
    return capacitorWithInitialVoltage(
      name,
      fields[1],
      fields[2],
      parseValue(fields[3]),
      params.get("IC") ?? 0.0,
    );
  }
  if (prefix === "L") {
    requireMinFields(fields, 4, "inductor");
    const params = parseElementParams(fields.slice(4), "inductor");
    for (const paramName of params.keys()) {
      if (paramName !== "IC") {
        throw new NetlistParseError(
          `unsupported inductor parameter ${JSON.stringify(paramName)}`,
        );
      }
    }
    return inductorWithInitialCurrent(
      name,
      fields[1],
      fields[2],
      parseValue(fields[3]),
      params.get("IC") ?? 0.0,
    );
  }
  if (prefix === "K") {
    requireFields(fields, 4, "mutual inductor");
    return mutualInductor(name, fields[1], fields[2], parseValue(fields[3]));
  }
  if (prefix === "T") {
    requireMinFields(fields, 6, "transmission line");
    const params = parseElementParams(fields.slice(5), "transmission line");
    for (const paramName of params.keys()) {
      if (paramName !== "Z0" && paramName !== "TD") {
        throw new NetlistParseError(
          `unsupported transmission line parameter ${JSON.stringify(paramName)}`,
        );
      }
    }
    const characteristicImpedance = params.get("Z0");
    if (characteristicImpedance === undefined) {
      throw new NetlistParseError(`${name}: transmission line requires Z0`);
    }
    const delay = params.get("TD");
    if (delay === undefined) {
      throw new NetlistParseError(`${name}: transmission line requires TD`);
    }
    return transmissionLine(
      name,
      fields[1],
      fields[2],
      fields[3],
      fields[4],
      characteristicImpedance,
      delay,
    );
  }
  if (prefix === "V") {
    requireMinFields(fields, 4, "voltage source");
    const source = parseSourceValue(fields.slice(3));
    if (source.waveform !== undefined) {
      return voltageSourceWithWaveform(
        name,
        fields[1],
        fields[2],
        source.dcValue,
        source.waveform,
      );
    }
    return source.ac === undefined
      ? voltageSource(name, fields[1], fields[2], source.dcValue)
      : voltageSourceWithAc(
          name,
          fields[1],
          fields[2],
          source.dcValue,
          source.ac.magnitude,
          source.ac.phaseDegrees,
        );
  }
  if (prefix === "I") {
    requireMinFields(fields, 4, "current source");
    const source = parseSourceValue(fields.slice(3));
    if (source.waveform !== undefined) {
      return currentSourceWithWaveform(
        name,
        fields[1],
        fields[2],
        source.dcValue,
        source.waveform,
      );
    }
    return source.ac === undefined
      ? currentSource(name, fields[1], fields[2], source.dcValue)
      : currentSourceWithAc(
          name,
          fields[1],
          fields[2],
          source.dcValue,
          source.ac.magnitude,
          source.ac.phaseDegrees,
        );
  }
  if (prefix === "D") {
    requireFields(fields, 4, "diode");
    const model = models.get(fields[3].toLowerCase());
    if (model === undefined) {
      throw new NetlistParseError(
        `unknown model ${JSON.stringify(fields[3])} for diode ${JSON.stringify(name)}`,
      );
    }
    if (model.kind !== "D") {
      throw new NetlistParseError(
        `model ${JSON.stringify(model.name)} has kind ${JSON.stringify(model.kind)}, expected "D"`,
      );
    }
    return {
      ...diode(
        name,
        fields[1],
        fields[2],
        model.params.get("IS") ?? model.params.get("JS") ?? 1.0e-15,
        model.params.get("VT") ?? model.params.get("V_T") ?? 0.02585,
        model.params.get("N") ?? 1.0,
        model.params.get("BV"),
        model.params.get("IBV") ?? 1.0e-3,
        model.params.get("CJO") ?? model.params.get("CJ") ?? model.params.get("CJ0") ?? 0.0,
        model.params.get("TT") ?? 0.0,
      ),
      junctionPotential: model.params.get("VJ") ?? model.params.get("PB") ?? 1.0,
      gradingCoefficient: model.params.get("M") ?? model.params.get("MJ") ?? 0.5,
      forwardBiasDepletionCoefficient: model.params.get("FC") ?? 0.5,
      saturationCurrentTemperatureExponent: model.params.get("XTI") ?? 3.0,
      energyGapElectronVolts: model.params.get("EG") ?? 1.11,
      seriesResistance: model.params.get("RS") ?? 0.0,
      flickerNoiseCoefficient: model.params.get("KF") ?? 0.0,
      flickerNoiseExponent: model.params.get("AF") ?? 1.0,
    };
  }
  if (prefix === "Q") {
    requireFields(fields, 5, "BJT");
    const model = models.get(fields[4].toLowerCase());
    if (model === undefined) {
      throw new NetlistParseError(
        `unknown model ${JSON.stringify(fields[4])} for BJT ${JSON.stringify(name)}`,
      );
    }
    if (model.kind !== "NPN" && model.kind !== "PNP") {
      throw new NetlistParseError(
        `model ${JSON.stringify(model.name)} has kind ${JSON.stringify(model.kind)}, expected "NPN" or "PNP"`,
      );
    }
    const saturationCurrent = model.params.get("IS") ?? 1.0e-14;
    const baseEmitterLeakageCurrent = model.params.get("ISE") ??
      (model.params.get("C2") ?? 0.0) * saturationCurrent;
    const baseCollectorLeakageCurrent = model.params.get("ISC") ??
      (model.params.get("C4") ?? 0.0) * saturationCurrent;
    const nominalTemperature = model.params.get("TNOM") ?? model.params.get("T_NOM");
    return bjt(
      name,
      fields[1],
      fields[2],
      fields[3],
      model.kind,
      saturationCurrent,
      model.params.get("BF") ??
        model.params.get("BETA") ??
        model.params.get("BETA_F") ??
        model.params.get("HFE") ??
        100.0,
      model.params.get("VT") ?? model.params.get("V_T") ?? 0.02585,
      model.params.get("CJE") ??
        model.params.get("CJE0") ??
        model.params.get("CBE") ??
        0.0,
      model.params.get("CJC") ??
        model.params.get("CJC0") ??
        model.params.get("CBC") ??
        0.0,
      model.params.get("TF") ?? 0.0,
      model.params.get("TR") ?? 0.0,
      model.params.get("XTI") ?? 3.0,
      model.params.get("EG") ?? 1.11,
      model.params.get("VAF") ?? model.params.get("VA") ?? 0.0,
      model.params.get("NF") ?? 1.0,
      model.params.get("NR") ?? 1.0,
      model.params.get("VJE") ?? model.params.get("PE") ?? 0.75,
      model.params.get("MJE") ?? model.params.get("ME") ?? 0.33,
      model.params.get("VJC") ?? model.params.get("PC") ?? 0.75,
      model.params.get("MJC") ?? model.params.get("MC") ?? 0.33,
      model.params.get("FC") ?? 0.5,
      model.params.get("VAR") ?? model.params.get("VB") ?? 0.0,
      model.params.get("IKF") ?? model.params.get("IK") ?? 0.0,
      baseEmitterLeakageCurrent,
      model.params.get("NE") ?? 1.0,
      baseCollectorLeakageCurrent,
      model.params.get("NC") ?? 2.0,
      model.params.get("XTB") ?? 0.0,
      model.params.get("BR") ?? model.params.get("BETA_R") ?? 1.0,
      model.params.get("IKR") ?? 0.0,
      nominalTemperature !== undefined ? nominalTemperature + 273.15 : undefined,
      model.params.get("KF") ?? 0.0,
      model.params.get("AF") ?? 1.0,
      model.params.get("PTF") ?? 0.0,
      model.params.get("XTF") ?? 0.0,
      model.params.get("ITF") ?? 0.0,
      model.params.get("VTF") ?? 0.0,
      model.params.get("RE") ?? 0.0,
      model.params.get("RC") ?? 0.0,
      model.params.get("RB") ?? 0.0,
      model.params.get("RBM"),
      model.params.get("IRB") ?? 0.0,
      model.params.get("XCJC") ?? 1.0,
    );
  }
  if (prefix === "J") {
    requireFields(fields, 5, "JFET");
    const model = models.get(fields[4].toLowerCase());
    if (model === undefined) {
      throw new NetlistParseError(
        `unknown model ${JSON.stringify(fields[4])} for JFET ${JSON.stringify(name)}`,
      );
    }
    if (model.kind !== "NJF" && model.kind !== "PJF") {
      throw new NetlistParseError(
        `model ${JSON.stringify(model.name)} has kind ${JSON.stringify(model.kind)}, expected "NJF" or "PJF"`,
      );
    }
    const polarity = model.kind as JfetPolarity;
    const nominalTemperature = model.params.get("TNOM") ?? model.params.get("T_NOM");
    return jfet(
      name,
      fields[1],
      fields[2],
      fields[3],
      polarity,
      model.params.get("BETA") ?? model.params.get("BET") ?? 1.0e-4,
      model.params.get("VTO") ??
        model.params.get("VT0") ??
        model.params.get("VTH") ??
        (polarity === "NJF" ? -2.0 : 2.0),
      model.params.get("LAMBDA") ?? model.params.get("LAM") ?? 0.0,
      model.params.get("CGS") ?? model.params.get("CGS0") ?? 0.0,
      model.params.get("CGD") ?? model.params.get("CGD0") ?? 0.0,
      model.params.get("KF") ?? 0.0,
      model.params.get("AF") ?? 1.0,
      model.params.get("PB") ?? model.params.get("VJ") ?? 1.0,
      model.params.get("FC") ?? 0.5,
      model.params.get("IS") ?? 1.0e-14,
      model.params.get("XTI") ?? 3.0,
      model.params.get("EG") ?? 1.11,
      model.params.get("B") ?? 1.0,
      model.params.get("NLEV") ?? 1.0,
      model.params.get("GDSNOI") ?? 1.0,
      model.params.get("RD") ?? 0.0,
      model.params.get("RS") ?? 0.0,
      model.params.get("TCV") ?? 0.0,
      model.params.get("VTOTC"),
      nominalTemperature !== undefined ? nominalTemperature + 273.15 : undefined,
      model.params.get("BEX") ?? 0.0,
      model.params.get("BETATCE"),
    );
  }
  if (prefix === "M") {
    requireMinFields(fields, 6, "MOSFET");
    const model = models.get(fields[5].toLowerCase());
    if (model === undefined) {
      throw new NetlistParseError(
        `unknown model ${JSON.stringify(fields[5])} for MOSFET ${JSON.stringify(name)}`,
      );
    }
    if (model.kind !== "NMOS" && model.kind !== "PMOS") {
      throw new NetlistParseError(
        `model ${JSON.stringify(model.name)} has kind ${JSON.stringify(model.kind)}, expected "NMOS" or "PMOS"`,
      );
    }
    const instanceParams = parseElementParams(fields.slice(6), "MOSFET");
    const drainSquares = instanceParams.get("NRD");
    if (drainSquares !== undefined && (!Number.isFinite(drainSquares) || drainSquares < 0.0)) {
      throw new NetlistParseError("MOSFET NRD must be finite and non-negative");
    }
    const sourceSquares = instanceParams.get("NRS");
    if (
      sourceSquares !== undefined &&
      (!Number.isFinite(sourceSquares) || sourceSquares < 0.0)
    ) {
      throw new NetlistParseError("MOSFET NRS must be finite and non-negative");
    }
    const drainArea = instanceParams.get("AD");
    if (drainArea !== undefined && (!Number.isFinite(drainArea) || drainArea < 0.0)) {
      throw new NetlistParseError("MOSFET AD must be finite and non-negative");
    }
    const sourceArea = instanceParams.get("AS");
    if (sourceArea !== undefined && (!Number.isFinite(sourceArea) || sourceArea < 0.0)) {
      throw new NetlistParseError("MOSFET AS must be finite and non-negative");
    }
    const drainPerimeter = instanceParams.get("PD");
    if (
      drainPerimeter !== undefined &&
      (!Number.isFinite(drainPerimeter) || drainPerimeter < 0.0)
    ) {
      throw new NetlistParseError("MOSFET PD must be finite and non-negative");
    }
    const sourcePerimeter = instanceParams.get("PS");
    if (
      sourcePerimeter !== undefined &&
      (!Number.isFinite(sourcePerimeter) || sourcePerimeter < 0.0)
    ) {
      throw new NetlistParseError("MOSFET PS must be finite and non-negative");
    }
    return mosfet(
      name,
      fields[1],
      fields[2],
      fields[3],
      fields[4],
      model.kind,
      mosfetParams(model, instanceParams),
    );
  }
  if (prefix === "G") {
    requireFields(fields, 6, "VCCS");
    return vccs(name, fields[1], fields[2], fields[3], fields[4], parseValue(fields[5]));
  }
  if (prefix === "E") {
    requireFields(fields, 6, "VCVS");
    return vcvs(name, fields[1], fields[2], fields[3], fields[4], parseValue(fields[5]));
  }
  if (prefix === "F") {
    requireFields(fields, 5, "CCCS");
    return cccs(name, fields[1], fields[2], fields[3], parseValue(fields[4]));
  }
  if (prefix === "H") {
    requireFields(fields, 5, "CCVS");
    return ccvs(name, fields[1], fields[2], fields[3], parseValue(fields[4]));
  }
  throw new NetlistParseError(`unsupported element ${JSON.stringify(name)}`);
}

function validateMutualInductors(circuit: Circuit): void {
  const inductors = new Set<string>();
  for (const element of circuit.elements()) {
    if (element.kind === "inductor") {
      inductors.add(element.name);
    }
  }
  for (const element of circuit.elements()) {
    if (element.kind !== "mutual-inductor") {
      continue;
    }
    if (!Number.isFinite(element.coupling)) {
      throw new NetlistParseError(`${element.name}: coupling must be finite`);
    }
    if (Math.abs(element.coupling) >= 1.0) {
      throw new NetlistParseError(`${element.name}: coupling magnitude must be less than one`);
    }
    if (element.primary === element.secondary) {
      throw new NetlistParseError(`${element.name}: coupled inductors must be distinct`);
    }
    if (!inductors.has(element.primary)) {
      throw new NetlistParseError(`${element.name}: referenced inductor ${JSON.stringify(element.primary)} was not found`);
    }
    if (!inductors.has(element.secondary)) {
      throw new NetlistParseError(`${element.name}: referenced inductor ${JSON.stringify(element.secondary)} was not found`);
    }
  }
}

function validateTransmissionLines(circuit: Circuit): void {
  for (const element of circuit.elements()) {
    if (element.kind !== "transmission-line") {
      continue;
    }
    if (!Number.isFinite(element.characteristicImpedanceOhms)) {
      throw new NetlistParseError(`${element.name}: characteristic impedance must be finite`);
    }
    if (element.characteristicImpedanceOhms <= 0.0) {
      throw new NetlistParseError(`${element.name}: characteristic impedance must be positive`);
    }
    if (!Number.isFinite(element.delaySeconds)) {
      throw new NetlistParseError(`${element.name}: delay must be finite`);
    }
    if (element.delaySeconds <= 0.0) {
      throw new NetlistParseError(`${element.name}: delay must be positive`);
    }
  }
}

function startSubckt(
  fields: readonly string[],
  lineNumber: number,
  subckts: ReadonlyMap<string, SubcktDefinition>,
): SubcktDefinition {
  requireMinFields(fields, 3, ".subckt");
  const name = fields[1];
  if (subckts.has(name.toLowerCase())) {
    throw new NetlistParseError(`duplicate .subckt definition ${JSON.stringify(name)}`);
  }
  return { name, pins: fields.slice(2), body: [], lineNumber };
}

function finishSubckt(definition: SubcktDefinition, fields: readonly string[]): void {
  if (fields.length > 2) {
    throw new NetlistParseError(".ends expects at most a subcircuit name");
  }
  if (fields.length === 2 && fields[1].toLowerCase() !== definition.name.toLowerCase()) {
    throw new NetlistParseError(
      `.ends ${JSON.stringify(fields[1])} does not match .subckt ${JSON.stringify(definition.name)}`,
    );
  }
}

function expandSubcktInstance(
  fields: readonly string[],
  subckts: ReadonlyMap<string, SubcktDefinition>,
  stack: readonly string[],
  models: ReadonlyMap<string, ModelCard>,
  budget: ParseBudget,
): Element[] {
  requireMinFields(fields, 3, "subcircuit instance");
  const instanceName = fields[0];
  const subcktName = fields[fields.length - 1];
  const definition = subckts.get(subcktName.toLowerCase());
  if (definition === undefined) {
    throw new NetlistParseError(`unknown subcircuit ${JSON.stringify(subcktName)}`);
  }
  if (stack.includes(definition.name.toLowerCase())) {
    const cycle = [...stack, definition.name.toLowerCase()].join(" -> ");
    throw new NetlistParseError(`recursive subcircuit expansion is not supported: ${cycle}`);
  }

  requireAtMost(stack.length + 1, MAX_SUBCIRCUIT_DEPTH, "subcircuit nesting depth");
  budget.instances += 1;
  requireAtMost(budget.instances, MAX_SUBCIRCUIT_INSTANCES, "subcircuit instance count");

  const actualNodes = fields.slice(1, -1);
  if (actualNodes.length !== definition.pins.length) {
    throw new NetlistParseError(
      `subcircuit ${JSON.stringify(definition.name)} expects ${definition.pins.length} pins, got ${actualNodes.length}`,
    );
  }

  const nodeMap = new Map<string, string>();
  for (let index = 0; index < definition.pins.length; index++) {
    nodeMap.set(definition.pins[index], actualNodes[index]);
    nodeMap.set(definition.pins[index].toLowerCase(), actualNodes[index]);
  }

  const elements: Element[] = [];
  const nextStack = [...stack, definition.name.toLowerCase()];
  for (const statement of definition.body) {
    if (statement.fields[0].startsWith(".")) {
      throw new NetlistParseError(
        `line ${statement.lineNumber}: directives inside .subckt are not supported`,
      );
    }
    const localFields = mapSubcktFields(statement.fields, instanceName, nodeMap);
    budget.characters += localFields.reduce((sum, field) => sum + field.length, 0);
    requireAtMost(budget.characters, MAX_EXPANDED_CHARACTERS, "expanded subcircuit text");
    if (elementPrefix(statement.fields[0]) === "X") {
      // One at a time: spreading a large array into push() overflows the stack.
      for (const element of expandSubcktInstance(localFields, subckts, nextStack, models, budget)) {
        elements.push(element);
      }
    } else {
      // Checked before the element exists.
      budget.elements += 1;
      requireAtMost(budget.elements, MAX_CIRCUIT_ELEMENTS, "circuit element count");
      elements.push(parseElement(localFields, models));
    }
  }
  return elements;
}

function mapSubcktFields(
  fields: readonly string[],
  instanceName: string,
  nodeMap: ReadonlyMap<string, string>,
): string[] {
  const mapped = [`${instanceName}.${fields[0]}`, ...fields.slice(1)];
  const prefix = fields[0][0].toUpperCase();
  if (["R", "C", "L", "V", "I", "D"].includes(prefix)) {
    requireMinFields(fields, 3, "subcircuit element");
    mapped[1] = mapSubcktNode(fields[1], instanceName, nodeMap);
    mapped[2] = mapSubcktNode(fields[2], instanceName, nodeMap);
  } else if (prefix === "Q" || prefix === "J") {
    requireMinFields(fields, 4, prefix === "Q" ? "subcircuit BJT" : "subcircuit JFET");
    mapped[1] = mapSubcktNode(fields[1], instanceName, nodeMap);
    mapped[2] = mapSubcktNode(fields[2], instanceName, nodeMap);
    mapped[3] = mapSubcktNode(fields[3], instanceName, nodeMap);
  } else if (prefix === "M") {
    requireMinFields(fields, 5, "subcircuit MOSFET");
    for (let index = 1; index < 5; index++) {
      mapped[index] = mapSubcktNode(fields[index], instanceName, nodeMap);
    }
  } else if (prefix === "E" || prefix === "G") {
    requireMinFields(fields, 5, "subcircuit controlled source");
    for (let index = 1; index < 5; index++) {
      mapped[index] = mapSubcktNode(fields[index], instanceName, nodeMap);
    }
  } else if (prefix === "F" || prefix === "H") {
    requireMinFields(fields, 4, "subcircuit current-controlled source");
    mapped[1] = mapSubcktNode(fields[1], instanceName, nodeMap);
    mapped[2] = mapSubcktNode(fields[2], instanceName, nodeMap);
    mapped[3] = mapSubcktSourceRef(fields[3], instanceName);
  } else if (prefix === "K") {
    requireFields(fields, 4, "subcircuit mutual inductor");
    mapped[1] = mapSubcktSourceRef(fields[1], instanceName);
    mapped[2] = mapSubcktSourceRef(fields[2], instanceName);
  } else if (prefix === "T") {
    requireMinFields(fields, 6, "subcircuit transmission line");
    for (let index = 1; index < 5; index++) {
      mapped[index] = mapSubcktNode(fields[index], instanceName, nodeMap);
    }
  } else if (prefix === "X") {
    for (let index = 1; index < fields.length - 1; index++) {
      mapped[index] = mapSubcktNode(fields[index], instanceName, nodeMap);
    }
  }
  return mapped;
}

function mapSubcktNode(
  node: string,
  instanceName: string,
  nodeMap: ReadonlyMap<string, string>,
): string {
  if (node.toLowerCase() === "0" || node.toLowerCase() === "gnd") {
    return node;
  }
  return nodeMap.get(node) ?? nodeMap.get(node.toLowerCase()) ?? `${instanceName}.${node}`;
}

function mapSubcktSourceRef(sourceName: string, instanceName: string): string {
  return sourceName.includes(".") ? sourceName : `${instanceName}.${sourceName}`;
}

function elementPrefix(name: string): string {
  const localName = name.split(".").at(-1) ?? name;
  return localName[0].toUpperCase();
}

function parseSourceValue(fields: readonly string[]): SourceSpec {
  if (fields.length === 0) {
    throw new NetlistParseError("source is missing a value");
  }
  if (fields[0].toUpperCase() === "DC") {
    if (fields.length < 2) {
      throw new NetlistParseError("DC source form requires a value");
    }
    return {
      dcValue: parseValue(fields[1]),
      ac: parseSourceAc(fields.slice(2)),
    };
  }
  if (fields[0].toUpperCase() === "AC") {
    return {
      dcValue: 0.0,
      ac: parseSourceAc(fields),
    };
  }
  if (fields.length === 1 && fields[0].includes("(")) {
    const waveform = parseWaveform(fields[0]);
    return { dcValue: waveform.valueAt(0.0), waveform };
  }
  if (/^(PWL|SIN|PULSE|EXP)\(/i.test(fields[0])) {
    const waveform = parseWaveform(fields.join(" "));
    return { dcValue: waveform.valueAt(0.0), waveform };
  }
  return {
    dcValue: parseValue(fields[0]),
    ac: parseSourceAc(fields.slice(1)),
  };
}

function parseSourceAc(
  fields: readonly string[],
): { readonly magnitude: number; readonly phaseDegrees: number } | undefined {
  if (fields.length === 0) {
    return undefined;
  }
  if (fields[0].toUpperCase() !== "AC") {
    throw new NetlistParseError(
      `unsupported source suffix ${JSON.stringify(fields.join(" "))}`,
    );
  }
  if (fields.length < 2) {
    throw new NetlistParseError("AC source form requires a magnitude");
  }
  if (fields.length > 3) {
    throw new NetlistParseError("AC source form accepts magnitude and optional phase");
  }
  return {
    magnitude: parseValue(fields[1]),
    phaseDegrees: fields.length >= 3 ? parseValue(fields[2]) : 0.0,
  };
}

function parseWaveform(token: string): Waveform {
  const match = /^\s*([A-Za-z]+)\((.*)\)\s*$/.exec(token);
  if (match === null) {
    throw new NetlistParseError(`invalid source waveform ${JSON.stringify(token)}`);
  }
  const kind = match[1].toUpperCase();
  const values = match[2]
    .trim()
    .split(/[\s,]+/)
    .filter((part) => part.length > 0)
    .map(parseValue);
  if (kind === "PWL") {
    if (values.length < 4 || values.length % 2 !== 0) {
      throw new NetlistParseError("PWL requires time/value pairs");
    }
    const points: Array<readonly [number, number]> = [];
    for (let index = 0; index < values.length; index += 2) {
      points.push([values[index], values[index + 1]]);
    }
    return new PwlWaveform(points);
  }
  if (kind === "SIN") {
    const padded = pad(values, 5, 0.0);
    return new SinWaveform(
      padded[0],
      values.length >= 2 ? padded[1] : 1.0,
      values.length >= 3 ? padded[2] : 1.0,
      padded[3],
      padded[4],
    );
  }
  if (kind === "PULSE") {
    const padded = pad(values, 7, 0.0);
    return new PulseWaveform(
      padded[0],
      values.length >= 2 ? padded[1] : 1.0,
      padded[2],
      padded[3],
      padded[4],
      values.length >= 6 ? padded[5] : 0.5,
      values.length >= 7 ? padded[6] : 1.0,
    );
  }
  if (kind === "EXP") {
    const padded = pad(values, 6, 0.0);
    return new ExpWaveform(
      padded[0],
      values.length >= 2 ? padded[1] : 1.0,
      padded[2],
      values.length >= 4 ? padded[3] : 1.0,
      values.length >= 5 ? padded[4] : 1.0,
      values.length >= 6 ? padded[5] : 1.0,
    );
  }
  throw new NetlistParseError(`unsupported source waveform ${JSON.stringify(kind)}`);
}

function parseDirective(fields: readonly string[], budget: ParseBudget): Analysis {
  const directive = fields[0].toLowerCase();
  if (directive === ".op") {
    requireFields(fields, 1, ".op");
    return { kind: "op" };
  }
  if (directive === ".tran") {
    requireMinFields(fields, 3, ".tran");
    const method = parseTranMethodOptions(fields.slice(3));
    const card: TranAnalysis = {
      kind: "tran",
      timeStep: parseValue(fields[1]),
      stopTime: parseValue(fields[2]),
    };
    if (card.timeStep > 0) {
      requireAtMost(card.stopTime / card.timeStep, MAX_SWEEP_POINTS, ".tran point count");
    }
    return method === undefined ? card : { ...card, method };
  }
  if (directive === ".dc") {
    if (fields.length !== 5 && fields.length !== 9) {
      throw new NetlistParseError(".dc requires one or two source start stop step axes");
    }
    const card: DcAnalysis = {
      kind: "dc",
      sourceName: fields[1],
      start: parseValue(fields[2]),
      stop: parseValue(fields[3]),
      step: parseValue(fields[4]),
    };
    const inner = dcAxisPoints(card.start, card.stop, card.step);
    const outer = fields.length === 5
      ? 1
      : dcAxisPoints(parseValue(fields[6]), parseValue(fields[7]), parseValue(fields[8]));
    requireAtMost(inner * outer, MAX_SWEEP_POINTS, ".dc point count");
    return fields.length === 5 ? card : {
      ...card,
      secondarySourceName: fields[5],
      secondaryStart: parseValue(fields[6]),
      secondaryStop: parseValue(fields[7]),
      secondaryStep: parseValue(fields[8]),
    };
  }
  if (directive === ".ac") {
    requireFields(fields, 5, ".ac");
    const card: AcAnalysis = {
      kind: "ac",
      mode: fields[1].toLowerCase(),
      points: Math.trunc(parseValue(fields[2])),
      startHz: parseValue(fields[3]),
      stopHz: parseValue(fields[4]),
    };
    requireAtMost(
      frequencyPoints(card.mode, card.points, card.startHz, card.stopHz, ".ac point count"),
      MAX_SWEEP_POINTS,
      ".ac point count",
    );
    return card;
  }
  if (directive === ".tf") {
    requireFields(fields, 3, ".tf");
    return {
      kind: "tf",
      outputNode: parseVoltageProbe(fields[1], ".tf"),
      inputSource: fields[2],
    };
  }
  if (directive === ".sens") {
    requireFields(fields, 2, ".sens");
    return {
      kind: "sens",
      outputNode: parseVoltageProbe(fields[1], ".sens"),
    };
  }
  if (directive === ".mc") {
    requireMinFields(fields, 3, ".mc");
    requireMaxFields(fields, 6, ".mc");
    const distribution = fields.length >= 5 ? fields[4].toLowerCase() : "gaussian";
    if (distribution !== "gaussian" && distribution !== "uniform") {
      throw new NetlistParseError(
        `.mc distribution must be "gaussian" or "uniform", got ${JSON.stringify(fields[4])}`,
      );
    }
    return {
      kind: "mc",
      outputNode: parseVoltageProbe(fields[1], ".mc"),
      nTrials: Math.trunc(parseValue(fields[2])),
      tolerance: fields.length >= 4 ? parseValue(fields[3]) : 0.05,
      distribution,
      seed: fields.length >= 6 ? Math.trunc(parseValue(fields[5])) : undefined,
    };
  }
  if (directive === ".noise") {
    requireMinFields(fields, 3, ".noise");
    const canonicalSweep = fields.length === 7 && ["lin", "dec", "oct"].includes(fields[3].toLowerCase());
    const frequenciesHz: number[] = canonicalSweep
      ? noiseSweepFrequencies(fields[3], fields[4], fields[5], fields[6], budget)
      : [];
    let temperature = 300.0;
    let temperatureIsExplicit = false;
    let tailIndex = canonicalSweep ? 7 : 3;
    while (tailIndex < fields.length) {
      const token = fields[tailIndex];
      const lowerToken = token.toLowerCase();
      if (lowerToken === "temp") {
        if (tailIndex + 1 >= fields.length) {
          throw new NetlistParseError(".noise temp requires a temperature value");
        }
        temperature = parseValue(fields[tailIndex + 1]);
        temperatureIsExplicit = true;
        tailIndex += 2;
      } else if (lowerToken.startsWith("temp=")) {
        temperature = parseValue(token.split("=", 2)[1]);
        temperatureIsExplicit = true;
        tailIndex += 1;
      } else {
        frequenciesHz.push(parseValue(token));
        tailIndex += 1;
      }
    }
    return {
      kind: "noise",
      outputNode: parseVoltageProbe(fields[1], ".noise"),
      inputSource: fields[2],
      frequenciesHz,
      temperature,
      ...(temperatureIsExplicit ? { temperatureIsExplicit: true } : {}),
    };
  }
  if (directive === ".temp") {
    requireMinFields(fields, 2, ".temp");
    return {
      kind: "temp",
      temperaturesCelsius: fields.slice(1).map(parseValue),
    };
  }
  if (directive === ".print") {
    requireMinFields(fields, 3, ".print");
    return {
      kind: "print",
      analysis: fields[1].toLowerCase(),
      probes: fields.slice(2).map((token) => parseOutputProbe(token, ".print")),
    };
  }
  if (directive === ".plot") {
    requireMinFields(fields, 3, ".plot");
    return {
      kind: "plot",
      analysis: fields[1].toLowerCase(),
      probes: fields.slice(2).map((token) => parseOutputProbe(token, ".plot")),
    };
  }
  if (directive === ".save") {
    requireMinFields(fields, 2, ".save");
    return {
      kind: "save",
      probes: fields.slice(1).map((token) => parseOutputProbe(token, ".save")),
    };
  }
  if (directive === ".probe") {
    return parseProbeCard(fields);
  }
  if (directive === ".measure" || directive === ".meas") {
    return parseMeasureCard(fields);
  }
  if (directive === ".four") {
    requireMinFields(fields, 3, ".four");
    return {
      kind: "four",
      frequencyHz: parseValue(fields[1]),
      probes: fields.slice(2).map((token) => parseOutputProbe(token, ".four")),
    };
  }
  if (directive === ".disto") {
    requireMinFields(fields, 6, ".disto");
    return {
      kind: "disto",
      mode: fields[1].toLowerCase(),
      points: Math.trunc(parseValue(fields[2])),
      startHz: parseValue(fields[3]),
      stopHz: parseValue(fields[4]),
      probes: fields.slice(5).map((token) => parseOutputProbe(token, ".disto")),
    };
  }
  if (directive === ".pz") {
    requireMinFields(fields, 3, ".pz");
    requireMaxFields(fields, 4, ".pz");
    const poleZeroKind = fields.length >= 4 ? fields[3].toLowerCase() : "pz";
    if (poleZeroKind !== "pole" && poleZeroKind !== "zero" && poleZeroKind !== "pz") {
      throw new NetlistParseError(
        `.pz kind must be "pole", "zero", or "pz", got ${JSON.stringify(fields[3])}`,
      );
    }
    return {
      kind: "pz",
      outputNode: parseVoltageProbe(fields[1], ".pz"),
      inputSource: fields[2],
      poleZeroKind,
    };
  }
  if (directive === ".options") {
    requireMinFields(fields, 2, ".options");
    return { kind: "options", values: parseOptions(fields.slice(1)) };
  }
  throw new NetlistParseError(`unsupported directive ${JSON.stringify(fields[0])}`);
}

function noiseSweepFrequencies(
  mode: string,
  pointCountToken: string,
  startToken: string,
  stopToken: string,
  budget: ParseBudget,
): number[] {
  const pointCountValue = parseValue(pointCountToken);
  if (!Number.isInteger(pointCountValue) || pointCountValue <= 0) {
    throw new NetlistParseError(".noise point count must be a positive integer");
  }
  const startHz = parseValue(startToken);
  const stopHz = parseValue(stopToken);
  if (startHz <= 0 || stopHz < startHz) {
    throw new NetlistParseError(".noise frequencies must be positive and stop must be >= start");
  }
  const pointCount = pointCountValue;
  // Every card keeps its frequencies, so they are counted across cards and
  // before the list exists.
  budget.noisePoints += frequencyPoints(
    mode.toLowerCase(), pointCount, startHz, stopHz, ".noise point count",
  );
  requireAtMost(budget.noisePoints, MAX_SWEEP_POINTS, ".noise point count");
  if (mode.toLowerCase() === "lin") {
    if (pointCount === 1) return [startHz];
    const step = (stopHz - startHz) / (pointCount - 1);
    return Array.from({ length: pointCount }, (_value, index) => startHz + index * step);
  }
  const base = mode.toLowerCase() === "dec" ? 10.0 : 2.0;
  const ratio = base ** (1.0 / pointCount);
  const epsilon = stopHz * 1.0e-12;
  const frequencies: number[] = [];
  for (let frequencyHz = startHz; frequencyHz <= stopHz + epsilon; frequencyHz *= ratio) {
    frequencies.push(frequencyHz);
  }
  return frequencies;
}

function parseProbeCard(fields: readonly string[]): ProbeAnalysis {
  requireMinFields(fields, 2, ".probe");
  let analysis: string | undefined;
  let probeTokens = fields.slice(1);
  if (fields.length >= 3 && isAnalysisSelector(fields[1])) {
    analysis = fields[1].toLowerCase();
    probeTokens = fields.slice(2);
  }
  return {
    kind: "probe",
    ...(analysis === undefined ? {} : { analysis }),
    probes: probeTokens.map((token) => parseOutputProbe(token, ".probe")),
  };
}

function parseMeasureCard(fields: readonly string[]): MeasureAnalysis {
  const directive = fields[0].toLowerCase();
  requireMinFields(fields, 5, directive);
  const operation = parseMeasureOperation(fields[3], directive);
  const options = parseMeasureOptions(fields.slice(5), directive);
  if (operation === "find" && !options.has("at") && fields[1].toLowerCase() !== "op" && fields[1].toLowerCase() !== "dcop") {
    throw new NetlistParseError(`${directive} FIND requires AT=<value>`);
  }
  if (operation !== "find" && options.has("at")) {
    throw new NetlistParseError(`${directive} ${operation.toUpperCase()} does not support AT=<value>`);
  }
  return {
    kind: "measure",
    analysis: fields[1].toLowerCase(),
    name: fields[2],
    operation,
    probe: parseOutputProbe(fields[4], directive),
    ...(options.has("at") ? { at: options.get("at")! } : {}),
    ...(options.has("from") ? { start: options.get("from")! } : {}),
    ...(options.has("to") ? { stop: options.get("to")! } : {}),
  };
}

function parseMeasureOperation(token: string, directive: string): MeasureOperation {
  const operation = token.toLowerCase();
  if (
    operation !== "find" &&
    operation !== "max" &&
    operation !== "min" &&
    operation !== "avg" &&
    operation !== "rms"
  ) {
    throw new NetlistParseError(
      `${directive} operation must be FIND, MAX, MIN, AVG, or RMS, got ${JSON.stringify(token)}`,
    );
  }
  return operation;
}

function parseMeasureOptions(tokens: readonly string[], directive: string): ReadonlyMap<string, number> {
  const options = new Map<string, number>();
  for (const token of tokens) {
    if (!token.includes("=")) {
      throw new NetlistParseError(`${directive} option must be KEY=value, got ${JSON.stringify(token)}`);
    }
    const equalsIndex = token.indexOf("=");
    const key = token.slice(0, equalsIndex).trim().toLowerCase();
    const rawValue = token.slice(equalsIndex + 1);
    if (key !== "at" && key !== "from" && key !== "to") {
      throw new NetlistParseError(`${directive} unsupported option ${JSON.stringify(key)}`);
    }
    if (options.has(key)) {
      throw new NetlistParseError(`${directive} duplicate option ${JSON.stringify(key)}`);
    }
    if (rawValue === "") {
      throw new NetlistParseError(`${directive} option ${JSON.stringify(key)} requires a value`);
    }
    options.set(key, parseValue(rawValue));
  }
  return options;
}

function isAnalysisSelector(token: string): boolean {
  return ["op", "dcop", "dc", "ac", "tran", "transient"].includes(token.toLowerCase());
}

function parseOptions(tokens: readonly string[]): ReadonlyMap<string, OptionValue> {
  const values = new Map<string, OptionValue>();
  for (const token of tokens) {
    if (token.includes("=")) {
      const equalsIndex = token.indexOf("=");
      const rawKey = token.slice(0, equalsIndex);
      const rawValue = token.slice(equalsIndex + 1);
      const key = rawKey.trim().toLowerCase();
      if (key.length === 0) {
        throw new NetlistParseError(`.options contains empty option name in ${JSON.stringify(token)}`);
      }
      if (rawValue === "") {
        throw new NetlistParseError(`.options ${JSON.stringify(key)} requires a value`);
      }
      values.set(
        key,
        key === "method" ? parseTransientMethod(rawValue, ".options method") : parseOptionValue(rawValue),
      );
    } else {
      const key = token.trim().toLowerCase();
      if (key.length === 0) {
        throw new NetlistParseError(".options contains an empty flag");
      }
      values.set(key, true);
    }
  }
  return values;
}

function parseTranMethodOptions(tokens: readonly string[]): TransientMethod | undefined {
  let method: TransientMethod | undefined;
  for (const token of tokens) {
    if (!token.includes("=")) {
      throw new NetlistParseError(
        `.tran unsupported trailing option ${JSON.stringify(token)}; use method=<euler|trap|gear2>`,
      );
    }
    const equalsIndex = token.indexOf("=");
    const key = token.slice(0, equalsIndex).trim().toLowerCase();
    const rawValue = token.slice(equalsIndex + 1);
    if (key !== "method") {
      throw new NetlistParseError(`.tran unsupported option ${JSON.stringify(key)}`);
    }
    if (rawValue === "") {
      throw new NetlistParseError(".tran method requires a value");
    }
    method = parseTransientMethod(rawValue, ".tran method");
  }
  return method;
}

function parseTransientMethod(rawValue: string, context: string): TransientMethod {
  const method = rawValue.trim().toLowerCase();
  if (method === "euler" || method === "trap" || method === "gear2") {
    return method;
  }
  throw new NetlistParseError(
    `${context} must be euler, trap, or gear2, got ${JSON.stringify(rawValue)}`,
  );
}

function parseOptionValue(rawValue: string): OptionValue {
  try {
    return parseValue(rawValue);
  } catch {
    return rawValue;
  }
}

function parseVoltageProbe(token: string, directive: string): string {
  const match = /^v\(([^()\s]+)\)$/i.exec(token);
  if (match === null) {
    throw new NetlistParseError(
      `${directive} output must be a voltage probe V(node), got ${JSON.stringify(token)}`,
    );
  }
  return match[1];
}

function parseOutputProbe(token: string, directive: string): OutputProbe {
  const match = /^([vi])\(([^()\s,]+)(?:,([^()\s,]+))?\)$/i.exec(token);
  if (match === null) {
    throw new NetlistParseError(
      `${directive} probe must be V(node[,node]) or I(element), got ${JSON.stringify(token)}`,
    );
  }
  const kind = match[1].toLowerCase() === "v" ? "voltage" : "current";
  if (kind === "current" && match[3] !== undefined) {
    throw new NetlistParseError(`${directive} probe must be V(node[,node]) or I(element), got ${JSON.stringify(token)}`);
  }
  return { kind, target: match[2], ...(match[3] === undefined ? {} : { negativeTarget: match[3] }) };
}

function splitFields(line: string): string[] {
  const fields: string[] = [];
  let current = "";
  let depth = 0;
  for (const char of line) {
    if (/\s/.test(char) && depth === 0) {
      if (current.length > 0) {
        fields.push(current);
        current = "";
      }
      continue;
    }
    if (char === "(") {
      depth += 1;
    } else if (char === ")") {
      depth -= 1;
      if (depth < 0) {
        throw new NetlistParseError("unmatched closing parenthesis");
      }
    }
    current += char;
  }
  if (depth !== 0) {
    throw new NetlistParseError("unclosed parenthesis");
  }
  if (current.length > 0) {
    fields.push(current);
  }
  return fields;
}

function stripInlineComment(line: string): string {
  return line.split(";", 1)[0];
}

function berkeleyLogicalCards(text: string): { title: string | undefined; cards: LogicalCard[] } {
  const cards: LogicalCard[] = [];
  let pending: LogicalCard | undefined;
  let title: string | undefined;
  let sawContent = false;

  for (const [index, rawLine] of text.split(/\r?\n/).entries()) {
    const lineNumber = index + 1;
    const stripped = stripInlineComment(rawLine).trim();
    if (stripped.length === 0) {
      continue;
    }
    if (stripped.startsWith("*")) {
      if (!sawContent && title === undefined) {
        const candidate = stripped.slice(1).trim();
        title = candidate.length > 0 ? candidate : undefined;
      }
      continue;
    }
    if (stripped.startsWith("+")) {
      if (pending === undefined) {
        throw new NetlistParseError(
          `line ${lineNumber}: SPICE_SYNTAX_CONTINUATION_WITHOUT_CARD: `
          + "continuation line appears before any logical SPICE card",
        );
      }
      const continuation = stripped.slice(1).trim();
      if (continuation.length > 0) {
        pending = { ...pending, text: `${pending.text} ${continuation}` };
      }
      continue;
    }

    sawContent = true;
    if (pending !== undefined) {
      cards.push(pending);
    }
    pending = { lineNumber, text: stripped };
  }

  if (pending !== undefined) {
    cards.push(pending);
  }
  return { title, cards };
}

function lineError(lineNumber: number, error: unknown): NetlistParseError {
  const message = error instanceof Error ? error.message : String(error);
  return new NetlistParseError(`line ${lineNumber}: ${message}`);
}

function requireFields(fields: readonly string[], count: number, label: string): void {
  if (fields.length !== count) {
    throw new NetlistParseError(`${label} expects ${count} fields, got ${fields.length}`);
  }
}

function requireMinFields(fields: readonly string[], count: number, label: string): void {
  if (fields.length < count) {
    throw new NetlistParseError(
      `${label} expects at least ${count} fields, got ${fields.length}`,
    );
  }
}

function requireMaxFields(fields: readonly string[], count: number, label: string): void {
  if (fields.length > count) {
    throw new NetlistParseError(`${label} expects at most ${count} fields, got ${fields.length}`);
  }
}

function pad(values: readonly number[], count: number, defaultValue: number): number[] {
  return [
    ...values,
    ...Array.from({ length: Math.max(0, count - values.length) }, () => defaultValue),
  ];
}

export { dcOp };
