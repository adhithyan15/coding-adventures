/**
 * Browser `AudioWorklet` processor adapter and `@coding-adventures/web-audio-sink`
 * host bridge (`StudioAudioWorkletHost`, `renderToWebAudioSink`).
 */

import { floatToPcm16 } from "@coding-adventures/pcm-audio";
import {
  createAudioBufferFromPcm,
  playPcmBuffer,
  type AudioContextLike,
  type PcmPlaybackBuffer,
  type PlaybackReport,
  type WebAudioSinkOptions,
} from "@coding-adventures/web-audio-sink";

import { SUB_BLOCK_FRAMES } from "./constants.js";
import {
  WebHostError,
  safeFormatValue,
  validateStereoFloat32Buffers,
  validateWavBounceParams,
} from "./errors.js";
import { StudioSession } from "./session.js";

export {
  createAudioBufferFromPcm,
  playPcmBuffer,
  type AudioContextLike,
  type PcmPlaybackBuffer,
  type PlaybackReport,
  type WebAudioSinkOptions,
};

function clampFloat32Unit(x: number): number {
  if (!Number.isFinite(x)) {
    return 0.0;
  }
  if (x > 1.0) {
    return 1.0;
  }
  if (x < -1.0) {
    return -1.0;
  }
  return Math.fround(x);
}

/**
 * Render `durationSeconds` of a `StudioSession` into a mono 16-bit `PcmPlaybackBuffer`
 * compatible with `@coding-adventures/web-audio-sink`.
 */
export function renderSessionToPcmPlaybackBuffer(
  session: StudioSession,
  durationSeconds: number,
): PcmPlaybackBuffer {
  if (!(session instanceof StudioSession)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `session must be a StudioSession, got ${safeFormatValue(session)}`,
    );
  }
  const totalFrames = validateWavBounceParams(session.sampleRateHz, durationSeconds);
  const staged = StudioSession.fromProject(session.toProject());
  staged.play();

  const samples = new Int16Array(totalFrames);
  const chunkL = new Float64Array(SUB_BLOCK_FRAMES);
  const chunkR = new Float64Array(SUB_BLOCK_FRAMES);
  let offset: number = 0;

  while (offset < totalFrames) {
    const subFrames: number = Math.min(SUB_BLOCK_FRAMES, totalFrames - offset);
    const subL = chunkL.subarray(0, subFrames);
    const subR = chunkR.subarray(0, subFrames);
    staged.renderBlock(subL, subR);
    for (let i: number = 0; i < subFrames; i += 1) {
      const mono: number = 0.5 * (subL[i] + subR[i]);
      const [pcm16] = floatToPcm16(mono);
      const dstIdx: number = Number(offset + i);
      samples[dstIdx] = pcm16;
    }
    offset = Number(offset + subFrames);
  }

  return Object.freeze({
    samples,
    format: Object.freeze({
      sampleRateHz: session.sampleRateHz,
      channelCount: 1,
      bitDepth: 16 as const,
    }),
  });
}

/**
 * Render `durationSeconds` from `session`, mix stereo to mono Int16 PCM, and
 * play through `@coding-adventures/web-audio-sink`.
 *
 * `options.audioContext` is required: the application creates it and passes it
 * in. This library never looks an audio device up for itself.
 */
export async function renderToWebAudioSink(
  session: StudioSession,
  durationSeconds: number,
  options: WebAudioSinkOptions,
): Promise<PlaybackReport> {
  const pcmBuffer = renderSessionToPcmPlaybackBuffer(session, durationSeconds);
  return playPcmBuffer(pcmBuffer, options);
}

/**
 * Browser `AudioWorkletProcessor`-compatible stereo host adapter wrapping `StudioSession`.
 */
export class StudioAudioWorkletHost {
  readonly session: StudioSession;
  #scratchL: Float64Array;
  #scratchR: Float64Array;

  constructor(session: StudioSession) {
    if (!(session instanceof StudioSession)) {
      throw new WebHostError(
        "INVALID_PARAMETER",
        `session must be a StudioSession, got ${safeFormatValue(session)}`,
      );
    }
    this.session = session;
    this.#scratchL = new Float64Array(128);
    this.#scratchR = new Float64Array(128);
  }

  /**
   * Standard `AudioWorkletProcessor.process(_inputs, outputs)` stereo output adapter.
   * Validates `outputs[0]` stereo `Float32Array` channels (`1..=65536` frames),
   * renders `Float64Array` audio via `StudioSession.renderBlock`, and writes finite
   * `[-1, 1]` `Float32` samples. Always returns `true` to keep the processor alive.
   */
  processQuantum(outputs: readonly (readonly Float32Array[])[]): boolean {
    if (!Array.isArray(outputs) || outputs.length === 0) {
      throw new WebHostError("INVALID_PARAMETER", "outputs must contain at least one output bus");
    }
    const primary = outputs[0];
    if (!Array.isArray(primary) || primary.length < 2) {
      throw new WebHostError("INVALID_PARAMETER", "primary output bus must have 2 stereo channels");
    }
    const outL = primary[0];
    const outR = primary[1];
    const frames = validateStereoFloat32Buffers(outL, outR);

    if (this.#scratchL.length < frames) {
      this.#scratchL = new Float64Array(frames);
      this.#scratchR = new Float64Array(frames);
    }
    const subL = this.#scratchL.subarray(0, frames);
    const subR = this.#scratchR.subarray(0, frames);
    this.session.renderBlock(subL, subR);

    for (let i = 0; i < frames; i += 1) {
      outL[i] = clampFloat32Unit(subL[i]);
      outR[i] = clampFloat32Unit(subR[i]);
    }
    return true;
  }

  /** Convenience wrapper to bounce and play through `web-audio-sink`. */
  renderToWebAudioSink(
    durationSeconds: number,
    options: WebAudioSinkOptions,
  ): Promise<PlaybackReport> {
    return renderToWebAudioSink(this.session, durationSeconds, options);
  }
}
