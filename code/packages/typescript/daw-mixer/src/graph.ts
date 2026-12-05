/**
 * Acyclic aux/submix bus routing graph (`StudioMixer`, `DAW02`).
 *
 * ```text
 *   Strip 0..S-1 ──► [targetBus + pre/post AuxSends]
 *                          │
 *                          ▼
 *   Bus k (topo order) ──► [pre-fader sends] ─► [gain/mute/pan/limiter] ─┬─► parentBus
 *                                                                        └─► [post-fader sends]
 *                          │
 *                          ▼
 *   Bus 0 (Master) ──► outMaster (written atomically after full pass succeeds)
 * ```
 *
 * Every routing change (`setBusParent`, `addBusSend`) runs iterative Kahn's
 * topological sort (**CWE-674 / CWE-835**) on a candidate edge list before
 * committing state, rejecting any self-loop or multi-hop cycle fail-closed.
 */

import {
  assertBlocksDisjoint,
  isGenuineAuxSend,
  isGenuineChannelStrip,
} from "./_internal.js";
import { assertAudioBlock, AudioBlock } from "./block.js";
import {
  checkedSampleCount,
  clampNumber,
  CycleDetectedError,
  dbToLinear,
  DimensionMismatchError,
  flushDenormalUnchecked,
  InvalidInputError,
  InvalidRoutingError,
  LimitExceededError,
  MAX_BUSES,
  MAX_SENDS,
  MAX_STRIPS,
  NonFiniteOutputError,
  OutOfRangeError,
  safeFormatValue,
  validateBoolean,
  validateGainLinear,
  validatePan,
  validateRawFinite,
  validateSafeNonNegInt,
  validateSampleRate,
} from "./error.js";
import { SafetyLimiter, type SafetyLimiterConfig } from "./limiter.js";
import { AuxSend, channelPanGain, ChannelStrip, SoloMode, validateSoloMode } from "./strip.js";

interface BusState {
  gainLinear: number;
  mute: boolean;
  polarityInvert: boolean;
  pan: number;
  parentBus: number | null;
  readonly sends: AuxSend[];
  limiter: SafetyLimiter | null;
}

const busStateMap = new WeakMap<Bus, BusState>();

function getBusState(bus: Bus): BusState {
  const state = busStateMap.get(bus);
  if (state === undefined) {
    throw new InvalidInputError(`bus must be a Bus; got ${safeFormatValue(bus)}`);
  }
  return state;
}

/**
 * Unity-center (`0 dB`) stereo/multichannel balance law for buses:
 * - `pan == 0.0` -> `[1.0, 1.0]` (unity pass-through across arbitrary bus depth)
 * - `pan < 0.0`  -> `[1.0, sin((pan + 1.0) * π/2)]`
 * - `pan > 0.0`  -> `[cos(pan * π/2), 1.0]`
 */
function busBalanceGains(pan: number): [number, number] {
  const p = validatePan(pan);
  if (p === 0.0) {
    return [1.0, 1.0];
  }
  if (p === -1.0) {
    return [1.0, 0.0];
  }
  if (p === 1.0) {
    return [0.0, 1.0];
  }
  if (p < 0.0) {
    const right = flushDenormalUnchecked(
      clampNumber(Math.sin((p + 1.0) * (Math.PI / 2.0)), 0.0, 1.0)
    );
    return [1.0, right];
  }
  const left = flushDenormalUnchecked(clampNumber(Math.cos(p * (Math.PI / 2.0)), 0.0, 1.0));
  return [left, 1.0];
}

