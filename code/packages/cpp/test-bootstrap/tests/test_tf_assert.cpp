// test_tf_assert.cpp -- Level 1 expect(...) matchers, .not_(), fail(), and Suite integration.
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

#include "iso_test.h"
#include "test_bootstrap.hpp"

namespace {

void test_passing_expectations() {
    const double nan1 = tf::f64_bits_to_double(0x7ff0000000000001ULL);
    const double nan2 = tf::f64_bits_to_double(0xfff8000000000009ULL);
    const double pzero = 0.0;
    const double nzero = -0.0;

    int x = 42;
    int* p = &x;
    int* nullp = nullptr;
    std::optional<int> empty_opt;
    std::optional<int> full_opt = 7;

    tf::expect(42).to_be(42);
    tf::expect(42).to_be(42U);
    tf::expect(-1).not_().to_be(4294967295U);
    tf::expect(true).not_().to_be(1);
    tf::expect("hello").to_be(std::string("hello"));
    tf::expect(p).to_be(&x);
    tf::expect(nan1).to_be(nan2);
    tf::expect(pzero).not_().to_be(nzero);

    const std::vector<int> v1{1, 2, 3};
    const std::vector<int> v2{1, 2, 3};
    const std::vector<int> v3{1, 2, 4};
    tf::expect(v1).to_equal(v2);
    tf::expect(v1).not_().to_equal(v3);

    const tf::Value tv1 = tf::Value::list({tf::Value::integer(1), tf::Value::text("a")});
    const tf::Value tv2 = tf::Value::list({tf::Value::integer(1), tf::Value::text("a")});
    tf::expect(tv1).to_be(tv2);
    tf::expect(tv1).to_equal(tv2);

    tf::expect(true).to_be_truthy();
    tf::expect(1).to_be_truthy();
    tf::expect("non-empty").to_be_truthy();
    tf::expect(false).to_be_falsy();
    tf::expect(0).to_be_falsy();
    tf::expect("").to_be_falsy();
    tf::expect(tf::Value::null()).to_be_falsy();

    tf::expect(nullptr).to_be_null();
    tf::expect(nullp).to_be_null();
    tf::expect(empty_opt).to_be_null();
    tf::expect(tf::Value::null()).to_be_null();

    tf::expect(p).to_be_defined();
    tf::expect(full_opt).to_be_defined();
    tf::expect(tf::Value::integer(0)).to_be_defined();

    tf::expect(nan1).to_be_nan();
    tf::expect(1.5).not_().to_be_nan();

    tf::expect(10).to_be_greater_than(5);
    tf::expect(10).to_be_greater_than_or_equal(10);
    tf::expect(5).to_be_less_than(10);
    tf::expect(5).to_be_less_than_or_equal(5);
    tf::expect(-1).to_be_less_than(1U);

    tf::expect(1.001).to_be_close_to(1.002, 2);
    tf::expect(1.0).to_be_close_to(1.0, 2);
    tf::expect(1.0).not_().to_be_close_to(1.5, 2);
    tf::expect(nan1).not_().to_be_close_to(1.0, 2);

    tf::expect(std::string("hello world")).to_contain("world");
    tf::expect(std::string("hello world")).not_().to_contain("xyz");
    tf::expect(v1).to_contain(2);
    tf::expect(v1).not_().to_contain(99);
    tf::expect(tv1).to_contain(tf::Value::text("a"));
    std::map<std::string, int> mp{{"alpha", 1}};
    tf::expect(mp).to_contain(std::string("alpha"));

    tf::expect(std::string("abc")).to_have_length(3);
    tf::expect("abcd").to_have_length(4);
    tf::expect(v1).to_have_length(3);
    tf::expect(tv1).to_have_length(2);

    tf::expect(std::string("order-1234-ok")).to_match("order-[0-9]+-ok");
    tf::expect("abc").not_().to_match("^[0-9]+$");

    tf::expect([] { throw std::runtime_error("bad input 42"); }).to_throw();
    tf::expect([] { throw std::runtime_error("bad input 42"); }).to_throw<std::runtime_error>();
    tf::expect([] { throw std::runtime_error("bad input 42"); }).to_throw("input 42");
    tf::expect([] {}).not_().to_throw();

    tf::expect_deep_equal(tv1, tv2);
    tf::expect_error_is("E_OK", "E_OK");
}

void test_failing_expectations_capture() {
    tf::AssertionCapture cap;

    tf::expect(1).to_be(2);
    ISO_CHECK_EQ_UINT(cap.failures(), 1);
    ISO_CHECK_STR_EQ(cap.last_failure_id().c_str(), "not-deep-equal");

    tf::expect(1).not_().to_be(1);
    tf::expect(std::vector<int>{1}).to_equal(std::vector<int>{2});
    tf::expect(false).to_be_truthy();
    tf::expect(true).to_be_falsy();
    tf::expect(42).to_be_null();
    tf::expect(nullptr).to_be_defined();
    tf::expect(1.0).to_be_nan();
    tf::expect(1).to_be_greater_than(2);
    tf::expect(1).to_be_greater_than_or_equal(2);
    tf::expect(2).to_be_less_than(1);
    tf::expect(2).to_be_less_than_or_equal(1);
    tf::expect(1.0).to_be_close_to(2.0, 2);
    tf::expect("abc").to_contain("z");
    tf::expect("abc").to_have_length(99);
    tf::expect("abc").to_match("^[0-9]+$");
    tf::expect([] {}).to_throw();
    tf::expect([] { throw std::runtime_error("x"); }).to_throw<std::logic_error>();
    tf::expect([] { throw std::runtime_error("x"); }).to_throw("missing");
    tf::fail("explicit failure check");
    ISO_CHECK_EQ_UINT(cap.failures(), 20);

    tf::expect_error_is(std::nullopt, "E1");
    ISO_CHECK_STR_EQ(cap.last_failure_id().c_str(), "no-error");

    tf::expect_error_is("E2", "E1");
    ISO_CHECK_STR_EQ(cap.last_failure_id().c_str(), "wrong-error");
    ISO_CHECK_EQ_UINT(cap.failures(), 22);
}

void test_expect_in_suite_reports_tap_failure() {
    tf::Suite s;
    s.add("l1/pass", [] {
        tf::expect(2 + 2).to_be(4);
        tf::expect("hello").to_match("^hel");
    });
    s.add("l1/fail", [] { tf::expect(2 + 2).to_be(5); });

    std::string tap;
    const tf::Summary sum = s.run(tf::Options{}, &tap);
    ISO_CHECK_EQ_INT(sum.exit_code, 1);
    ISO_CHECK_EQ_UINT(sum.passed, 1);
    ISO_CHECK_EQ_UINT(sum.failed, 1);
    ISO_CHECK(tap.find("failure_id: \"not-deep-equal\"") != std::string::npos);
    ISO_CHECK(tap.find("expected 4 to be 5") != std::string::npos);
}

}  // namespace

int main() {
    test_passing_expectations();
    test_failing_expectations_capture();
    test_expect_in_suite_reports_tap_failure();
    return ISO_TEST_RESULT();
}
