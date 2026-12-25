/**
 * The Warrant file's `example` blocks, one test each, named
 * `warrant example <name>` (KILN22 section 10.4).
 *
 * HAND-WRITTEN, NOT WARRANT-DERIVED: the TypeScript Warrant compiler cannot
 * read `lz77.warrant` (KILN22 section 14, Q7), so each expression below was
 * copied into TypeScript by hand. The gate checks that the set of names here
 * equals the set of names in the file. It cannot check that a body says what
 * the file says.
 *
 * A test's name is fixed by the file, so it carries no CWE number. The CWE
 * class each group of examples bears on is in the comment above the group, and
 * the whole map is in WEAKNESSES.md.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  compress,
  decode,
  decompress,
  deserialiseTokens,
  encode,
  serialiseTokens,
  token,
} from "../src/lz77.js";
import { admit, concat, copyMatch, err, frame, hex, ok, outcome, rep, same, step } from "./warrant-support.js";

const fourMib = (): Uint8Array => rep(65, 4 * 1024 * 1024);
const sixtyFourMib = (): Uint8Array => rep(65, 64 * 1024 * 1024);

// Each row is [name, what the implementation (or the model) does, what the file says].
const EXAMPLES: ReadonlyArray<readonly [string, () => unknown, () => unknown]> = [
  ["encode_empty", () => outcome(() => encode(hex(""))), () => ok([])],
  ["compress_empty", () => outcome(() => compress(hex(""))), () => ok(hex("00000000"))],
  ["decompress_empty_stream", () => outcome(() => decompress(hex("00000000"))), () => ok(hex(""))],
  ["decode_no_tokens", () => outcome(() => decode([], hex(""))), () => ok(hex(""))],
  ["encode_zero_byte", () => outcome(() => encode(hex("00"))), () => ok([token(0, 0, 0)])],
  ["encode_ff_byte", () => outcome(() => encode(hex("ff"))), () => ok([token(0, 0, 255)])],
  ["compress_single_a", () => outcome(() => compress(hex("41"))), () => ok(hex("0000000100000041"))],
  ["vector1_no_repetition", () => outcome(() => compress(hex("4142434445"))), () => ok(hex("000000050000004100000042000000430000004400000045"))],
  ["vector1_back", () => outcome(() => decompress(hex("000000050000004100000042000000430000004400000045"))), () => ok(hex("4142434445"))],
  ["vector2_tokens", () => outcome(() => encode(hex("41414141414141"))), () => ok([token(0, 0, 65), token(1, 5, 65)])],
  ["vector2_wire", () => outcome(() => compress(hex("41414141414141"))), () => ok(hex("000000020000004100010541"))],
  ["vector3_tokens", () => outcome(() => encode(hex("4142414241424142"))), () => ok([token(0, 0, 65), token(0, 0, 66), token(2, 5, 66)])],
  ["vector3_wire", () => outcome(() => compress(hex("4142414241424142"))), () => ok(hex("00000003000000410000004200020542"))],
  ["vector3_back", () => outcome(() => decompress(hex("00000003000000410000004200020542"))), () => ok(hex("4142414241424142"))],
  ["vector4_wire", () => outcome(() => compress(hex("414142434242414243"))), () => ok(hex("00000009000000410000004100000042000000430000004200000042000000410000004200000043"))],
  ["vector5_min_match_two", () => outcome(() => encode(hex("414142434242414243"), 4096, 255, 2, 4194304)), () => ok([token(0, 0, 65), token(0, 0, 65), token(0, 0, 66), token(0, 0, 67), token(0, 0, 66), token(0, 0, 66), token(5, 2, 67)])],
  ["longest_match_tie_takes_the_largest_offset", () => outcome(() => encode(rep(65, 16), 4096, 4, 3, 4194304)), () => ok([token(0, 0, 65), token(1, 4, 65), token(6, 4, 65), token(11, 4, 65)])],
  ["run_longer_than_the_window", () => outcome(() => encode(concat(rep(65, 16), rep(65, 4)), 4, 255, 3, 4194304)), () => ok([token(0, 0, 65), token(1, 18, 65)])],
  ["match_just_outside_the_window", () => outcome(() => encode(hex("616263645861626364"), 4, 255, 3, 4194304)), () => ok([token(0, 0, 97), token(0, 0, 98), token(0, 0, 99), token(0, 0, 100), token(0, 0, 88), token(0, 0, 97), token(0, 0, 98), token(0, 0, 99), token(0, 0, 100)])],
  ["match_just_inside_the_window", () => outcome(() => encode(hex("616263645861626364"), 5, 255, 3, 4194304)), () => ok([token(0, 0, 97), token(0, 0, 98), token(0, 0, 99), token(0, 0, 100), token(0, 0, 88), token(5, 3, 100)])],
  ["nine_zero_bytes", () => outcome(() => compress(hex("000000000000000000"))), () => ok(hex("000000020000000000010700"))],
  ["nine_ff_bytes", () => outcome(() => compress(hex("ffffffffffffffffff"))), () => ok(hex("00000002000000ff000107ff"))],
  ["maximum_length", () => outcome(() => encode(concat(rep(65, 256), hex("41")))), () => ok([token(0, 0, 65), token(1, 255, 65)])],
  ["long_run_round_trips", () => outcome(() => decompress(compress(rep(65, 8192)))), () => ok(rep(65, 8192))],
  ["model_overlap_period_two", () => step(hex("4142"), 2, 5, 66), () => hex("4142414241424142")],
  ["model_overlap_period_one", () => step(hex("41"), 1, 5, 65), () => hex("41414141414141")],
  ["model_copy_without_overlap", () => copyMatch(hex("41424344"), 4, 3), () => hex("414243")],
  ["model_literal_appends_one_byte", () => step(hex(""), 0, 0, 122), () => hex("7a")],
  ["admit_literal_on_empty_output", () => admit(0, 0, 0, 1), () => ok(1)],
  ["admit_literal_with_offset_one", () => admit(1, 0, 10, 100), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_literal_with_offset_at_the_window", () => admit(4096, 0, 5000, 6000), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_offset_zero_copy", () => admit(0, 3, 10, 100), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_offset_one_past_the_start", () => admit(3, 1, 2, 100), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_offset_exactly_at_the_start", () => admit(2, 1, 2, 100), () => ok(4)],
  ["admit_offset_at_the_window", () => admit(4096, 1, 5000, 6000), () => ok(5002)],
  ["admit_offset_beyond_the_window", () => admit(4097, 1, 5000, 6000), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_literal_offset_beyond_the_window", () => admit(4097, 0, 0, 100), () => err("OFFSET_OUT_OF_RANGE")],
  ["admit_maximum_length", () => admit(1, 255, 1, 257), () => ok(257)],
  ["admit_one_byte_over_the_budget", () => admit(1, 255, 1, 256), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["admit_length_above_the_wire_maximum", () => admit(1, 256, 1, 1000), () => err("INVALID_TOKEN")],
  ["frame_empty_input", () => frame(0, 0, 0), () => err("MALFORMED_HEADER")],
  ["frame_empty_stream", () => frame(4, 0, 0), () => ok(0)],
  ["frame_cut_stream", () => frame(11, 2, 100), () => err("TRUNCATED_INPUT")],
  ["frame_trailing_bytes", () => frame(9, 1, 100), () => err("TRAILING_BYTES")],
  ["frame_token_budget_before_truncation", () => frame(8, 4294967295, 100), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["decompress_empty_bytes", () => outcome(() => decompress(hex(""))), () => err("MALFORMED_HEADER")],
  ["decompress_cut_header", () => outcome(() => decompress(hex("000000"))), () => err("MALFORMED_HEADER")],
  ["deserialise_cut_header", () => outcome(() => deserialiseTokens(hex("000000"))), () => err("MALFORMED_HEADER")],
  ["decompress_huge_declared_count_and_no_tokens", () => outcome(() => decompress(hex("ffffffff"))), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["decompress_huge_declared_count", () => outcome(() => decompress(hex("ffffffff0000006800000069"))), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["decompress_declared_count_at_the_token_budget", () => outcome(() => decompress(hex("00400000"))), () => err("TRUNCATED_INPUT")],
  ["decompress_cut_mid_token", () => outcome(() => decompress(hex("000000030000004100000042000205"))), () => err("TRUNCATED_INPUT")],
  ["decompress_cut_between_tokens", () => outcome(() => decompress(hex("000000030000004100000042"))), () => err("TRUNCATED_INPUT")],
  ["deserialise_cut_between_tokens", () => outcome(() => deserialiseTokens(hex("000000030000004100000042"))), () => err("TRUNCATED_INPUT")],
  ["decompress_offset_zero_copy", () => outcome(() => decompress(hex("0000000100000378"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_offset_past_the_start", () => outcome(() => decompress(hex("0000000100050378"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_offset_past_the_start_after_output", () => outcome(() => decompress(hex("000000020000004100020142"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decode_offset_past_the_start", () => outcome(() => decode([token(0, 0, 65), token(2, 1, 66)], hex(""))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_offset_beyond_the_window", () => outcome(() => decompress(hex("0000000110010100"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_literal_offset_beyond_the_window", () => outcome(() => decompress(hex("00000001ffff0041"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decode_offset_beyond_the_window_with_history", () => outcome(() => decode([token(4097, 1, 66)], rep(65, 8192))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decode_offset_exactly_at_the_window", () => outcome(() => decode([token(4096, 1, 66)], rep(65, 4096))), () => ok(concat(rep(65, 4096), hex("4142")))],
  ["decompress_literal_with_offset_one", () => outcome(() => decompress(hex("000000020000004100010042"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_literal_with_offset_at_the_window", () => outcome(() => decompress(hex("0000000110000041"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decode_literal_with_offset_one_and_history", () => outcome(() => decode([token(1, 0, 66)], hex("41"))), () => err("OFFSET_OUT_OF_RANGE")],
  ["decompress_literal_with_offset_zero", () => outcome(() => decompress(hex("0000000100000041"))), () => ok(hex("41"))],
  ["decompress_one_trailing_byte", () => outcome(() => decompress(hex("000000010000006800"))), () => err("TRAILING_BYTES")],
  ["decompress_count_smaller_than_the_body", () => outcome(() => decompress(hex("000000010000006800000069"))), () => err("TRAILING_BYTES")],
  ["decompress_bytes_after_an_empty_stream", () => outcome(() => decompress(hex("0000000000"))), () => err("TRAILING_BYTES")],
  ["deserialise_trailing_bytes", () => outcome(() => deserialiseTokens(hex("000000010000006800"))), () => err("TRAILING_BYTES")],
  ["window_parameter_beyond_the_window", () => outcome(() => encode(hex("41"), 4097, 255, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["max_match_parameter_too_wide", () => outcome(() => encode(hex("41"), 4096, 256, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["compress_window_parameter_beyond_the_window", () => outcome(() => compress(hex("41"), 4097, 255, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["compress_max_match_parameter_too_wide", () => outcome(() => compress(hex("41"), 4096, 256, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["encode_window_parameter_zero", () => outcome(() => encode(hex("41"), 0, 255, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["encode_min_match_parameter_zero", () => outcome(() => encode(hex("41"), 4096, 255, 0, 4194304)), () => err("INVALID_PARAMETER")],
  ["encode_min_match_parameter_too_wide", () => outcome(() => encode(hex("41"), 4096, 255, 256, 4194304)), () => err("INVALID_PARAMETER")],
  ["compress_window_parameter_zero", () => outcome(() => compress(hex("41"), 0, 255, 3, 4194304)), () => err("INVALID_PARAMETER")],
  ["compress_min_match_parameter_zero", () => outcome(() => compress(hex("41"), 4096, 255, 0, 4194304)), () => err("INVALID_PARAMETER")],
  ["compress_min_match_parameter_too_wide", () => outcome(() => compress(hex("41"), 4096, 255, 256, 4194304)), () => err("INVALID_PARAMETER")],
  ["smallest_parameters_are_legal", () => outcome(() => encode(hex("4141"), 1, 0, 1, 4194304)), () => ok([token(0, 0, 65), token(0, 0, 65)])],
  ["output_exactly_at_the_budget", () => outcome(() => decompress(hex("000000020000004100010541"), 7, 4194304)), () => ok(hex("41414141414141"))],
  ["output_one_over_the_budget", () => outcome(() => decompress(hex("000000020000004100010541"), 6, 4194304)), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["maximum_expansion_is_stopped", () => outcome(() => decompress(hex("00000003000000410001ff410001ff41"), 512, 4194304)), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["seed_and_output_exactly_at_the_budget", () => outcome(() => decode([token(0, 0, 66)], hex("41"), 2)), () => ok(hex("4142"))],
  ["seed_counts_against_the_budget", () => outcome(() => decode([token(0, 0, 66)], hex("41"), 1)), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["seed_alone_over_the_budget", () => outcome(() => decode([], hex("4142"), 1)), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["default_output_budget_is_64_mib", () => outcome(() => decode([token(0, 0, 66)], sixtyFourMib())), () => err("OUTPUT_LIMIT_EXCEEDED")],
  ["tokens_exactly_at_the_budget", () => outcome(() => decompress(hex("00000003000000410000004200020542"), 67108864, 3)), () => ok(hex("4142414241424142"))],
  ["tokens_one_over_the_budget", () => outcome(() => decompress(hex("00000003000000410000004200020542"), 67108864, 2)), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["default_token_budget_is_4194304", () => outcome(() => decompress(hex("00400001"))), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["deserialise_over_the_token_budget", () => outcome(() => deserialiseTokens(hex("00400001"))), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["serialise_exactly_at_the_token_budget", () => outcome(() => serialiseTokens([token(0, 0, 65), token(0, 0, 66)], 2)), () => ok(hex("000000020000004100000042"))],
  ["serialise_over_the_token_budget", () => outcome(() => serialiseTokens([token(0, 0, 65), token(0, 0, 66)], 1)), () => err("TOKEN_LIMIT_EXCEEDED")],
  ["input_exactly_at_the_budget", () => outcome(() => compress(hex("41"), 4096, 255, 3, 1)), () => ok(hex("0000000100000041"))],
  ["encode_input_over_the_budget", () => outcome(() => encode(hex("4142"), 4096, 255, 3, 1)), () => err("INPUT_LIMIT_EXCEEDED")],
  ["compress_input_over_the_budget", () => outcome(() => compress(hex("4142"), 4096, 255, 3, 1)), () => err("INPUT_LIMIT_EXCEEDED")],
  ["default_encode_input_budget_is_4_mib", () => outcome(() => encode(concat(fourMib(), hex("41")))), () => err("INPUT_LIMIT_EXCEEDED")],
  ["default_compress_input_budget_is_4_mib", () => outcome(() => compress(concat(fourMib(), hex("41")))), () => err("INPUT_LIMIT_EXCEEDED")],
];

// `same` compares results; the models that return bytes are wrapped as values.
const asResult = (value: unknown) =>
  value instanceof Uint8Array ? ok(value) : (value as ReturnType<typeof admit>);

describe("warrant examples", () => {
  for (const [name, actual, expected] of EXAMPLES) {
    it(`warrant example ${name}`, () => {
      expect(same(asResult(actual()), asResult(expected()))).toBe(true);
    });
  }
});