function applyBusStage(busState: BusState, input: AudioBlock, output: AudioBlock): void {
  if (busState.mute || busState.gainLinear === 0.0) {
    output.clear();
    return;
  }
  const channels = input.channels;
  const frames = input.frames;
  const panGains = busBalanceGains(busState.pan);
  const polarity = busState.polarityInvert ? -1.0 : 1.0;

  const chGains = new Float64Array(channels);
  for (let ch = 0; ch < channels; ch++) {
    const panMul = busState.pan === 0.0 ? 1.0 : channelPanGain(panGains, ch, channels);
    const g = polarity * busState.gainLinear * panMul;
    if (!Number.isFinite(g)) {
      throw new NonFiniteOutputError();
    }
    chGains[ch] = g;
  }

  for (let ch = 0; ch < channels; ch++) {
    const g = chGains[ch];
    const src = input.channelMut(ch);
    for (let f = 0; f < frames; f++) {
      const v = src[f] * g;
      if (!Number.isFinite(v)) {
        throw new NonFiniteOutputError();
      }
    }
  }

  for (let ch = 0; ch < channels; ch++) {
    const g = chGains[ch];
    const src = input.channelMut(ch);
    const dst = output.channelMut(ch);
    for (let f = 0; f < frames; f++) {
      dst[f] = flushDenormalUnchecked(src[f] * g);
    }
  }
}

/** Iterative Kahn topological sort over bus parent and send edges (CWE-674 / CWE-835). */
function kahnToposort(buses: readonly Bus[]): number[] | null {
  const n = buses.length;
  const inDegree = new Int32Array(n);
  const outgoing: number[][] = new Array<number[]>(n);
  for (let i = 0; i < n; i++) {
    outgoing[i] = [];
  }

  for (let src = 0; src < n; src++) {
    const state = getBusState(buses[src]);
    if (state.parentBus !== null) {
      const parent = state.parentBus;
      if (parent >= n || parent === src) {
        return null;
      }
      outgoing[src].push(parent);
      inDegree[parent]++;
    }
    for (let s = 0; s < state.sends.length; s++) {
      const dst = state.sends[s].busIndex;
      if (dst >= n || dst === src) {
        return null;
      }
      outgoing[src].push(dst);
      inDegree[dst]++;
    }
  }

  const queue: number[] = [];
  for (let node = 0; node < n; node++) {
    if (inDegree[node] === 0) {
      queue.push(node);
    }
  }

  const order: number[] = [];
  let qHead = 0;
  while (qHead < queue.length) {
    const u = queue[qHead++];
    order.push(u);
    const neighbors = outgoing[u];
    for (let i = 0; i < neighbors.length; i++) {
      const v = neighbors[i];
      inDegree[v]--;
      if (inDegree[v] === 0) {
        queue.push(v);
      }
    }
  }

  return order.length === n ? order : null;
}

/** Routing and processing bus inside `StudioMixer`. */
export class Bus {
  constructor(parentBus: number | null = null) {
    let validParent: number | null = null;
    if (parentBus !== null) {
      const idx = validateSafeNonNegInt("parent_bus", parentBus);
      if (idx >= MAX_BUSES) {
        throw new InvalidRoutingError(`parent_bus ${idx} >= MAX_BUSES (${MAX_BUSES})`);
      }
      validParent = idx;
    }
    busStateMap.set(this, {
      gainLinear: 1.0,
      mute: false,
      polarityInvert: false,
      pan: 0.0,
      parentBus: validParent,
      sends: [],
      limiter: null,
    });
  }

  /** Current linear bus fader gain. */
  get gainLinear(): number {
    return getBusState(this).gainLinear;
  }

  /** Whether this bus is muted. */
  get isMuted(): boolean {
    return getBusState(this).mute;
  }

  /** Whether bus polarity is inverted. */
  get isPolarityInverted(): boolean {
    return getBusState(this).polarityInvert;
  }

  /** Current bus pan in `[-1.0, 1.0]`. */
  get pan(): number {
    return getBusState(this).pan;
  }

  /** Optional parent bus index (`null` for root / Master output buses). */
  get parentBus(): number | null {
    return getBusState(this).parentBus;
  }

  /** Configured bus-to-bus aux sends (snapshot copy). */
  get sends(): readonly AuxSend[] {
    return getBusState(this).sends.slice();
  }

  /** Optional safety limiter attached to this bus (cloned snapshot if present). */
  get limiter(): SafetyLimiter | null {
    const lim = getBusState(this).limiter;
    return lim ? lim.clone() : null;
  }

