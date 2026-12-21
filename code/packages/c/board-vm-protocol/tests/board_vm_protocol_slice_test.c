/* Deterministic slice-contract tests, separate from the fuzz-bearing suite. */
#include "board_vm_protocol.h"
#include "iso_test.h"

#include <stddef.h>
#include <stdint.h>
#include <string.h>

static void test_c_null_empty_slice_is_repeatable_and_zero_width(void) {
    bvm_decoder_t dec = bvm_decoder_new(NULL, 0);
    uint8_t sentinel_byte = 0xA5;
    const uint8_t *out = &sentinel_byte;

    ISO_CHECK(bvm_decoder_read_slice(&dec, 0, &out) == BVM_OK);
    ISO_CHECK(out == NULL);
    ISO_CHECK(bvm_decoder_offset(&dec) == 0);
    ISO_CHECK(bvm_decoder_remaining_len(&dec) == 0);
    out = &sentinel_byte;
    ISO_CHECK(bvm_decoder_read_slice(&dec, 0, &out) == BVM_OK);
    ISO_CHECK(out == NULL);
    ISO_CHECK(bvm_decoder_offset(&dec) == 0);
    ISO_CHECK(bvm_decoder_remaining_len(&dec) == 0);
    ISO_CHECK(bvm_decoder_finish(&dec) == BVM_OK);
}

static void test_c_nonnull_zero_slice_preserves_cursor(void) {
    static const uint8_t bytes[2] = { 0x11u, 0x22u };
    const uint8_t *out = NULL;
    bvm_decoder_t empty_nonnull = bvm_decoder_new(bytes, 0);
    bvm_error_t result = bvm_decoder_read_slice(&empty_nonnull, 0, &out);
    ISO_CHECK_MSG(result == BVM_OK, "c_nonnull_zero_refusal");
    if (result == BVM_OK) {
        ISO_CHECK(out == bytes);
    }
    ISO_CHECK_MSG(bvm_decoder_offset(&empty_nonnull) == 0, "c_nonnull_zero_advance");
    if (bvm_decoder_offset(&empty_nonnull) == 0) {
        ISO_CHECK(bvm_decoder_finish(&empty_nonnull) == BVM_OK);
    }

    {
        bvm_decoder_t dec = bvm_decoder_new(bytes, sizeof bytes);
        bvm_error_t start_result = bvm_decoder_read_slice(&dec, 0, &out);
        ISO_CHECK_MSG(start_result == BVM_OK, "c_nonnull_zero_refusal");
        if (start_result == BVM_OK) {
            ISO_CHECK(out == &bytes[0]);
        }
        ISO_CHECK_MSG(bvm_decoder_offset(&dec) == 0, "c_nonnull_zero_advance");
    }
    {
        bvm_decoder_t dec = bvm_decoder_new(bytes, sizeof bytes);
        ISO_CHECK(bvm_decoder_read_slice(&dec, 1, &out) == BVM_OK);
        ISO_CHECK(bvm_decoder_offset(&dec) == 1);
        bvm_error_t interior_result = bvm_decoder_read_slice(&dec, 0, &out);
        ISO_CHECK_MSG(interior_result == BVM_OK, "c_nonnull_zero_refusal");
        if (interior_result == BVM_OK) {
            ISO_CHECK(out == &bytes[1]);
        }
        ISO_CHECK_MSG(bvm_decoder_offset(&dec) == 1, "c_nonnull_zero_advance");
    }
    {
        bvm_decoder_t dec = bvm_decoder_new(bytes, sizeof bytes);
        ISO_CHECK(bvm_decoder_read_slice(&dec, 2, &out) == BVM_OK);
        ISO_CHECK(bvm_decoder_offset(&dec) == 2);
        bvm_error_t end_result = bvm_decoder_read_slice(&dec, 0, &out);
        ISO_CHECK_MSG(end_result == BVM_OK, "c_nonnull_zero_refusal");
        if (end_result == BVM_OK) {
            ISO_CHECK(out == &bytes[2]);
        }
        ISO_CHECK_MSG(bvm_decoder_offset(&dec) == 2, "c_nonnull_zero_advance");
        if (bvm_decoder_offset(&dec) == 2) {
            ISO_CHECK(bvm_decoder_finish(&dec) == BVM_OK);
        }
    }
}

