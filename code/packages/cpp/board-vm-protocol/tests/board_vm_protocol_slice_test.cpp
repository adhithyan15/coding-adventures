// Deterministic slice-contract tests, separate from the fuzz-bearing suite.
#include "board_vm_protocol.hpp"
#include "iso_test.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>

namespace bvm = ca::board_vm_protocol;

namespace {

bool read_zero(bvm::Decoder& dec, bvm::ByteView& out) {
    try {
        out = dec.read_slice(0);
        return true;
    } catch (const bvm::ProtocolError& error) {
        if (error.code() == bvm::Error::InputTooShort) {
            return false;
        }
        throw;
    }
}

template <typename F>
bool throws_code(bvm::Error expected, F&& fn) {
    try {
        fn();
    } catch (const bvm::ProtocolError& error) {
        return error.code() == expected;
    } catch (...) {
        return false;
    }
    return false;
}

void test_cpp_null_empty_slice_is_repeatable_and_zero_width() {
    bvm::Decoder dec(bvm::ByteView{});
    bvm::ByteView out;
    ISO_CHECK(read_zero(dec, out));
    ISO_CHECK(out.size() == 0);
    ISO_CHECK(dec.offset() == 0);
    ISO_CHECK(dec.remaining_len() == 0);
    ISO_CHECK(read_zero(dec, out));
    ISO_CHECK(out.size() == 0);
    ISO_CHECK(dec.offset() == 0);
    ISO_CHECK(dec.remaining_len() == 0);
    dec.finish();
}

void test_cpp_nonnull_zero_slice_preserves_cursor() {
    static const std::uint8_t bytes[2] = { 0x11u, 0x22u };
    bvm::Decoder empty_nonnull(bytes, 0);
    bvm::ByteView out;
    bool empty_read_ok = read_zero(empty_nonnull, out);
    ISO_CHECK_MSG(empty_read_ok, "cpp_nonnull_zero_refusal");
    if (empty_read_ok) {
        ISO_CHECK(out.size() == 0);
        ISO_CHECK(out.data() == bytes);
    }
    ISO_CHECK_MSG(empty_nonnull.offset() == 0, "cpp_nonnull_zero_advance");
    if (empty_nonnull.offset() == 0) {
        empty_nonnull.finish();
    }

    {
        bvm::Decoder dec(bytes, sizeof bytes);
        bool start_read_ok = read_zero(dec, out);
        ISO_CHECK_MSG(start_read_ok, "cpp_nonnull_zero_refusal");
        if (start_read_ok) {
            ISO_CHECK(out.size() == 0);
            ISO_CHECK(out.data() == &bytes[0]);
        }
        ISO_CHECK_MSG(dec.offset() == 0, "cpp_nonnull_zero_advance");
    }
    {
        bvm::Decoder dec(bytes, sizeof bytes);
        (void)dec.read_slice(1);
        ISO_CHECK(dec.offset() == 1);
        bool interior_read_ok = read_zero(dec, out);
        ISO_CHECK_MSG(interior_read_ok, "cpp_nonnull_zero_refusal");
        if (interior_read_ok) {
            ISO_CHECK(out.size() == 0);
            ISO_CHECK(out.data() == &bytes[1]);
        }
        ISO_CHECK_MSG(dec.offset() == 1, "cpp_nonnull_zero_advance");
    }
    {
        bvm::Decoder dec(bytes, sizeof bytes);
        (void)dec.read_slice(2);
        ISO_CHECK(dec.offset() == 2);
        bool end_read_ok = read_zero(dec, out);
        ISO_CHECK_MSG(end_read_ok, "cpp_nonnull_zero_refusal");
        if (end_read_ok) {
            ISO_CHECK(out.size() == 0);
            ISO_CHECK(out.data() == &bytes[2]);
        }
        ISO_CHECK_MSG(dec.offset() == 2, "cpp_nonnull_zero_advance");
        if (dec.offset() == 2) {
            dec.finish();
        }
    }
}

void test_cpp_failed_read_preserves_state() {
    static const std::uint8_t bytes[1] = { 0x11u };
    bvm::Decoder dec(bytes, sizeof bytes);
    (void)dec.read_slice(1);
    ISO_CHECK(dec.offset() == 1);
    ISO_CHECK(throws_code(bvm::Error::InputTooShort, [&dec] {
        (void)dec.read_slice(1);
    }));
    ISO_CHECK(dec.offset() == 1);
    bvm::ByteView after_short;
    ISO_CHECK(read_zero(dec, after_short));
    ISO_CHECK(after_short.size() == 0);
    ISO_CHECK(after_short.data() == &bytes[1]);
    ISO_CHECK(dec.offset() == 1);
    dec.finish();

    ISO_CHECK(throws_code(bvm::Error::PayloadTooLarge, [&dec] {
        (void)dec.read_slice((std::numeric_limits<std::size_t>::max)());
    }));
    ISO_CHECK(dec.offset() == 1);
    bvm::ByteView after_overflow;
    ISO_CHECK(read_zero(dec, after_overflow));
    ISO_CHECK(after_overflow.size() == 0);
    ISO_CHECK(after_overflow.data() == &bytes[1]);
    ISO_CHECK(dec.offset() == 1);
    dec.finish();
}

void test_cpp_empty_composite_prefix_is_consumed() {
    static const std::uint8_t encoded[1] = { 0x00u };
    bvm::Decoder dec(encoded, sizeof encoded);
    bvm::ByteView bytes = dec.read_bytes();
    ISO_CHECK(bytes.size() == 0);
    ISO_CHECK(bytes.data() == &encoded[1]);
    ISO_CHECK(dec.offset() == 1);
    dec.finish();
}

int run_case(const char *name) {
    if (std::strcmp(name, "cpp_null_empty_slice_is_repeatable_and_zero_width") == 0) {
        test_cpp_null_empty_slice_is_repeatable_and_zero_width();
    } else if (std::strcmp(name, "cpp_nonnull_zero_slice_preserves_cursor") == 0) {
        test_cpp_nonnull_zero_slice_preserves_cursor();
    } else if (std::strcmp(name, "cpp_failed_read_preserves_state") == 0) {
        test_cpp_failed_read_preserves_state();
    } else if (std::strcmp(name, "cpp_empty_composite_prefix_is_consumed") == 0) {
        test_cpp_empty_composite_prefix_is_consumed();
    } else {
        ISO_CHECK_MSG(false, "unknown deterministic slice case");
    }
    return ISO_TEST_RESULT();
}

} // namespace

int main(int argc, char **argv) {
    if (argc == 3 && std::strcmp(argv[1], "--case") == 0) {
        return run_case(argv[2]);
    }
    if (argc != 1) {
        ISO_CHECK_MSG(false, "expected no arguments or --case CASE_NAME");
        return ISO_TEST_RESULT();
    }
    test_cpp_null_empty_slice_is_repeatable_and_zero_width();
    test_cpp_nonnull_zero_slice_preserves_cursor();
    test_cpp_failed_read_preserves_state();
    test_cpp_empty_composite_prefix_is_consumed();
    return ISO_TEST_RESULT();
}