  /** Deep-clone this `Bus`. */
  clone(): Bus {
    const src = getBusState(this);
    const copy = new Bus(src.parentBus);
    const dst = getBusState(copy);
    dst.gainLinear = src.gainLinear;
    dst.mute = src.mute;
    dst.polarityInvert = src.polarityInvert;
    dst.pan = src.pan;
    for (const s of src.sends) {
      dst.sends.push(new AuxSend(s.busIndex, s.levelLinear, s.preFader));
    }
    dst.limiter = src.limiter ? src.limiter.clone() : null;
    return copy;
  }

  /** Structural equality check (used to verify atomic non-mutation on cycle rejection). */
  equals(other: unknown): boolean {
    if (!(other instanceof Bus) || !busStateMap.has(other)) return false;
    const a = getBusState(this);
    const b = getBusState(other);
    if (
      !Object.is(a.gainLinear, b.gainLinear) ||
      a.mute !== b.mute ||
      a.polarityInvert !== b.polarityInvert ||
      !Object.is(a.pan, b.pan) ||
      a.parentBus !== b.parentBus ||
      a.sends.length !== b.sends.length
    ) {
      return false;
    }
    for (let i = 0; i < a.sends.length; i++) {
      if (!a.sends[i].equals(b.sends[i])) return false;
    }
    if ((a.limiter === null) !== (b.limiter === null)) return false;
    return true;
  }
}

/** Studio mixer combining `ChannelStrip`s, acyclic `Bus` routing, and master limiting. */
export class StudioMixer {
  readonly #channels: number;
  readonly #frames: number;
  readonly #sampleRateHz: number;
  #buses: Bus[];
  readonly #strips: ChannelStrip[];
  #topoOrder: number[];

  /**
   * Construct a `StudioMixer` with `busCount` (`1..=MAX_BUSES`) buses.
   *
   * Bus `0` is the Master root bus (`parentBus: null`). Additional buses
   * (`1..busCount - 1`) default to `parentBus: 0`.
   */
  constructor(channels: number, frames: number, sampleRateHz: number, busCount: number) {
    checkedSampleCount(channels, frames);
    const sr = validateSampleRate(sampleRateHz);
    const count = validateSafeNonNegInt("bus_count", busCount);
    if (count === 0) {
      throw new OutOfRangeError("bus_count", "bus_count must be >= 1");
    }
    if (count > MAX_BUSES) {
      throw new LimitExceededError("MAX_BUSES", count, MAX_BUSES);
    }

    const buses: Bus[] = new Array<Bus>(count);
    for (let i = 0; i < count; i++) {
      buses[i] = new Bus(i === 0 ? null : 0);
    }
    const topoOrder = kahnToposort(buses);
    if (topoOrder === null) {
      throw new CycleDetectedError(0, 0);
    }

    this.#channels = channels;
    this.#frames = frames;
    this.#sampleRateHz = sr;
    this.#buses = buses;
    this.#strips = [];
    this.#topoOrder = topoOrder;
  }

  /** Block channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Block frame count. */
  get frames(): number {
    return this.#frames;
  }

  /** Sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured buses (`0..busCount`, cloned snapshots). */
  get buses(): readonly Bus[] {
    return this.#buses.map((b) => b.clone());
  }

  /** Configured channel strips (`0..stripCount`, cloned snapshots). */
  get strips(): readonly ChannelStrip[] {
    return this.#strips.map((s) => s.clone());
  }

  /** Current valid iterative Kahn topological evaluation order of bus indices. */
  get topoOrder(): readonly number[] {
    return this.#topoOrder.slice();
  }

