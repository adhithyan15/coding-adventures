import type { AudioBlock } from "./block.js";
import { InvalidInputError } from "./error.js";
import type { AuxSend, ChannelStrip } from "./strip.js";

const audioBlockChannelData = new WeakMap<AudioBlock, readonly Float64Array[]>();
const genuineAuxSends = new WeakSet<AuxSend>();
const genuineChannelStrips = new WeakSet<ChannelStrip>();

export function registerAudioBlockChannels(
  block: AudioBlock,
  channels: readonly Float64Array[]
): void {
  audioBlockChannelData.set(block, channels);
}

export function hasAudioBlockChannels(block: AudioBlock): boolean {
  return audioBlockChannelData.has(block);
}

export function registerAuxSend(send: AuxSend): void {
  genuineAuxSends.add(send);
}

export function isGenuineAuxSend(send: unknown): send is AuxSend {
  return typeof send === "object" && send !== null && genuineAuxSends.has(send as AuxSend);
}

export function registerChannelStrip(strip: ChannelStrip): void {
  genuineChannelStrips.add(strip);
}

export function isGenuineChannelStrip(strip: unknown): strip is ChannelStrip {
  return (
    typeof strip === "object" && strip !== null && genuineChannelStrips.has(strip as ChannelStrip)
  );
}

/** Return `true` if two typed array views share overlapping bytes in the same `ArrayBuffer`. */
export function typedArraysAlias(a: ArrayBufferView, b: ArrayBufferView): boolean {
  if (a === b) return true;
  if (a.buffer !== b.buffer) return false;
  const aStart = a.byteOffset;
  const aEnd = aStart + a.byteLength;
  const bStart = b.byteOffset;
  const bEnd = bStart + b.byteLength;
  return aStart < bEnd && bStart < aEnd;
}

/** Verify that two `AudioBlock` instances do not alias each other or share buffer slices. */
export function assertBlocksDisjoint(a: AudioBlock, b: AudioBlock): void {
  if (a === b) {
    throw new InvalidInputError("input and output AudioBlock instances must not be aliased");
  }
  const aCh = audioBlockChannelData.get(a);
  const bCh = audioBlockChannelData.get(b);
  if (aCh === undefined || bCh === undefined) {
    throw new InvalidInputError("input and output must be valid AudioBlock instances");
  }
  for (let i = 0; i < aCh.length; i++) {
    for (let j = 0; j < bCh.length; j++) {
      if (typedArraysAlias(aCh[i], bCh[j])) {
        throw new InvalidInputError("input and output channel buffers must not be aliased");
      }
    }
  }
}