static void test_c_failed_read_preserves_state(void) {
    static const uint8_t bytes[1] = { 0x11u };
    uint8_t sentinel_byte = 0xA5;
    const uint8_t *out = &sentinel_byte;
    bvm_decoder_t dec = bvm_decoder_new(bytes, sizeof bytes);

    ISO_CHECK(bvm_decoder_read_slice(&dec, 1, &out) == BVM_OK);
    ISO_CHECK(out == &bytes[0]);
    out = &sentinel_byte;
    ISO_CHECK(bvm_decoder_read_slice(&dec, 1, &out) == BVM_ERR_INPUT_TOO_SHORT);
    ISO_CHECK(bvm_decoder_offset(&dec) == 1);
    ISO_CHECK(out == &sentinel_byte);
    ISO_CHECK(bvm_decoder_read_slice(&dec, 0, &out) == BVM_OK);
    ISO_CHECK(out == &bytes[1]);
    ISO_CHECK(bvm_decoder_offset(&dec) == 1);
    ISO_CHECK(bvm_decoder_finish(&dec) == BVM_OK);

    out = &sentinel_byte;
    ISO_CHECK(bvm_decoder_read_slice(&dec, (size_t)-1, &out) == BVM_ERR_PAYLOAD_TOO_LARGE);
    ISO_CHECK(bvm_decoder_offset(&dec) == 1);
    ISO_CHECK(out == &sentinel_byte);
    ISO_CHECK(bvm_decoder_read_slice(&dec, 0, &out) == BVM_OK);
    ISO_CHECK(out == &bytes[1]);
    ISO_CHECK(bvm_decoder_offset(&dec) == 1);
    ISO_CHECK(bvm_decoder_finish(&dec) == BVM_OK);
}

static void test_c_empty_composite_prefix_is_consumed(void) {
    static const uint8_t encoded[1] = { 0x00u };
    const uint8_t *bytes = NULL;
    size_t len = 99;
    bvm_decoder_t dec = bvm_decoder_new(encoded, sizeof encoded);

    ISO_CHECK(bvm_decoder_read_bytes(&dec, &bytes, &len) == BVM_OK);
    ISO_CHECK(len == 0);
    ISO_CHECK(bytes == &encoded[1]);
    ISO_CHECK(bvm_decoder_offset(&dec) == 1);
    ISO_CHECK(bvm_decoder_finish(&dec) == BVM_OK);
}

static int run_case(const char *name) {
    if (strcmp(name, "c_null_empty_slice_is_repeatable_and_zero_width") == 0) {
        test_c_null_empty_slice_is_repeatable_and_zero_width();
    } else if (strcmp(name, "c_nonnull_zero_slice_preserves_cursor") == 0) {
        test_c_nonnull_zero_slice_preserves_cursor();
    } else if (strcmp(name, "c_failed_read_preserves_state") == 0) {
        test_c_failed_read_preserves_state();
    } else if (strcmp(name, "c_empty_composite_prefix_is_consumed") == 0) {
        test_c_empty_composite_prefix_is_consumed();
    } else {
        ISO_CHECK_MSG(0, "unknown deterministic slice case");
    }
    return ISO_TEST_RESULT();
}

int main(int argc, char **argv) {
    if (argc == 3 && strcmp(argv[1], "--case") == 0) {
        return run_case(argv[2]);
    }
    if (argc != 1) {
        ISO_CHECK_MSG(0, "expected no arguments or --case CASE_NAME");
        return ISO_TEST_RESULT();
    }
    test_c_null_empty_slice_is_repeatable_and_zero_width();
    test_c_nonnull_zero_slice_preserves_cursor();
    test_c_failed_read_preserves_state();
    test_c_empty_composite_prefix_is_consumed();
    return ISO_TEST_RESULT();
}
