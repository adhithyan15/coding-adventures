/**
 * Web Audio sink playback integration for browser environments (MUS06).
 */

import {
  createAudioBufferFromPcm,
  playPcmBuffer,
  type AudioContextLike,
  type PlaybackReport,
  type WebAudioSinkOptions,
} from "@coding-adventures/web-audio-sink";

import { parsePortableScore } from "./portable_parser.js";
import { renderPortableScoreToPcm, renderScoreToPcm } from "./render.js";
import { parseScore } from "./score_parser.js";
import { PortableScore, TextScore } from "./types.js";

/**
 * Playback options with the audio device made explicit.
 *
 * The caller's program creates the `AudioContext` (for example
 * `new AudioContext()` in a click handler) and hands it in. This library never
 * looks one up on `globalThis`.
 */
export type MusicPlaybackOptions = WebAudioSinkOptions & {
  readonly audioContext: AudioContextLike;
};

/**
 * Refuse to play without an injected context (CWE-20 / least authority).
 *
 * `web-audio-sink` would otherwise fall back to the ambient browser device, so
 * the check happens here, before any rendering, for untyped callers too.
 */
function requireAudioContext(options: MusicPlaybackOptions): void {
  if (!options || typeof options.audioContext !== "object" || !options.audioContext) {
    throw new TypeError("options.audioContext is required");
  }
}

export {
  createAudioBufferFromPcm,
  type AudioContextLike,
  type PlaybackReport,
  type WebAudioSinkOptions,
};

/**
 * Render a TextScore and play it through Web Audio.
 */
export async function playScore(
  score: TextScore,
  options: MusicPlaybackOptions,
  maxSampleCount?: number,
): Promise<PlaybackReport> {
  requireAudioContext(options);
  const rendered = renderScoreToPcm(score, maxSampleCount);
  return playPcmBuffer(
    {
      samples: rendered.pcmBuffer.samples,
      format: {
        sampleRateHz: rendered.pcmBuffer.pcmFormat.integerSampleRate(),
        channelCount: 1,
        bitDepth: 16,
      },
    },
    options,
  );
}

/**
 * Parse a beginner sheet music string, render it, and play it through Web Audio.
 */
export async function playScoreText(
  text: string,
  options: MusicPlaybackOptions,
  maxSampleCount?: number,
): Promise<PlaybackReport> {
  requireAudioContext(options);
  const score = parseScore(text);
  return playScore(score, options, maxSampleCount);
}

/**
 * Render a PortableScore and play it through Web Audio.
 */
export async function playPortableScore(
  score: PortableScore,
  options: MusicPlaybackOptions,
  maxSampleCount?: number,
): Promise<PlaybackReport> {
  requireAudioContext(options);
  const rendered = renderPortableScoreToPcm(score, maxSampleCount);
  return playPcmBuffer(
    {
      samples: rendered.pcmBuffer.samples,
      format: {
        sampleRateHz: rendered.pcmBuffer.pcmFormat.integerSampleRate(),
        channelCount: 1,
        bitDepth: 16,
      },
    },
    options,
  );
}

/**
 * Parse a portable score text, render it, and play it through Web Audio.
 */
export async function playPortableScoreText(
  text: string,
  options: MusicPlaybackOptions,
  maxSampleCount?: number,
): Promise<PlaybackReport> {
  requireAudioContext(options);
  const score = parsePortableScore(text);
  return playPortableScore(score, options, maxSampleCount);
}
