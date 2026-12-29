/**
 * The host boundary: audio output is injected, never looked up (issue 24089).
 *
 * Proving a negative ("the library never touches the global device") without
 * patching the global takes two halves:
 *
 *   1. Behaviour: with no context passed in, playback is refused.
 *   2. Structure: the library's syntax tree names no ambient object at all.
 *      Comments are not part of the tree, so prose may mention them freely.
 */
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";

import {
  playPcmBuffer,
  type AudioContextLike,
  type WebAudioSinkOptions,
} from "../src/index.js";

// Compile-time proof that a real browser context still satisfies the narrow
// interface. If the two drift apart, the test build fails here.
const acceptsBrowserContext = (context: AudioContext): AudioContextLike => context;
void acceptsBrowserContext;

const AMBIENT_NAMES = new Set([
  "globalThis",
  "global",
  "window",
  "self",
  "AudioContext",
  "webkitAudioContext",
  "OfflineAudioContext",
]);

/** Ambient names used by `source`, as identifiers or string literals. */
function ambientReferences(source: string): string[] {
  const found: string[] = [];
  const visit = (node: ts.Node): void => {
    if ((ts.isIdentifier(node) || ts.isStringLiteralLike(node)) && AMBIENT_NAMES.has(node.text)) {
      found.push(node.text);
    }
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile("source.ts", source, ts.ScriptTarget.Latest, true));
  return found;
}

test("the library source names no global audio device", () => {
  // Compiled tests live in dist-test/tests/, two levels below the package.
  const sourceDirectory = new URL("../../src/", import.meta.url);
  const files = readdirSync(sourceDirectory).filter((name) => name.endsWith(".ts"));
  assert.ok(files.includes("web-audio-sink.ts"));
  for (const file of files) {
    const source = readFileSync(new URL(file, sourceDirectory), "utf8");
    assert.deepEqual(ambientReferences(source), [], file);
  }
});

test("negative control: the source check sees each way of reaching the global", () => {
  assert.deepEqual(ambientReferences("new AudioContext();"), ["AudioContext"]);
  assert.deepEqual(ambientReferences("globalThis.AudioContext;"), ["globalThis", "AudioContext"]);
  assert.deepEqual(ambientReferences('window["webkitAudioContext"];'), ["window", "webkitAudioContext"]);
  assert.deepEqual(ambientReferences("// globalThis in a comment\nlet a: AudioContextLike;"), []);
});

test("playPcmBuffer refuses to play without an injected context", async () => {
  const format = { sampleRateHz: 44_100 };
  const missing = [undefined, null, {}, { audioContext: null }, { audioContext: 1 }];
  for (const bad of missing) {
    const options = bad as unknown as WebAudioSinkOptions;
    for (const samples of [[1], []]) {
      await assert.rejects(
        playPcmBuffer({ samples, format }, options),
        { name: "TypeError", message: "options.audioContext is required" },
      );
    }
  }
});