  /** Total number of aux sends across all strips and buses (`<= MAX_SENDS`). */
  totalSends(): number {
    let total = 0;
    for (let i = 0; i < this.#strips.length; i++) {
      total += this.#strips[i].sends.length;
    }
    for (let i = 0; i < this.#buses.length; i++) {
      total += getBusState(this.#buses[i]).sends.length;
    }
    return total;
  }

  /** Add a `ChannelStrip` after validating strip/bus/send bounds. */
  addStrip(strip: ChannelStrip): number {
    if (!(strip instanceof ChannelStrip) || !isGenuineChannelStrip(strip)) {
      throw new InvalidInputError(`strip must be a ChannelStrip; got ${safeFormatValue(strip)}`);
    }
    if (this.#strips.length >= MAX_STRIPS) {
      throw new LimitExceededError("MAX_STRIPS", this.#strips.length + 1, MAX_STRIPS);
    }
    this.#validateBusIndex(strip.targetBus);
    const stripSends = strip.sends;
    for (let i = 0; i < stripSends.length; i++) {
      this.#validateBusIndex(stripSends[i].busIndex);
    }
    const newTotalSends = this.totalSends() + stripSends.length;
    if (newTotalSends > MAX_SENDS) {
      throw new LimitExceededError("MAX_SENDS", newTotalSends, MAX_SENDS);
    }

    const idx = this.#strips.length;
    this.#strips.push(strip.clone());
    return idx;
  }

  /** Read-only snapshot of a strip by index. */
  strip(stripIdx: number): ChannelStrip {
    const idx = this.#validateStripIndex(stripIdx);
    return this.#strips[idx].clone();
  }

  /** Set linear fader gain on strip `stripIdx`. */
  setStripGainLinear(stripIdx: number, gain: number): void {
    const idx = this.#validateStripIndex(stripIdx);
    this.#strips[idx].setGainLinear(gain);
  }

  /** Set dBFS fader gain on strip `stripIdx`. */
  setStripGainDb(stripIdx: number, db: number): void {
    const idx = this.#validateStripIndex(stripIdx);
    this.#strips[idx].setGainDb(db);
  }

  /** Set mute flag on strip `stripIdx`. */
  setStripMute(stripIdx: number, mute: boolean): void {
    const idx = this.#validateStripIndex(stripIdx);
    this.#strips[idx].setMute(mute);
  }

  /** Set polarity inversion on strip `stripIdx`. */
  setStripPolarityInvert(stripIdx: number, invert: boolean): void {
    const idx = this.#validateStripIndex(stripIdx);
    this.#strips[idx].setPolarityInvert(invert);
  }

  /** Set constant-power pan on strip `stripIdx`. */
  setStripPan(stripIdx: number, pan: number): void {
    const idx = this.#validateStripIndex(stripIdx);
    this.#strips[idx].setPan(pan);
  }

  /** Retarget strip `stripIdx` to `targetBus`, validating against `busCount`. */
  setStripTargetBus(stripIdx: number, targetBus: number): void {
    const sIdx = this.#validateStripIndex(stripIdx);
    const bIdx = this.#validateBusIndex(targetBus);
    this.#strips[sIdx].setTargetBus(bIdx);
  }

  /** Add an `AuxSend` to strip `stripIdx`, enforcing `busCount` and `MAX_SENDS`. */
  addStripSend(stripIdx: number, send: AuxSend): void {
    const sIdx = this.#validateStripIndex(stripIdx);
    if (!(send instanceof AuxSend) || !isGenuineAuxSend(send)) {
      throw new InvalidInputError(`send must be an AuxSend; got ${safeFormatValue(send)}`);
    }
    this.#validateBusIndex(send.busIndex);
    const currentSends = this.totalSends();
    if (currentSends >= MAX_SENDS) {
      throw new LimitExceededError("MAX_SENDS", currentSends + 1, MAX_SENDS);
    }
    this.#strips[sIdx].addSend(send);
  }

  /** Toggle solo on `stripIdx` using `SoloMode.Exclusive` or `SoloMode.Multi`. */
  setStripSolo(stripIdx: number, solo: boolean, mode: SoloMode): void {
    const sIdx = this.#validateStripIndex(stripIdx);
    const soloBool = validateBoolean("solo", solo);
    const validMode = validateSoloMode(mode);
    if (soloBool && validMode === SoloMode.Exclusive) {
      for (let i = 0; i < this.#strips.length; i++) {
        this.#strips[i].setSolo(false);
      }
    }
    this.#strips[sIdx].setSolo(soloBool);
  }

  /** Configure linear gain on bus `busIdx`. */
  setBusGainLinear(busIdx: number, gain: number): void {
    const bIdx = this.#validateBusIndex(busIdx);
    getBusState(this.#buses[bIdx]).gainLinear = validateGainLinear(gain);
  }

  /** Configure dBFS gain on bus `busIdx`. */
  setBusGainDb(busIdx: number, db: number): void {
    const bIdx = this.#validateBusIndex(busIdx);
    getBusState(this.#buses[bIdx]).gainLinear = dbToLinear(db);
  }

  /** Set mute flag on bus `busIdx`. */
  setBusMute(busIdx: number, mute: boolean): void {
    const bIdx = this.#validateBusIndex(busIdx);
    getBusState(this.#buses[bIdx]).mute = validateBoolean("mute", mute);
  }

  /** Set polarity inversion on bus `busIdx`. */
  setBusPolarityInvert(busIdx: number, invert: boolean): void {
    const bIdx = this.#validateBusIndex(busIdx);
    getBusState(this.#buses[bIdx]).polarityInvert = validateBoolean("invert", invert);
  }

  /** Set pan on bus `busIdx`. */
  setBusPan(busIdx: number, pan: number): void {
    const bIdx = this.#validateBusIndex(busIdx);
    getBusState(this.#buses[bIdx]).pan = validatePan(pan);
  }

  /** Attach or remove a `SafetyLimiter` on bus `busIdx`. */
  setBusLimiter(busIdx: number, config: SafetyLimiterConfig | null): void {
    const bIdx = this.#validateBusIndex(busIdx);
    const state = getBusState(this.#buses[bIdx]);
    if (config === null) {
      state.limiter = null;
      return;
    }
    if (config === undefined) {
      throw new InvalidInputError("SafetyLimiterConfig must be an object or null; got undefined");
    }
    state.limiter = new SafetyLimiter(this.#channels, this.#sampleRateHz, config);
  }

  /** Set `parentBus` for `busIdx` atomically, rejecting any cycle (CWE-674 / CWE-835). */
  setBusParent(busIdx: number, parentBus: number | null): void {
    const bIdx = this.#validateBusIndex(busIdx);
    let validParent: number | null = null;
    if (parentBus !== null) {
      if (parentBus === undefined) {
        throw new InvalidRoutingError("parent_bus must be a bus index or null");
      }
      validParent = this.#validateBusIndex(parentBus);
      if (validParent === bIdx) {
        throw new CycleDetectedError(bIdx, validParent);
      }
    }

    const candidate = this.#buses.map((b) => b.clone());
    getBusState(candidate[bIdx]).parentBus = validParent;
    const order = kahnToposort(candidate);
    if (order === null) {
      throw new CycleDetectedError(bIdx, validParent ?? bIdx);
    }
    this.#buses = candidate;
    this.#topoOrder = order;
  }

  /**
   * Add an aux send from `sourceBus` to `send.busIndex` atomically,
   * rejecting capacity overflows (`MAX_SENDS`) and routing cycles (CWE-674 / CWE-835).
   */
  addBusSend(sourceBus: number, send: AuxSend): void {
    const srcIdx = this.#validateBusIndex(sourceBus);
    if (!(send instanceof AuxSend) || !isGenuineAuxSend(send)) {
      throw new InvalidInputError(`send must be an AuxSend; got ${safeFormatValue(send)}`);
    }
    const dstIdx = this.#validateBusIndex(send.busIndex);
    const currentSends = this.totalSends();
    if (currentSends >= MAX_SENDS) {
      throw new LimitExceededError("MAX_SENDS", currentSends + 1, MAX_SENDS);
    }
    const clean = new AuxSend(dstIdx, send.levelLinear, send.preFader);
    if (srcIdx === clean.busIndex) {
      throw new CycleDetectedError(srcIdx, clean.busIndex);
    }

    const candidate = this.#buses.map((b) => b.clone());
    getBusState(candidate[srcIdx]).sends.push(clean);
    const order = kahnToposort(candidate);
    if (order === null) {
      throw new CycleDetectedError(srcIdx, clean.busIndex);
    }
    this.#buses = candidate;
    this.#topoOrder = order;
  }

  /**
   * Render all strips through the acyclic bus graph and copy Master (`bus 0`)
   * into `outMaster`.
   *
   * **Atomic error guarantee**: `outMaster` is never modified if any validation
   * or arithmetic check fails, and `outMaster` must not alias any strip input.
   */
  process(stripInputs: readonly AudioBlock[], outMaster: AudioBlock): void {
    assertAudioBlock(outMaster, "outMaster");
    this.#validateBlockGeometry(outMaster);
    if (!Array.isArray(stripInputs)) {
      throw new InvalidInputError(
        `stripInputs must be an array of AudioBlock; got ${safeFormatValue(stripInputs)}`
      );
    }
    for (let i = 0; i < stripInputs.length; i++) {
      assertAudioBlock(stripInputs[i], `stripInputs[${i}]`);
      assertBlocksDisjoint(stripInputs[i], outMaster);
    }

    const busBlocks = this.processWithBusOutputs(stripInputs);
    outMaster.copyFrom(busBlocks[0]);
  }

  /** Render all strips through the acyclic bus graph and return every bus buffer. */
  processWithBusOutputs(stripInputs: readonly AudioBlock[]): AudioBlock[] {
    if (!Array.isArray(stripInputs)) {
      throw new InvalidInputError(
        `stripInputs must be an array of AudioBlock; got ${safeFormatValue(stripInputs)}`
      );
    }
    const totalSends = this.totalSends();
    if (totalSends > MAX_SENDS) {
      throw new LimitExceededError("MAX_SENDS", totalSends, MAX_SENDS);
    }
    if (stripInputs.length !== this.#strips.length) {
      throw new DimensionMismatchError(
        `${this.#strips.length} strip input blocks`,
        `${stripInputs.length} strip input blocks`
      );
    }
    for (let i = 0; i < stripInputs.length; i++) {
      const blk = stripInputs[i];
      assertAudioBlock(blk, `stripInputs[${i}]`);
      this.#validateBlockGeometry(blk);
      for (let ch = 0; ch < blk.channels; ch++) {
        const buf = blk.channelMut(ch);
        for (let f = 0; f < blk.frames; f++) {
          validateRawFinite("sample", buf[f]);
        }
      }
    }

    const busCount = this.#buses.length;
    const busBlocks: AudioBlock[] = new Array<AudioBlock>(busCount);
    for (let i = 0; i < busCount; i++) {
      busBlocks[i] = new AudioBlock(this.#channels, this.#frames, this.#sampleRateHz);
    }

    let anySolo = false;
    for (let i = 0; i < this.#strips.length; i++) {
      if (this.#strips[i].isSoloed) {
        anySolo = true;
        break;
      }
    }
    const scratch = new AudioBlock(this.#channels, this.#frames, this.#sampleRateHz);

    // 1. Render every channel strip into its target bus and pre/post aux sends.
    for (let i = 0; i < this.#strips.length; i++) {
      const strip = this.#strips[i];
      const input = stripInputs[i];
      this.#validateBusIndex(strip.targetBus);
      const sends = strip.sends;
      let hasPre = false;
      for (let s = 0; s < sends.length; s++) {
        this.#validateBusIndex(sends[s].busIndex);
        if (sends[s].preFader) {
          hasPre = true;
        }
      }

      // Pre-fader sends tap post-polarity, pre-fader/pre-mute/pre-pan.
      if (hasPre) {
        const pol = strip.isPolarityInverted ? -1.0 : 1.0;
        scratch.clear();
        scratch.accumulateFrom(input, pol);
        for (let s = 0; s < sends.length; s++) {
          const send = sends[s];
          if (send.preFader && send.levelLinear > 0.0) {
            busBlocks[send.busIndex].accumulateFrom(scratch, send.levelLinear);
          }
        }
      }

      // Post-fader main + post-fader aux sends.
      strip.processInto(input, anySolo, scratch);
      busBlocks[strip.targetBus].accumulateFrom(scratch, 1.0);
      for (let s = 0; s < sends.length; s++) {
        const send = sends[s];
        if (!send.preFader && send.levelLinear > 0.0) {
          busBlocks[send.busIndex].accumulateFrom(scratch, send.levelLinear);
        }
      }
    }

    // 2. Evaluate buses iteratively in Kahn topological order.
    //    Clone limiters so errors never commit partial limiter state on `this`.
    const busStates = this.#buses.map((b) => getBusState(b));
    const busLimiters: (SafetyLimiter | null)[] = busStates.map((b) =>
      b.limiter ? b.limiter.clone() : null
    );

    for (let k = 0; k < this.#topoOrder.length; k++) {
      const u = this.#topoOrder[k];
      const bus = busStates[u];

      // Pre-fader bus sends (post-polarity, pre-fader/mute/pan).
      let hasPre = false;
      for (let s = 0; s < bus.sends.length; s++) {
        if (bus.sends[s].preFader) {
          hasPre = true;
          break;
        }
      }
      if (hasPre) {
        const pol = bus.polarityInvert ? -1.0 : 1.0;
        scratch.clear();
        scratch.accumulateFrom(busBlocks[u], pol);
        for (let s = 0; s < bus.sends.length; s++) {
          const send = bus.sends[s];
          if (send.preFader && send.levelLinear > 0.0) {
            busBlocks[send.busIndex].accumulateFrom(scratch, send.levelLinear);
          }
        }
      }

      // Apply bus polarity, gain, mute, pan into scratch, then optional limiter, then copy back.
      applyBusStage(bus, busBlocks[u], scratch);
      const limiter = busLimiters[u];
      if (limiter !== null) {
        limiter.processBlock(scratch);
      }
      busBlocks[u].copyFrom(scratch);

      // Post-fader bus sends.
      for (let s = 0; s < bus.sends.length; s++) {
        const send = bus.sends[s];
        if (!send.preFader && send.levelLinear > 0.0) {
          busBlocks[send.busIndex].accumulateFrom(scratch, send.levelLinear);
        }
      }

      // Route to parent bus if any.
      if (bus.parentBus !== null) {
        busBlocks[bus.parentBus].accumulateFrom(scratch, 1.0);
      }
    }

    for (let i = 0; i < busStates.length; i++) {
      busStates[i].limiter = busLimiters[i];
    }

    return busBlocks;
  }

  #validateBusIndex(busIdx: number): number {
    const idx = validateSafeNonNegInt("bus_idx", busIdx);
    if (idx >= this.#buses.length) {
      throw new InvalidRoutingError(`bus index ${idx} >= bus_count (${this.#buses.length})`);
    }
    return idx;
  }

  #validateStripIndex(stripIdx: number): number {
    const idx = validateSafeNonNegInt("strip_idx", stripIdx);
    if (idx >= this.#strips.length) {
      throw new OutOfRangeError("strip_idx", `strip ${idx} >= ${this.#strips.length}`);
    }
    return idx;
  }

  #validateBlockGeometry(block: AudioBlock): void {
    if (block.channels !== this.#channels || block.frames !== this.#frames) {
      throw new DimensionMismatchError(
        `${this.#channels}ch x ${this.#frames}fr`,
        `${block.channels}ch x ${block.frames}fr`
      );
    }
    if (Math.abs(block.sampleRateHz - this.#sampleRateHz) > Number.EPSILON) {
      throw new DimensionMismatchError(`${this.#sampleRateHz} Hz`, `${block.sampleRateHz} Hz`);
    }
  }
}
