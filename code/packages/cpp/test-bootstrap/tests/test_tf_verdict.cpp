// test_tf_verdict.cpp -- Verdict core, IEEE-754 bit canonicalization, 15-ID vocab, and PRNG.
#include <cstdint>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "iso_test.h"
#include "test_bootstrap.hpp"

namespace {

template <class Ex, class Fn>
bool throws_ex(Fn fn) {
    try {
        fn();
    } catch (const Ex&) {
        return true;
    }
    return false;
}

void test_verdict_and_f64() {
    tf::Verdict p = tf::Verdict::pass();
    ISO_CHECK(p.passed());
    ISO_CHECK(!p.failed());
    ISO_CHECK(p.failure_id().empty());

    tf::Verdict f = tf::Verdict::fail(tf::kFailNotDeepEqual, "mismatch");
    ISO_CHECK(f.failed());
    ISO_CHECK(f.failure_id() == "not-deep-equal");
    ISO_CHECK(f.message() == "mismatch");

    tf::Verdict fcopy = f;
    ISO_CHECK(fcopy.failed());
    ISO_CHECK(fcopy.failure_id() == "not-deep-equal");
    tf::Verdict fmoved = std::move(fcopy);
    ISO_CHECK(fmoved.failed());
    ISO_CHECK(fcopy.passed());

    // Canonical IEEE-754 float64 behavior.
    const std::uint64_t pzero = tf::double_to_f64_bits(0.0);
    const std::uint64_t nzero = tf::double_to_f64_bits(-0.0);
    ISO_CHECK(pzero == 0ULL);
    ISO_CHECK(nzero == 0x8000000000000000ULL);
    ISO_CHECK(tf::canonical_f64(pzero) != tf::canonical_f64(nzero));
    ISO_CHECK(tf::canonical_f64(0x7ff0000000000001ULL) == tf::kCanonicalNanBits);
    ISO_CHECK(tf::canonical_f64(0xfff8000000000007ULL) == tf::kCanonicalNanBits);

    // deep_equal checks.
    const tf::Verdict eq_nan = tf::deep_equal(tf::Value::f64_bits(0x7ff0000000000001ULL),
                                              tf::Value::f64_bits(0xfff8000000000009ULL));
    ISO_CHECK(eq_nan.passed());

    const tf::Verdict ne_zero = tf::deep_equal(tf::Value::f64_bits(nzero), tf::Value::f64_bits(pzero));
    ISO_CHECK(ne_zero.failed());
    ISO_CHECK(ne_zero.failure_id() == "not-deep-equal");
    ISO_CHECK(ne_zero.message() == "expected D0000000000000000, got D8000000000000000");

    // error_is checks.
    const tf::Verdict e_none = tf::error_is(std::nullopt, "E_A");
    ISO_CHECK(e_none.failed());
    ISO_CHECK(e_none.failure_id() == "no-error");

    const tf::Verdict e_wrong = tf::error_is("E_B", "E_A");
    ISO_CHECK(e_wrong.failed());
    ISO_CHECK(e_wrong.failure_id() == "wrong-error");

    const tf::Verdict e_ok = tf::error_is("E_A", "E_A");
    ISO_CHECK(e_ok.passed());
}

void test_closed_vocabulary() {
    const char* const valid_ids[] = {
        "not-deep-equal", "no-error", "wrong-error", "panic", "corpus-mismatch", "corpus-malformed",
        "property-counterexample", "property-exhausted", "property-timeout", "property-panic",
        "fuzz-crash", "fuzz-timeout", "fuzz-oom", "fuzz-leak", "fuzz-panic",
    };
    for (const char* id : valid_ids) {
        ISO_CHECK(tf::is_registered_failure_id(id));
    }
    ISO_CHECK(!tf::is_registered_failure_id(""));
    ISO_CHECK(!tf::is_registered_failure_id("not-registered"));
    ISO_CHECK(!tf::is_registered_failure_id("panic "));
    ISO_CHECK(!tf::is_registered_failure_id(std::string_view("panic\0extra", 11)));
}

void test_prng_and_shuffle() {
    tf::Prng rng(0);
    ISO_CHECK(rng.next() == 0xe220a8397b1dcdafULL);
    ISO_CHECK(rng.next() == 0x6e789e6aa1b965f4ULL);
    ISO_CHECK(rng.next() == 0x06c45d188009454fULL);
    ISO_CHECK(rng.next() == 0xf88bb8a8724c81ecULL);
    ISO_CHECK(rng.next() == 0x1b39896a51a8749bULL);

    ISO_CHECK(throws_ex<tf::Error>([&] { (void)rng.bounded(0); }));
    ISO_CHECK(throws_ex<tf::Error>([&] { (void)rng.bounded(0x100000001ULL); }));
    ISO_CHECK(rng.bounded(0x100000000ULL) < 0x100000000ULL);

    ISO_CHECK(tf::fnv1a64("") == 0xcbf29ce484222325ULL);
    ISO_CHECK(tf::fnv1a64("foobar") == 0x85944171f73967e8ULL);
    ISO_CHECK(tf::sub_seed(0, "a") == tf::sub_seed(0, "a"));
    ISO_CHECK(tf::sub_seed(0, "a") != tf::sub_seed(0, "b"));

    const std::vector<std::string> ids = {"z", "a", "m", "\xc3\xa9"};
    const auto o1 = tf::shuffle_order(42, ids);
    const auto o2 = tf::shuffle_order(42, {"\xc3\xa9", "m", "a", "z"});
    ISO_CHECK(o1 == o2);
    ISO_CHECK_EQ_UINT(o1.size(), 4);
}

}  // namespace

int main() {
    test_verdict_and_f64();
    test_closed_vocabulary();
    test_prng_and_shuffle();
    return ISO_TEST_RESULT();
}
