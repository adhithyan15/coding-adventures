/**
 * The fuzzer's starting inputs, committed so that a campaign is the same every
 * time (KILN22 section 10.6).
 *
 * Each target reads its bytes its own way; see `fuzz.test.ts`. The corpus is
 * written as hex in a `.ts` file, so that it is a declared, type-checked input
 * like any other and needs no file access to load.
 */

const hex = (text: string): Uint8Array =>
  Uint8Array.from({ length: text.length / 2 }, (_, i) =>
    Number.parseInt(text.slice(2 * i, 2 * i + 2), 16),
  );

/** Compressed streams: every CMP00 vector, and one of each way to be wrong. */
export const STREAMS: readonly Uint8Array[] = [
  "00000000", // the empty stream
  // Longer valid streams: most one-byte changes to their literals stay valid.
  "00000006000000410001034200020543000402440001094500030346",
  "000000080000004100000042000000430000004400000045000000460000004700000048",
    "0000000100000041", // "A"
  "000000050000004100000042000000430000004400000045", // vector 1
  "000000020000004100010541", // vector 2, an overlapping copy
  "00000003000000410000004200020542", // vector 3
  "000000020000000000010700", // nine zero bytes
  "000000000000", // bytes after the last token
  "000000030000004100000042", // cut between tokens
  "0000000100000378", // a copy with offset 0
  "0000000100050378", // a copy from before the start
  "ffffffff", // a count no budget allows
  "000000", // too short for a header
  "00000003000000410001ff410001ff41", // more output than the fuzz budget
].map(hex);

/** Token lists, five bytes a token: offset (2), length (2), literal (1). */
export const TOKEN_BYTES: readonly Uint8Array[] = [
  "0000000041",
  "00000000410001000541",
  "000000004100000000420002000542",
  "0000010041", // a length too wide for the wire
  "1001000141", // an offset past the window
  "00000000410001ffff41",
].map(hex);

/** Plain data after a three-byte head: the window, longest and shortest match. */
export const PLAIN: readonly Uint8Array[] = [
  "f0ff0341414141414141",
  "04ff0361626364586162636461626364",
  "000000414243",
  "05040241414141414141414141414141414141",
].map(hex);
