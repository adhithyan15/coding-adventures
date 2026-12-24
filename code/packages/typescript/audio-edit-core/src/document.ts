/**
 * Transactional non-destructive piece-table audio editor (`AudioDocument`),
 * gap-free comping (`CompRegion`), O(1) bounded circular undo/redo command stack
 * (`EditCommand`, `UndoRedoCommandStack`), and ITU-R BS.1770-4 loudness
 * metering and normalization (`AUD01`).
 *
 * Every mutating method validates all preconditions and constructs the next
 * piece table in local variables before committing atomically; on any error,
 * the document state remains completely unmodified.
 */

import { copyDenseArray, isPlainRecord, readOwnProp } from "./_internal.js";
import { AudioSource, BufferId } from "./buffer.js";
import {
  AudioClipboard,
  AudioPiece,
  type AudioPieceNode,
  CrossfadeCurve,
  CrossfadePiece,
  FadeKind,
  SilencePiece,
  SourceSpan,
  coalescePieces,
  invertPieceList,
  reversePieceList,
  scalePieceListGain,
  slicePieceList,
  sumPieceFrames,
  validateCrossfadeCurve,
  validateFadeKind,
  validatePieceListBudget,
  validatePieceNode,
} from "./edit.js";
import {
  ArithmeticOverflowError,
  EmptyRedoStackError,
  EmptyUndoStackError,
  InvalidParameterError,
  LimitExceededError,
  MAX_BUFFERS,
  MAX_GAIN,
  MAX_PIECES,
  MAX_RENDER_WORK_FRAMES,
  MAX_TOTAL_FRAMES,
  MAX_UNDO_DEPTH,
  MAX_XFADE_DEPTH,
  NotFoundError,
  OutOfBoundsError,
  U64_MAX,
  canonicalizeSample,
  validateChannelCount,
  validateFiniteRange,
  validateGain,
  validateNonNegSafeInt,
  validateSafeIntRange,
  validateSampleRate,
  validateSignedInt,
} from "./error.js";
import {
  RENDER_CHUNK_FRAMES,
  WorkBudget,
  encodeWavBytes,
  renderRangeFromPieces,
  validateWavExportLimits,
} from "./render.js";
import {
  cutLengthAfter,
  pasteLengthAfter,
  snapWindowBounds,
  splitPieceBounds,
  validateRangeU64,
  validateXfadeU64,
} from "./warrant_ops.js";

/**
 * Fixed-capacity O(1) circular ring buffer for bounded undo/redo history.
 *
 * Evicts the oldest entry in O(1) when full without `Array.shift()` O(N) copies.
 */
class RingDeque<T> {
  readonly #capacity: number;
  readonly #buf: Array<T | undefined>;
  #head = 0;
  #size = 0;

  constructor(capacity: number) {
    this.#capacity = capacity;
    this.#buf = new Array<T | undefined>(capacity);
  }

  get size(): number {
    return this.#size;
  }

  pushBack(item: T): void {
    if (this.#size === this.#capacity) {
      this.#buf[this.#head] = item;
      this.#head = (this.#head + 1) % this.#capacity;
      return;
    }
    const idx = (this.#head + this.#size) % this.#capacity;
    this.#buf[idx] = item;
    this.#size += 1;
  }

  popBack(): T | undefined {
    if (this.#size === 0) {
      return undefined;
    }
    const idx = (this.#head + this.#size - 1) % this.#capacity;
    const item = this.#buf[idx];
    this.#buf[idx] = undefined;
    this.#size -= 1;
    return item;
  }

  clear(): void {
    for (let i = 0; i < this.#size; i++) {
      this.#buf[(this.#head + i) % this.#capacity] = undefined;
    }
    this.#head = 0;
    this.#size = 0;
  }

  toArray(): T[] {
    const out: T[] = new Array(this.#size);
    for (let i = 0; i < this.#size; i++) {
      out[i] = this.#buf[(this.#head + i) % this.#capacity] as T;
    }
    return out;
  }
}

interface TimelineSnapshot {
  readonly pieces: readonly AudioPieceNode[];
  readonly totalFrames: number;
  readonly command: string;
}

/**
 * Recorded command entry stored on an `UndoRedoCommandStack`.
 */
export class EditCommand {
  readonly name: string;
  readonly piecesBefore: readonly AudioPieceNode[];
  readonly totalBefore: number;
  readonly piecesAfter: readonly AudioPieceNode[];
  readonly totalAfter: number;

  constructor(
    name: string,
    piecesBefore: readonly AudioPieceNode[],
    totalBefore: number,
    piecesAfter: readonly AudioPieceNode[],
    totalAfter: number,
  ) {
    if (typeof name !== "string" || name.length === 0) {
      throw new InvalidParameterError("name", "must be a non-empty string");
    }
    const rawBefore = copyDenseArray(piecesBefore, "pieces_before", MAX_PIECES, "MAX_PIECES");
    const validBefore: AudioPieceNode[] = new Array(rawBefore.length);
    for (let i = 0; i < rawBefore.length; i++) {
      validBefore[i] = validatePieceNode(rawBefore[i], "pieces_before");
    }
    const rawAfter = copyDenseArray(piecesAfter, "pieces_after", MAX_PIECES, "MAX_PIECES");
    const validAfter: AudioPieceNode[] = new Array(rawAfter.length);
    for (let i = 0; i < rawAfter.length; i++) {
      validAfter[i] = validatePieceNode(rawAfter[i], "pieces_after");
    }

    const tb = validateNonNegSafeInt("total_before", totalBefore);
    const ta = validateNonNegSafeInt("total_after", totalAfter);
    if (tb > MAX_TOTAL_FRAMES || ta > MAX_TOTAL_FRAMES) {
      throw new LimitExceededError("MAX_TOTAL_FRAMES", Math.max(tb, ta), MAX_TOTAL_FRAMES);
    }

    this.name = name;
    this.piecesBefore = Object.freeze(validBefore);
    this.totalBefore = tb;
    this.piecesAfter = Object.freeze(validAfter);
    this.totalAfter = ta;
    Object.freeze(this);
  }
}

/**
 * Bounded O(1) undo/redo command stack capped at `MAX_UNDO_DEPTH` (`256`).
 */
export class UndoRedoCommandStack {
  readonly #undo = new RingDeque<EditCommand>(MAX_UNDO_DEPTH);
  readonly #redo = new RingDeque<EditCommand>(MAX_UNDO_DEPTH);

  /** Number of commands available to undo. */
  undoDepth(): number {
    return this.#undo.size;
  }

  /** Number of commands available to redo. */
  redoDepth(): number {
    return this.#redo.size;
  }

  /** Return `true` when at least one undoable command exists. */
  canUndo(): boolean {
    return this.#undo.size > 0;
  }

  /** Return `true` when at least one redoable command exists. */
  canRedo(): boolean {
    return this.#redo.size > 0;
  }

  /** Return command names in the undo stack from oldest to newest. */
  undoNames(): string[] {
    return this.#undo.toArray().map((c) => c.name);
  }

  /** Return command names in the redo stack from oldest to newest. */
  redoNames(): string[] {
    return this.#redo.toArray().map((c) => c.name);
  }

  /** Push a newly executed command, evicting the oldest if at `MAX_UNDO_DEPTH`. */
  push(command: EditCommand): void {
    if (!(command instanceof EditCommand)) {
      throw new InvalidParameterError("command", "must be an EditCommand");
    }
    this.#undo.pushBack(command);
    this.#redo.clear();
  }

  /** Pop the most recent command to undo and move it to the redo stack. */
  popUndo(): EditCommand {
    const cmd = this.#undo.popBack();
    if (cmd === undefined) {
      throw new EmptyUndoStackError();
    }
    this.#redo.pushBack(cmd);
    return cmd;
  }

  /** Pop the most recently undone command to redo and move it to the undo stack. */
  popRedo(): EditCommand {
    const cmd = this.#redo.popBack();
    if (cmd === undefined) {
      throw new EmptyRedoStackError();
    }
    this.#undo.pushBack(cmd);
    return cmd;
  }
}

/**
 * Take selection descriptor for gap-free comping via `AudioDocument.compTakes`.
 */
export class CompRegion {
  readonly bufferId: BufferId;
  readonly startFrame: number;
  readonly lenFrames: number;
  readonly gain: number;

  constructor(
    bufferId: BufferId,
    startFrame: number,
    lenFrames: number,
    gain = 1.0,
  ) {
    if (!(bufferId instanceof BufferId)) {
      throw new InvalidParameterError("buffer_id", "must be a BufferId");
    }
    const sf = validateNonNegSafeInt("start_frame", startFrame);
    const lf = validateSafeIntRange("len_frames", lenFrames, 1, MAX_TOTAL_FRAMES);
    if (!Number.isSafeInteger(sf + lf) || BigInt(sf) + BigInt(lf) > U64_MAX) {
      throw new ArithmeticOverflowError("comp region end");
    }
    const cleanGain = validateGain(gain);

    this.bufferId = bufferId;
    this.startFrame = sf;
    this.lenFrames = lf;
    this.gain = cleanGain;
    Object.freeze(this);
  }
}

/**
 * Options for `AudioDocument.compTakes`.
 */
export interface CompTakesOptions {
  readonly crossfadeFrames?: number;
  readonly curve?: CrossfadeCurve;
}

/**
 * Self-contained ITU-R BS.1770-4 K-weighting two-stage biquad filter.
 */
class KWeightingChannel {
  readonly #sB0: number;
  readonly #sB1: number;
  readonly #sB2: number;
  readonly #sA1: number;
  readonly #sA2: number;

  readonly #hB0: number;
  readonly #hB1: number;
  readonly #hB2: number;
  readonly #hA1: number;
  readonly #hA2: number;

  #sz1 = 0.0;
  #sz2 = 0.0;
  #hz1 = 0.0;
  #hz2 = 0.0;

  constructor(sampleRateHz: number) {
    const fs = sampleRateHz;

    // Stage 1: pre-filter high-shelf (+3.9998 dB around 1681.97 Hz)
    const db = 3.999843853973347;
    const f0 = 1681.974450955533;
    const q1 = 0.7071752369554196;
    const k1 = Math.tan((Math.PI * f0) / fs);
    const vh = Math.pow(10.0, db / 20.0);
    const vb = Math.pow(vh, 0.4996667741545416);
    const a01 = 1.0 + k1 / q1 + k1 * k1;
    this.#sB0 = (vh + (vb * k1) / q1 + k1 * k1) / a01;
    this.#sB1 = (2.0 * (k1 * k1 - vh)) / a01;
    this.#sB2 = (vh - (vb * k1) / q1 + k1 * k1) / a01;
    this.#sA1 = (2.0 * (k1 * k1 - 1.0)) / a01;
    this.#sA2 = (1.0 - k1 / q1 + k1 * k1) / a01;

    // Stage 2: RLB high-pass (~38.135 Hz)
    const f2 = 38.13547087602444;
    const q2 = 0.5003270373238773;
    const k2 = Math.tan((Math.PI * f2) / fs);
    const a02 = 1.0 + k2 / q2 + k2 * k2;
    this.#hB0 = 1.0 / a02;
    this.#hB1 = -2.0 / a02;
    this.#hB2 = 1.0 / a02;
    this.#hA1 = (2.0 * (k2 * k2 - 1.0)) / a02;
    this.#hA2 = (1.0 - k2 / q2 + k2 * k2) / a02;
  }

  step(x: number): number {
    const y1 = this.#sB0 * x + this.#sz1;
    this.#sz1 = this.#sB1 * x - this.#sA1 * y1 + this.#sz2;
    this.#sz2 = this.#sB2 * x - this.#sA2 * y1;

    const y2 = this.#hB0 * y1 + this.#hz1;
    this.#hz1 = this.#hB1 * y1 - this.#hA1 * y2 + this.#hz2;
    this.#hz2 = this.#hB2 * y1 - this.#hA2 * y2;
    return y2;
  }
}

/**
 * Non-destructive multi-channel piece-table audio clip editor (`AUD01`).
 */
export class AudioDocument {
  readonly #sampleRateHz: number;
  readonly #channelCount: number;
  readonly #sources: AudioSource[] = [];
  #pieces: AudioPieceNode[] = [];
  #totalFrames = 0;
  readonly #undoStack = new RingDeque<TimelineSnapshot>(MAX_UNDO_DEPTH);
  readonly #redoStack = new RingDeque<TimelineSnapshot>(MAX_UNDO_DEPTH);

  constructor(sampleRateHz: number, channelCount: number) {
    this.#sampleRateHz = validateSampleRate(sampleRateHz);
    this.#channelCount = validateChannelCount(channelCount);
  }

  /** Construct an empty `AudioDocument`. */
  static create(sampleRateHz: number, channelCount: number): AudioDocument {
    return new AudioDocument(sampleRateHz, channelCount);
  }

  /** Construct an `AudioDocument` initialized with one backing `AudioSource`. */
  static fromSource(source: AudioSource): AudioDocument {
    if (!(source instanceof AudioSource)) {
      throw new InvalidParameterError("source", "must be an AudioSource");
    }
    const doc = new AudioDocument(source.sampleRateHz(), source.channelCount());
    const length = source.lenFrames();
    const bid = doc.addSource(source);
    doc.#pieces.push(new SourceSpan(bid, 0, length, false, false, 1.0));
    doc.#totalFrames = length;
    return doc;
  }

  /**
   * Assemble a gap-free comped timeline from multiple aligned take `regions`,
   * optionally placing smooth crossfades of `crossfadeFrames` at boundaries.
   */
  static compTakes(
    sampleRateHz: number,
    channelCount: number,
    sources: readonly AudioSource[],
    regions: readonly CompRegion[],
    options?: CompTakesOptions,
  ): AudioDocument {
    const doc = new AudioDocument(sampleRateHz, channelCount);

    const srcArr = copyDenseArray(sources, "sources", MAX_BUFFERS, "MAX_BUFFERS");
    if (srcArr.length > MAX_BUFFERS) {
      throw new LimitExceededError("MAX_BUFFERS", srcArr.length, MAX_BUFFERS);
    }
    for (let i = 0; i < srcArr.length; i++) {
      doc.addSource(srcArr[i] as AudioSource);
    }

    const regArr = copyDenseArray(regions, "regions", MAX_PIECES, "MAX_PIECES");
    if (regArr.length === 0) {
      throw new InvalidParameterError(
        "regions",
        "compTakes requires at least one CompRegion",
      );
    }
    if (regArr.length > MAX_PIECES) {
      throw new LimitExceededError("MAX_PIECES", regArr.length, MAX_PIECES);
    }

    let rawXfade = 0;
    let rawCurve: unknown = CrossfadeCurve.EqualPower;
    if (options !== undefined) {
      if (!isPlainRecord(options)) {
        throw new InvalidParameterError("options", "options must be a plain object");
      }
      const optXfade = readOwnProp(options, "crossfadeFrames");
      if (optXfade !== undefined) {
        rawXfade = validateNonNegSafeInt("crossfade_frames", optXfade);
      }
      const optCurve = readOwnProp(options, "curve");
      if (optCurve !== undefined) {
        rawCurve = optCurve;
      }
    }

    const xfLen = validateNonNegSafeInt("crossfade_frames", rawXfade);
    if (xfLen > 0) {
      validateXfadeU64(BigInt(xfLen));
    }
    const validCurve = validateCrossfadeCurve(rawCurve);

    const pieces: AudioPieceNode[] = [];
    for (let idx = 0; idx < regArr.length; idx++) {
      const reg = regArr[idx];
      if (!(reg instanceof CompRegion)) {
        throw new InvalidParameterError("regions", "must contain CompRegion");
      }
      const bidVal = reg.bufferId.asU32();
      if (bidVal >= doc.#sources.length) {
        throw new NotFoundError("AudioSource", bidVal);
      }
      const src = doc.#sources[bidVal];
      validateGain(reg.gain);
      validateRangeU64(
        BigInt(reg.startFrame),
        BigInt(reg.lenFrames),
        BigInt(src.lenFrames()),
      );
      const span = new SourceSpan(
        reg.bufferId,
        reg.startFrame,
        reg.lenFrames,
        false,
        false,
        reg.gain,
      );
      pieces.push(span);

      if (xfLen > 0 && idx > 0 && pieces.length >= 2) {
        const prevPiece = pieces[pieces.length - 2];
        const curPiece = pieces[pieces.length - 1];
        if (prevPiece.lenFrames >= xfLen && curPiece.lenFrames >= xfLen) {
          pieces.pop();
          pieces.pop();
          if (prevPiece.lenFrames > xfLen) {
            pieces.push(
              AudioPiece.slice(prevPiece, 0, prevPiece.lenFrames - xfLen),
            );
          }
          const xfLeft = AudioPiece.slice(
            prevPiece,
            prevPiece.lenFrames - xfLen,
            xfLen,
          );
          const xfRight = AudioPiece.slice(curPiece, 0, xfLen);
          pieces.push(
            new CrossfadePiece(
              [xfLeft],
              [xfRight],
              xfLen,
              validCurve,
              0,
              xfLen,
              false,
            ),
          );
          if (curPiece.lenFrames > xfLen) {
            pieces.push(
              AudioPiece.slice(curPiece, xfLen, curPiece.lenFrames - xfLen),
            );
          }
        }
      }
    }

    const coalesced = coalescePieces(pieces);
    const total = sumPieceFrames(coalesced);
    validatePieceListBudget(coalesced);
    doc.#pieces = coalesced;
    doc.#totalFrames = total;
    return doc;
  }

  /** Return document sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Return document channel count. */
  channelCount(): number {
    return this.#channelCount;
  }

  /** Return total timeline duration in frames. */
  totalFrames(): number {
    return this.#totalFrames;
  }

  /** Return number of top-level pieces in the timeline. */
  pieceCount(): number {
    return this.#pieces.length;
  }

  /** Return total piece nodes (including nested crossfade children). */
  nodeCount(): number {
    return validatePieceListBudget(this.#pieces);
  }

  /** Return number of registered backing buffers. */
  bufferCount(): number {
    return this.#sources.length;
  }

  /** Return current number of entries on the undo stack. */
  undoDepth(): number {
    return this.#undoStack.size;
  }

  /** Return current number of entries on the redo stack. */
  redoDepth(): number {
    return this.#redoStack.size;
  }

  /** Return command labels on the undo stack from oldest to newest. */
  undoHistory(): string[] {
    return this.#undoStack.toArray().map((s) => s.command);
  }

  /** Return command labels on the redo stack from oldest to newest. */
  redoHistory(): string[] {
    return this.#redoStack.toArray().map((s) => s.command);
  }

  /** Return defensive shallow copy of top-level pieces. */
  pieces(): AudioPieceNode[] {
    return [...this.#pieces];
  }

  /** Return registered `AudioSource` by `BufferId`, or `undefined`. */
  getSource(bufferId: BufferId): AudioSource | undefined {
    if (!(bufferId instanceof BufferId)) {
      throw new InvalidParameterError("buffer_id", "must be a BufferId");
    }
    const idx = bufferId.asU32();
    return idx < this.#sources.length ? this.#sources[idx] : undefined;
  }

  /** Register an immutable `AudioSource` without inserting it onto the timeline. */
  addSource(source: AudioSource): BufferId {
    if (!(source instanceof AudioSource)) {
      throw new InvalidParameterError("source", "must be an AudioSource");
    }
    this.#checkSourceCompat(source);
    if (this.#sources.length >= MAX_BUFFERS) {
      throw new LimitExceededError(
        "MAX_BUFFERS",
        this.#sources.length + 1,
        MAX_BUFFERS,
      );
    }
    const bid = new BufferId(this.#sources.length);
    this.#sources.push(source);
    return bid;
  }

  /** Atomically register an `AudioSource` and append it to the end of the timeline. */
  appendSource(source: AudioSource): BufferId {
    if (!(source instanceof AudioSource)) {
      throw new InvalidParameterError("source", "must be an AudioSource");
    }
    this.#checkSourceCompat(source);
    if (this.#sources.length >= MAX_BUFFERS) {
      throw new LimitExceededError(
        "MAX_BUFFERS",
        this.#sources.length + 1,
        MAX_BUFFERS,
      );
    }
    const addLen = source.lenFrames();
    const nextTotal = Number(
      pasteLengthAfter(
        BigInt(this.#totalFrames),
        BigInt(this.#totalFrames),
        BigInt(addLen),
      ).frames,
    );
    const nextId = new BufferId(this.#sources.length);
    const nextPieces = coalescePieces([
      ...this.#pieces,
      new SourceSpan(nextId, 0, addLen, false, false, 1.0),
    ]);
    validatePieceListBudget(nextPieces);

    this.#sources.push(source);
    this.#commitEdit(nextPieces, nextTotal, "append_source");
    return nextId;
  }

  /** Insert a slice of a registered buffer at timeline frame `at`. */
  insertBufferSpan(
    at: number,
    bufferId: BufferId,
    startFrame: number,
    lenFrames: number,
    gain = 1.0,
  ): void {
    const cleanGain = validateGain(gain);
    if (!(bufferId instanceof BufferId)) {
      throw new InvalidParameterError("buffer_id", "must be a BufferId");
    }
    const bid = bufferId.asU32();
    if (bid >= this.#sources.length) {
      throw new NotFoundError("AudioSource", bid);
    }
    const src = this.#sources[bid];
    const sf = validateNonNegSafeInt("start_frame", startFrame);
    const lf = validateNonNegSafeInt("len_frames", lenFrames);
    const pos = validateNonNegSafeInt("at", at);
    validateRangeU64(BigInt(sf), BigInt(lf), BigInt(src.lenFrames()));
    const nextTotal = Number(
      pasteLengthAfter(BigInt(this.#totalFrames), BigInt(pos), BigInt(lf)).frames,
    );

    const span = new SourceSpan(bufferId, sf, lf, false, false, cleanGain);
    const nextPieces = coalescePieces(this.#buildInsertPieces(pos, [span]));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, nextTotal, "insert_buffer_span");
  }

  /** Copy `[start, start + length)` into an `AudioClipboard`. */
  copy(start: number, length: number): AudioClipboard {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const pieces = slicePieceList(this.#pieces, s, ln);
    return new AudioClipboard(this.#sampleRateHz, this.#channelCount, ln, pieces);
  }

  /** Cut `[start, start + length)` and return an `AudioClipboard`. */
  cut(start: number, length: number): AudioClipboard {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    const nextTotal = Number(
      cutLengthAfter(BigInt(this.#totalFrames), BigInt(s), BigInt(ln)).frames,
    );
    const cutPieces = slicePieceList(this.#pieces, s, ln);
    const clip = new AudioClipboard(
      this.#sampleRateHz,
      this.#channelCount,
      ln,
      cutPieces,
    );
    const end = s + ln;
    const rawNext: AudioPieceNode[] = [];
    if (s > 0) {
      rawNext.push(...slicePieceList(this.#pieces, 0, s));
    }
    if (end < this.#totalFrames) {
      rawNext.push(...slicePieceList(this.#pieces, end, this.#totalFrames - end));
    }
    const nextPieces = coalescePieces(rawNext);
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, nextTotal, "cut");
    return clip;
  }

  /** Remove `[start, start + length)` and ripple-shift later clips left. */
  rippleDelete(start: number, length: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    const nextTotal = Number(
      cutLengthAfter(BigInt(this.#totalFrames), BigInt(s), BigInt(ln)).frames,
    );
    const end = s + ln;
    const rawNext: AudioPieceNode[] = [];
    if (s > 0) {
      rawNext.push(...slicePieceList(this.#pieces, 0, s));
    }
    if (end < this.#totalFrames) {
      rawNext.push(...slicePieceList(this.#pieces, end, this.#totalFrames - end));
    }
    const nextPieces = coalescePieces(rawNext);
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, nextTotal, "ripple_delete");
  }

  /** Paste `clipboard` at timeline frame `at`. */
  paste(at: number, clipboard: AudioClipboard): void {
    if (!(clipboard instanceof AudioClipboard)) {
      throw new InvalidParameterError("clipboard", "must be an AudioClipboard");
    }
    if (clipboard.sampleRateHz() !== this.#sampleRateHz) {
      throw new InvalidParameterError(
        "sample_rate_hz",
        `clipboard sample rate ${clipboard.sampleRateHz()} Hz does not match document ${this.#sampleRateHz} Hz`,
      );
    }
    if (clipboard.channelCount() !== this.#channelCount) {
      throw new InvalidParameterError(
        "channel_count",
        `clipboard channels ${clipboard.channelCount()} does not match document ${this.#channelCount}`,
      );
    }
    const pos = validateNonNegSafeInt("at", at);
    const clipPieces = clipboard.pieces();
    const actualLen = sumPieceFrames(clipPieces);
    if (actualLen !== clipboard.lenFrames()) {
      throw new InvalidParameterError(
        "clipboard",
        "clipboard piece lengths do not sum to lenFrames",
      );
    }
    const nextTotal = Number(
      pasteLengthAfter(
        BigInt(this.#totalFrames),
        BigInt(pos),
        BigInt(clipboard.lenFrames()),
      ).frames,
    );
    this.#validatePieceTree(clipPieces);
    const nextPieces = coalescePieces(this.#buildInsertPieces(pos, clipPieces));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, nextTotal, "paste");
  }

  /** Insert `clipboard` at `at` and ripple-shift later clips right. */
  rippleInsert(at: number, clipboard: AudioClipboard): void {
    this.paste(at, clipboard);
  }

  /** Split the piece containing `at` (`0 < at < totalFrames`). */
  split(at: number): void {
    const pos = validateNonNegSafeInt("at", at);
    if (this.#totalFrames < 2 || pos === 0 || pos >= this.#totalFrames) {
      throw new InvalidParameterError(
        "at",
        "split point must lie strictly inside (0, totalFrames)",
      );
    }
    const nextPieces: AudioPieceNode[] = [];
    let cursor = 0;
    for (let i = 0; i < this.#pieces.length; i++) {
      const piece = this.#pieces[i];
      const pLen = piece.lenFrames;
      const pEnd = cursor + pLen;
      if (pos > cursor && pos < pEnd) {
        const [leftLen, rightLen] = splitPieceBounds(
          BigInt(cursor),
          BigInt(pLen),
          BigInt(pos),
        );
        const lNum = Number(leftLen);
        const rNum = Number(rightLen);
        nextPieces.push(AudioPiece.slice(piece, 0, lNum));
        nextPieces.push(AudioPiece.slice(piece, lNum, rNum));
      } else {
        nextPieces.push(piece);
      }
      cursor = pEnd;
    }
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "split");
  }

  /** Trim the timeline to keep only `[start, start + length)`. */
  trim(start: number, length: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const nextPieces = coalescePieces(slicePieceList(this.#pieces, s, ln));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, ln, "trim");
  }

  /** Replace `[start, start + length)` with pure digital silence. */
  silence(start: number, length: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const replacement = [new SilencePiece(ln)];
    const nextPieces = coalescePieces(this.#buildReplacePieces(s, ln, replacement));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "silence");
  }

  /** Non-destructively reverse `[start, start + length)`. */
  reverse(start: number, length: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const target = slicePieceList(this.#pieces, s, ln);
    const reversedTarget = reversePieceList(target);
    const nextPieces = coalescePieces(
      this.#buildReplacePieces(s, ln, reversedTarget),
    );
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "reverse");
  }

  /** Non-destructively phase-invert `[start, start + length)`. */
  invert(start: number, length: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const target = slicePieceList(this.#pieces, s, ln);
    const invertedTarget = invertPieceList(target);
    const nextPieces = coalescePieces(
      this.#buildReplacePieces(s, ln, invertedTarget),
    );
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "invert");
  }

  /**
   * Slip backing source offsets inside `[start, start + length)` by `deltaFrames`.
   * Fails closed if any leaf `SourceSpan` moves outside `[0, source.lenFrames()]`.
   */
  slip(start: number, length: number, deltaFrames: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const delta = validateSignedInt(deltaFrames, "delta_frames");
    if (delta === 0) {
      return;
    }
    const target = slicePieceList(this.#pieces, s, ln);
    const slipped = this.#slipPieceList(target, delta);
    const nextPieces = coalescePieces(this.#buildReplacePieces(s, ln, slipped));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "slip");
  }

  /**
   * Roll edit boundary at `at` by `deltaFrames`, preserving total duration.
   */
  rollEdit(at: number, deltaFrames: number): void {
    const pos = validateNonNegSafeInt("at", at);
    const delta = validateSignedInt(deltaFrames, "delta_frames");
    if (pos === 0 || pos >= this.#totalFrames) {
      throw new InvalidParameterError(
        "at",
        "rollEdit boundary must lie strictly inside (0, totalFrames)",
      );
    }
    if (delta === 0) {
      return;
    }

    let rawNext: AudioPieceNode[];
    if (delta > 0) {
      if (!Number.isSafeInteger(pos + delta) || BigInt(pos) + BigInt(delta) > U64_MAX) {
        throw new ArithmeticOverflowError("rollEdit right boundary");
      }
      if (pos + delta >= this.#totalFrames) {
        throw new OutOfBoundsError("rollEdit positive delta exceeds right region");
      }
      const leftPiece = this.#pieceAtEnd(pos);
      const ext = this.#extendPieceRight(leftPiece, delta);
      rawNext = [...slicePieceList(this.#pieces, 0, pos), ext];
      const rem = this.#totalFrames - (pos + delta);
      if (rem > 0) {
        rawNext.push(...slicePieceList(this.#pieces, pos + delta, rem));
      }
    } else {
      const d = -delta;
      if (d >= pos) {
        throw new OutOfBoundsError("rollEdit negative delta exceeds left region");
      }
      const rightPiece = this.#pieceAtStart(pos);
      const ext = this.#extendPieceLeft(rightPiece, d);
      rawNext = [];
      if (pos - d > 0) {
        rawNext.push(...slicePieceList(this.#pieces, 0, pos - d));
      }
      rawNext.push(ext);
      rawNext.push(...slicePieceList(this.#pieces, pos, this.#totalFrames - pos));
    }

    const nextPieces = coalescePieces(rawNext);
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "roll_edit");
  }

  /**
   * Slide `[start, start + length)` by `deltaFrames`, keeping total frames constant.
   */
  slide(start: number, length: number, deltaFrames: number): void {
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));
    const delta = validateSignedInt(deltaFrames, "delta_frames");
    if (delta === 0) {
      return;
    }
    const end = s + ln;
    const target = slicePieceList(this.#pieces, s, ln);

    let rawNext: AudioPieceNode[];
    if (delta > 0) {
      if (s === 0) {
        throw new OutOfBoundsError("slide right requires a preceding region to expand");
      }
      if (!Number.isSafeInteger(end + delta) || BigInt(end) + BigInt(delta) > U64_MAX) {
        throw new ArithmeticOverflowError("slide right boundary");
      }
      if (end + delta > this.#totalFrames) {
        throw new OutOfBoundsError("slide right exceeds following timeline frames");
      }
      const leftPiece = this.#pieceAtEnd(s);
      const leftExt = this.#extendPieceRight(leftPiece, delta);
      rawNext = [...slicePieceList(this.#pieces, 0, s), leftExt, ...target];
      const tailStart = end + delta;
      if (tailStart < this.#totalFrames) {
        rawNext.push(
          ...slicePieceList(this.#pieces, tailStart, this.#totalFrames - tailStart),
        );
      }
    } else {
      const d = -delta;
      if (end === this.#totalFrames) {
        throw new OutOfBoundsError("slide left requires a following region to expand");
      }
      if (d > s) {
        throw new OutOfBoundsError("slide left exceeds preceding timeline frames");
      }
      const rightPiece = this.#pieceAtStart(end);
      const rightExt = this.#extendPieceLeft(rightPiece, d);
      rawNext = [];
      if (s - d > 0) {
        rawNext.push(...slicePieceList(this.#pieces, 0, s - d));
      }
      rawNext.push(...target, rightExt);
      rawNext.push(...slicePieceList(this.#pieces, end, this.#totalFrames - end));
    }

    const nextPieces = coalescePieces(rawNext);
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "slide");
  }

  /** Apply a non-destructive fade over `[start, start + length)`. */
  applyFade(
    start: number,
    length: number,
    kind: FadeKind,
    curve: CrossfadeCurve,
  ): void {
    const validKind = validateFadeKind(kind);
    const validCurve = validateCrossfadeCurve(curve);
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len_frames", length);
    validateXfadeU64(BigInt(ln));
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));

    const target = slicePieceList(this.#pieces, s, ln);
    const left: AudioPieceNode[] =
      validKind === FadeKind.FadeIn ? [new SilencePiece(ln)] : target;
    const right: AudioPieceNode[] =
      validKind === FadeKind.FadeIn ? target : [new SilencePiece(ln)];

    const faded = new CrossfadePiece(left, right, ln, validCurve, 0, ln, false);
    AudioPiece.xfadeDepth(faded);
    const nextPieces = coalescePieces(this.#buildReplacePieces(s, ln, [faded]));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "apply_fade");
  }

  /** Overlap and crossfade `[at - length, at)` with `[at, at + length)`. */
  crossfadeJoin(at: number, length: number, curve: CrossfadeCurve): void {
    const validCurve = validateCrossfadeCurve(curve);
    const pos = validateNonNegSafeInt("at", at);
    const ln = validateNonNegSafeInt("len_frames", length);
    validateXfadeU64(BigInt(ln));

    if (pos < ln) {
      throw new OutOfBoundsError("crossfadeJoin left window precedes frame 0");
    }
    const rightEnd = pos + ln;
    if (!Number.isSafeInteger(rightEnd) || BigInt(pos) + BigInt(ln) > U64_MAX) {
      throw new ArithmeticOverflowError("crossfadeJoin right window end");
    }
    if (rightEnd > this.#totalFrames) {
      throw new OutOfBoundsError("crossfadeJoin right window exceeds totalFrames");
    }

    const leftStart = pos - ln;
    const windowTotal = ln * 2;
    const left = slicePieceList(this.#pieces, leftStart, ln);
    const right = slicePieceList(this.#pieces, pos, ln);
    const xfade = new CrossfadePiece(left, right, ln, validCurve, 0, ln, false);
    AudioPiece.xfadeDepth(xfade);
    const nextPieces = coalescePieces(
      this.#buildReplacePieces(leftStart, windowTotal, [xfade]),
    );
    validatePieceListBudget(nextPieces);
    const nextTotal = this.#totalFrames - ln;
    this.#commitEdit(nextPieces, nextTotal, "crossfade_join");
  }

  /** Measure peak absolute sample amplitude across `[start, start + length)`. */
  measurePeak(start = 0, length?: number): number {
    const s = validateNonNegSafeInt("start", start);
    if (s > this.#totalFrames) {
      throw new OutOfBoundsError("measurePeak start exceeds totalFrames");
    }
    const ln =
      length === undefined
        ? this.#totalFrames - s
        : validateNonNegSafeInt("length", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));

    const budget = new WorkBudget(MAX_RENDER_WORK_FRAMES);
    let peak = 0.0;
    let done = 0;
    while (done < ln) {
      const step = Math.min(ln - done, RENDER_CHUNK_FRAMES);
      const chunk = renderRangeFromPieces(
        this.#pieces,
        this.#sources,
        this.#channelCount,
        this.#channelCount,
        this.#totalFrames,
        s + done,
        step,
        budget,
      );
      for (let ch = 0; ch < chunk.length; ch++) {
        const buf = chunk[ch];
        for (let i = 0; i < buf.length; i++) {
          const a = Math.abs(buf[i]);
          if (a > peak) {
            peak = a;
          }
        }
      }
      done += step;
    }
    return canonicalizeSample("peak", peak);
  }

  /** Measure ITU-R BS.1770-4 gated loudness in LUFS for `[start, start + length)`. */
  measureLufs(start = 0, length?: number): number {
    const s = validateNonNegSafeInt("start", start);
    if (s > this.#totalFrames) {
      throw new OutOfBoundsError("measureLufs start exceeds totalFrames");
    }
    const ln =
      length === undefined
        ? this.#totalFrames - s
        : validateNonNegSafeInt("length", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));

    const filters: KWeightingChannel[] = new Array(this.#channelCount);
    for (let ch = 0; ch < this.#channelCount; ch++) {
      filters[ch] = new KWeightingChannel(this.#sampleRateHz);
    }

    // 400 ms gating block with 100 ms step (75% overlap) per ITU-R BS.1770-4
    const blockLen = Math.max(1, Math.round(0.4 * this.#sampleRateHz));
    const hopLen = Math.max(1, Math.round(0.1 * this.#sampleRateHz));

    const subEnergies: number[] = [];
    const subCounts: number[] = [];
    let curSum = 0.0;
    let curCnt = 0;
    let totalSq = 0.0;
    let totalCnt = 0;

    const budget = new WorkBudget(MAX_RENDER_WORK_FRAMES);
    let done = 0;
    while (done < ln) {
      const step = Math.min(ln - done, RENDER_CHUNK_FRAMES);
      const chunk = renderRangeFromPieces(
        this.#pieces,
        this.#sources,
        this.#channelCount,
        this.#channelCount,
        this.#totalFrames,
        s + done,
        step,
        budget,
      );
      for (let i = 0; i < step; i++) {
        let frameEnergy = 0.0;
        for (let ch = 0; ch < this.#channelCount; ch++) {
          const kw = filters[ch].step(chunk[ch][i]);
          // BS.1770 channel weighting (1.0 L/R/C, 1.41 surround)
          const weight = ch === 3 || ch === 4 ? 1.41 : 1.0;
          frameEnergy += weight * kw * kw;
        }
        curSum += frameEnergy;
        curCnt += 1;
        totalSq += frameEnergy;
        totalCnt += 1;
        if (curCnt === hopLen) {
          subEnergies.push(curSum);
          subCounts.push(curCnt);
          curSum = 0.0;
          curCnt = 0;
        }
      }
      done += step;
    }
    if (curCnt > 0) {
      subEnergies.push(curSum);
      subCounts.push(curCnt);
    }

    const subPerBlock = Math.max(1, Math.round(blockLen / hopLen));
    if (subEnergies.length < subPerBlock) {
      const meanE = totalSq / Math.max(1, totalCnt);
      if (meanE <= 1.0e-12) {
        return -120.0;
      }
      return -0.691 + 10.0 * Math.log10(meanE);
    }

    const blockPowers: number[] = [];
    for (let idx = 0; idx <= subEnergies.length - subPerBlock; idx++) {
      let eSum = 0.0;
      let cSum = 0;
      for (let k = 0; k < subPerBlock; k++) {
        eSum += subEnergies[idx + k];
        cSum += subCounts[idx + k];
      }
      const p = eSum / cSum;
      if (p > 0.0 && -0.691 + 10.0 * Math.log10(p) > -70.0) {
        blockPowers.push(p);
      }
    }
    if (blockPowers.length === 0) {
      return -120.0;
    }
    let absSum = 0.0;
    for (let i = 0; i < blockPowers.length; i++) {
      absSum += blockPowers[i];
    }
    const absMean = absSum / blockPowers.length;
    const relGate = -0.691 + 10.0 * Math.log10(absMean) - 10.0;

    let gatedSum = 0.0;
    let gatedCount = 0;
    for (let i = 0; i < blockPowers.length; i++) {
      const p = blockPowers[i];
      if (-0.691 + 10.0 * Math.log10(p) >= relGate) {
        gatedSum += p;
        gatedCount += 1;
      }
    }
    if (gatedCount === 0) {
      return -120.0;
    }
    return -0.691 + 10.0 * Math.log10(gatedSum / gatedCount);
  }

  /**
   * Normalize `[start, start + length)` to `targetPeakDb` (`[-120.0, 24.0]`).
   * Returns the applied linear gain multiplier.
   */
  peakNormalize(start: number, length: number, targetPeakDb = -1.0): number {
    const db = validateFiniteRange("target_peak_db", targetPeakDb, -120.0, 24.0);
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));

    const peak = this.measurePeak(s, ln);
    if (peak <= 0.0) {
      throw new InvalidParameterError(
        "target_peak_db",
        "cannot peak-normalize silent region",
      );
    }
    const targetAmp = Math.pow(10.0, db / 20.0);
    const factor = validateGain(targetAmp / peak);
    const target = slicePieceList(this.#pieces, s, ln);
    const scaled = scalePieceListGain(target, factor);
    const nextPieces = coalescePieces(this.#buildReplacePieces(s, ln, scaled));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "peak_normalize");
    return factor;
  }

  /**
   * Normalize `[start, start + length)` to `targetLufs` (`[-70.0, 0.0]`) LUFS.
   * Returns the applied linear gain multiplier.
   */
  loudnessNormalize(start: number, length: number, targetLufs = -14.0): number {
    const lufs = validateFiniteRange("target_lufs", targetLufs, -70.0, 0.0);
    const s = validateNonNegSafeInt("start", start);
    const ln = validateNonNegSafeInt("len", length);
    validateRangeU64(BigInt(s), BigInt(ln), BigInt(this.#totalFrames));

    const measured = this.measureLufs(s, ln);
    if (measured <= -119.0) {
      throw new InvalidParameterError(
        "target_lufs",
        "cannot loudness-normalize silent region",
      );
    }
    const gainDb = lufs - measured;
    const rawFactor = Math.pow(10.0, gainDb / 20.0);
    if (!Number.isFinite(rawFactor) || rawFactor > MAX_GAIN) {
      throw new InvalidParameterError(
        "gain",
        `required gain factor ${rawFactor} exceeds MAX_GAIN (${MAX_GAIN})`,
      );
    }
    const factor = validateGain(rawFactor);
    const target = slicePieceList(this.#pieces, s, ln);
    const scaled = scalePieceListGain(target, factor);
    const nextPieces = coalescePieces(this.#buildReplacePieces(s, ln, scaled));
    validatePieceListBudget(nextPieces);
    this.#commitEdit(nextPieces, this.#totalFrames, "loudness_normalize");
    return factor;
  }

  /**
   * Find nearest zero crossing on channel 0 within `+-maxSearchFrames`.
   */
  snapToZeroCrossing(frame: number, maxSearchFrames: number): number {
    const f = validateNonNegSafeInt("frame", frame);
    const win = validateNonNegSafeInt("max_search_frames", maxSearchFrames);
    const [loBig, hiBig] = snapWindowBounds(
      BigInt(f),
      BigInt(win),
      BigInt(this.#totalFrames),
    );
    const lo = Number(loBig);
    const hi = Number(hiBig);
    const look = lo > 0 ? 1 : 0;
    const renderLo = lo - look;
    const winLen = hi - renderLo + 1;

    const rendered = renderRangeFromPieces(
      this.#pieces,
      this.#sources,
      this.#channelCount,
      1,
      this.#totalFrames,
      renderLo,
      winLen,
    );
    const ch0 = rendered[0];

    let bestZcDist = 0;
    let bestZcFrame = -1;
    let bestMinAmp = 0.0;
    let bestMinDist = 0;
    let bestMinFrame = -1;

    for (let idx = look; idx < ch0.length; idx++) {
      const sample = ch0[idx];
      const absFrame = renderLo + idx;
      const dist = Math.abs(absFrame - f);
      const isExactZero = sample === 0.0;
      const isSignChange =
        idx > 0 &&
        ((ch0[idx - 1] < 0.0 && sample > 0.0) ||
          (ch0[idx - 1] > 0.0 && sample < 0.0));

      if (
        (isExactZero || isSignChange) &&
        (bestZcFrame === -1 ||
          dist < bestZcDist ||
          (dist === bestZcDist && absFrame < bestZcFrame))
      ) {
        bestZcDist = dist;
        bestZcFrame = absFrame;
      }

      const absAmp = Math.abs(sample);
      if (
        bestMinFrame === -1 ||
        absAmp < bestMinAmp ||
        (absAmp === bestMinAmp &&
          (dist < bestMinDist || (dist === bestMinDist && absFrame < bestMinFrame)))
      ) {
        bestMinAmp = absAmp;
        bestMinDist = dist;
        bestMinFrame = absFrame;
      }
    }

    if (bestZcFrame !== -1) {
      return bestZcFrame;
    }
    return bestMinFrame !== -1 ? bestMinFrame : f;
  }

  /** Restore the most recent snapshot from the bounded undo stack. */
  undo(): void {
    const prev = this.#undoStack.popBack();
    if (prev === undefined) {
      throw new EmptyUndoStackError();
    }
    this.#redoStack.pushBack({
      pieces: Object.freeze([...this.#pieces]),
      totalFrames: this.#totalFrames,
      command: prev.command,
    });
    this.#pieces = [...prev.pieces];
    this.#totalFrames = prev.totalFrames;
  }

  /** Re-apply the most recently undone snapshot from the redo stack. */
  redo(): void {
    const nxt = this.#redoStack.popBack();
    if (nxt === undefined) {
      throw new EmptyRedoStackError();
    }
    this.#undoStack.pushBack({
      pieces: Object.freeze([...this.#pieces]),
      totalFrames: this.#totalFrames,
      command: nxt.command,
    });
    this.#pieces = [...nxt.pieces];
    this.#totalFrames = nxt.totalFrames;
  }

  /** Render `[startFrame, startFrame + numFrames)` to per-channel `Float64Array[]`. */
  renderRange(startFrame: number, numFrames: number): Float64Array[] {
    return renderRangeFromPieces(
      this.#pieces,
      this.#sources,
      this.#channelCount,
      this.#channelCount,
      this.#totalFrames,
      startFrame,
      numFrames,
    );
  }

  /** Render `[startFrame, startFrame + numFrames)` as canonical 16-bit PCM RIFF/WAVE bytes. */
  exportWavBytes(startFrame: number, numFrames: number): Uint8Array {
    if (typeof numFrames !== "number" || !Number.isSafeInteger(numFrames) || numFrames <= 0) {
      throw new InvalidParameterError(
        "num_frames",
        "exportWavBytes requires at least 1 frame",
      );
    }
    validateWavExportLimits(this.#sampleRateHz, this.#channelCount, numFrames);
    const rendered = this.renderRange(startFrame, numFrames);
    return encodeWavBytes(
      this.#sampleRateHz,
      this.#channelCount,
      rendered,
      numFrames,
    );
  }

  #checkSourceCompat(source: AudioSource): void {
    if (source.sampleRateHz() !== this.#sampleRateHz) {
      throw new InvalidParameterError(
        "sample_rate_hz",
        `source sample rate ${source.sampleRateHz()} Hz does not match document ${this.#sampleRateHz} Hz`,
      );
    }
    if (source.channelCount() !== this.#channelCount) {
      throw new InvalidParameterError(
        "channel_count",
        `source channel count ${source.channelCount()} does not match document ${this.#channelCount}`,
      );
    }
  }

  #commitEdit(
    nextPieces: AudioPieceNode[],
    nextTotal: number,
    command: string,
  ): void {
    this.#undoStack.pushBack({
      pieces: Object.freeze([...this.#pieces]),
      totalFrames: this.#totalFrames,
      command,
    });
    this.#pieces = nextPieces;
    this.#totalFrames = nextTotal;
    this.#redoStack.clear();
  }

  #buildInsertPieces(
    at: number,
    inserted: readonly AudioPieceNode[],
  ): AudioPieceNode[] {
    if (at > this.#totalFrames) {
      throw new OutOfBoundsError("insert position exceeds totalFrames");
    }
    const out: AudioPieceNode[] = [];
    if (at > 0) {
      out.push(...slicePieceList(this.#pieces, 0, at));
    }
    out.push(...inserted);
    if (at < this.#totalFrames) {
      out.push(...slicePieceList(this.#pieces, at, this.#totalFrames - at));
    }
    return out;
  }

  #buildReplacePieces(
    start: number,
    length: number,
    replacement: readonly AudioPieceNode[],
  ): AudioPieceNode[] {
    const end = start + length;
    if (!Number.isSafeInteger(end) || BigInt(start) + BigInt(length) > U64_MAX) {
      throw new ArithmeticOverflowError("replace range end");
    }
    if (end > this.#totalFrames) {
      throw new OutOfBoundsError("replace range exceeds totalFrames");
    }
    const out: AudioPieceNode[] = [];
    if (start > 0) {
      out.push(...slicePieceList(this.#pieces, 0, start));
    }
    out.push(...replacement);
    if (end < this.#totalFrames) {
      out.push(...slicePieceList(this.#pieces, end, this.#totalFrames - end));
    }
    return out;
  }

  #validatePieceTree(rootPieces: readonly AudioPieceNode[]): void {
    const stack: Array<[AudioPieceNode, number]> = [];
    for (let i = rootPieces.length - 1; i >= 0; i--) {
      stack.push([rootPieces[i], 0]);
    }
    while (stack.length > 0) {
      const [piece, depth] = stack.pop()!;
      if (depth > MAX_XFADE_DEPTH) {
        throw new LimitExceededError("MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH);
      }
      if (piece instanceof SourceSpan) {
        const bid = piece.bufferId.asU32();
        if (bid >= this.#sources.length) {
          throw new NotFoundError("AudioSource", bid);
        }
        const src = this.#sources[bid];
        validateGain(piece.gain);
        validateRangeU64(
          BigInt(piece.startFrame),
          BigInt(piece.lenFrames),
          BigInt(src.lenFrames()),
        );
      } else if (piece instanceof SilencePiece) {
        if (piece.lenFrames <= 0 || piece.lenFrames > MAX_TOTAL_FRAMES) {
          throw new InvalidParameterError(
            "len_frames",
            "silence piece length out of bounds",
          );
        }
      } else {
        if (piece.lenFrames <= 0 || piece.lenFrames > MAX_TOTAL_FRAMES) {
          throw new InvalidParameterError(
            "len_frames",
            "crossfade piece length out of bounds",
          );
        }
        if (piece.windowStart + piece.lenFrames > piece.totalXfadeFrames) {
          throw new InvalidParameterError(
            "window_start",
            "crossfade window exceeds totalXfadeFrames",
          );
        }
        if (
          sumPieceFrames(piece.left) !== piece.lenFrames ||
          sumPieceFrames(piece.right) !== piece.lenFrames
        ) {
          throw new InvalidParameterError(
            "crossfade",
            "crossfade branch length mismatch",
          );
        }
        for (let i = piece.right.length - 1; i >= 0; i--) {
          stack.push([piece.right[i], depth + 1]);
        }
        for (let i = piece.left.length - 1; i >= 0; i--) {
          stack.push([piece.left[i], depth + 1]);
        }
      }
    }
  }

  #slipPieceList(
    pieces: readonly AudioPieceNode[],
    delta: number,
  ): AudioPieceNode[] {
    type SlipTask =
      | { tag: "SLIP"; node: AudioPieceNode; depth: number }
      | { tag: "BUILD_SLIP_XF"; node: CrossfadePiece; lCnt: number; rCnt: number };

    const work: SlipTask[] = [];
    for (let i = pieces.length - 1; i >= 0; i--) {
      work.push({ tag: "SLIP", node: pieces[i], depth: 0 });
    }
    const valStack: AudioPieceNode[] = [];

    while (work.length > 0) {
      const task = work.pop()!;
      if (task.tag === "SLIP") {
        const { node, depth } = task;
        if (depth > MAX_XFADE_DEPTH) {
          throw new LimitExceededError("MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH);
        }
        if (node instanceof SilencePiece) {
          valStack.push(node);
        } else if (node instanceof SourceSpan) {
          const bid = node.bufferId.asU32();
          if (bid >= this.#sources.length) {
            throw new NotFoundError("AudioSource", bid);
          }
          const src = this.#sources[bid];
          const newStart = node.startFrame + delta;
          if (
            !Number.isSafeInteger(newStart) ||
            newStart < 0 ||
            newStart + node.lenFrames > src.lenFrames()
          ) {
            throw new OutOfBoundsError(
              "slip delta exceeds backing AudioSource bounds",
            );
          }
          valStack.push(
            new SourceSpan(
              node.bufferId,
              newStart,
              node.lenFrames,
              node.reversed,
              node.inverted,
              node.gain,
            ),
          );
        } else {
          work.push({
            tag: "BUILD_SLIP_XF",
            node,
            lCnt: node.left.length,
            rCnt: node.right.length,
          });
          for (let i = node.right.length - 1; i >= 0; i--) {
            work.push({ tag: "SLIP", node: node.right[i], depth: depth + 1 });
          }
          for (let i = node.left.length - 1; i >= 0; i--) {
            work.push({ tag: "SLIP", node: node.left[i], depth: depth + 1 });
          }
        }
      } else {
        const { node, lCnt, rCnt } = task;
        const rightSlipped: AudioPieceNode[] = new Array(rCnt);
        for (let i = rCnt - 1; i >= 0; i--) {
          rightSlipped[i] = valStack.pop()!;
        }
        const leftSlipped: AudioPieceNode[] = new Array(lCnt);
        for (let i = lCnt - 1; i >= 0; i--) {
          leftSlipped[i] = valStack.pop()!;
        }
        valStack.push(
          new CrossfadePiece(
            leftSlipped,
            rightSlipped,
            node.lenFrames,
            node.curve,
            node.windowStart,
            node.totalXfadeFrames,
            node.reversed,
          ),
        );
      }
    }

    return valStack;
  }

  #pieceAtEnd(pos: number): AudioPieceNode {
    let cursor = 0;
    for (let i = 0; i < this.#pieces.length; i++) {
      const p = this.#pieces[i];
      const pEnd = cursor + p.lenFrames;
      if (pEnd >= pos) {
        return p;
      }
      cursor = pEnd;
    }
    throw new OutOfBoundsError("no piece found ending at boundary");
  }

  #pieceAtStart(pos: number): AudioPieceNode {
    let cursor = 0;
    for (let i = 0; i < this.#pieces.length; i++) {
      const p = this.#pieces[i];
      const pEnd = cursor + p.lenFrames;
      if (cursor <= pos && pos < pEnd) {
        return p;
      }
      cursor = pEnd;
    }
    throw new OutOfBoundsError("no piece found starting at boundary");
  }

  #extendPieceRight(piece: AudioPieceNode, delta: number): AudioPieceNode {
    if (piece instanceof SilencePiece) {
      return new SilencePiece(delta);
    }
    if (piece instanceof SourceSpan) {
      const bid = piece.bufferId.asU32();
      const src = this.#sources[bid];
      let newStart: number;
      if (!piece.reversed) {
        newStart = piece.startFrame + piece.lenFrames;
        if (newStart + delta > src.lenFrames()) {
          throw new OutOfBoundsError(
            "roll/slide extension exceeds backing source length",
          );
        }
      } else {
        if (piece.startFrame < delta) {
          throw new OutOfBoundsError(
            "roll/slide reversed extension precedes backing source frame 0",
          );
        }
        newStart = piece.startFrame - delta;
      }
      return new SourceSpan(
        piece.bufferId,
        newStart,
        delta,
        piece.reversed,
        piece.inverted,
        piece.gain,
      );
    }
    throw new InvalidParameterError(
      "roll_edit",
      "cannot extend across CrossfadePiece boundary",
    );
  }

  #extendPieceLeft(piece: AudioPieceNode, delta: number): AudioPieceNode {
    if (piece instanceof SilencePiece) {
      return new SilencePiece(delta);
    }
    if (piece instanceof SourceSpan) {
      const bid = piece.bufferId.asU32();
      const src = this.#sources[bid];
      let newStart: number;
      if (!piece.reversed) {
        if (piece.startFrame < delta) {
          throw new OutOfBoundsError(
            "roll/slide extension precedes backing source frame 0",
          );
        }
        newStart = piece.startFrame - delta;
      } else {
        newStart = piece.startFrame + piece.lenFrames;
        if (newStart + delta > src.lenFrames()) {
          throw new OutOfBoundsError(
            "roll/slide reversed extension exceeds backing source length",
          );
        }
      }
      return new SourceSpan(
        piece.bufferId,
        newStart,
        delta,
        piece.reversed,
        piece.inverted,
        piece.gain,
      );
    }
    throw new InvalidParameterError(
      "roll_edit",
      "cannot extend across CrossfadePiece boundary",
    );
  }
}
