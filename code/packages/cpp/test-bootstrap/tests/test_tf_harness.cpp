// test_tf_harness.cpp -- L0 Suite/Ctx, C++ exception boundary, TAP v14, and describe/it/hooks DSL.
#include <cstdint>
#include <iostream>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

#include "iso_test.h"
#include "test_bootstrap.hpp"

namespace {

struct RaiiFlag {
    bool* destroyed;
    ~RaiiFlag() { *destroyed = true; }
};

void test_suite_empty_and_bailout() {
    {
        tf::Suite s;
        std::string tap;
        const tf::Summary sum = s.run(tf::Options{}, &tap);
        ISO_CHECK_EQ_INT(sum.exit_code, 0);
        ISO_CHECK_EQ_UINT(sum.total, 0);
        ISO_CHECK(tap.find("TAP version 14\n# tf-lane: cpp\n# tf-seed: 0\n1..0\n") == 0);
    }
    {
        tf::Suite s;
        s.add("bad id with spaces", [] {});
        std::string tap;
        const tf::Summary sum = s.run(tf::Options{}, &tap);
        ISO_CHECK_EQ_INT(sum.exit_code, 1);
        ISO_CHECK(sum.bailed);
        ISO_CHECK(tap.find("Bail out! invalid test id") != std::string::npos);
        ISO_CHECK(tap.find("1..") == std::string::npos);
    }
    {
        tf::Suite s;
        s.add("dup/a", [] {});
        s.add("dup/a", [] {});
        std::string tap;
        const tf::Summary sum = s.run(tf::Options{}, &tap);
        ISO_CHECK_EQ_INT(sum.exit_code, 1);
        ISO_CHECK(sum.bailed);
        ISO_CHECK(tap.find("Bail out! duplicate test id") != std::string::npos);
    }
}

void test_exception_boundary_and_raii() {
    bool dtor1 = false;
    bool dtor2 = false;
    bool dtor3 = false;

    tf::Suite s;
    s.add("a/std_ex", [&] {
        RaiiFlag guard{&dtor1};
        throw std::runtime_error("SECRET_INPUT_MUST_NOT_LEAK_TO_TAP");
    });
    s.add("b/unknown_ex", [&] {
        RaiiFlag guard{&dtor2};
        throw 12345;
    });
    s.add("c/ctx_panic", [&](tf::Ctx& ctx) {
        RaiiFlag guard{&dtor3};
        ctx.panic("SECRET_PANIC_DETAIL");
    });
    s.add("d/pass", [] {});

    std::ostringstream out;
    std::ostringstream err;
    const tf::Summary sum = s.run(tf::Options{7, false, "cpp"}, out, &err);
    ISO_CHECK_EQ_INT(sum.exit_code, 1);
    ISO_CHECK_EQ_UINT(sum.total, 4);
    ISO_CHECK_EQ_UINT(sum.passed, 1);
    ISO_CHECK_EQ_UINT(sum.failed, 3);
    ISO_CHECK(!sum.bailed);

    // Every RAII stack frame unwound cleanly before returning to C.
    ISO_CHECK(dtor1);
    ISO_CHECK(dtor2);
    ISO_CHECK(dtor3);

    const std::string tap = out.str();
    ISO_CHECK(tap.find("# tf-lane: cpp\n# tf-seed: 7\n1..4\n") != std::string::npos);
    ISO_CHECK(tap.find("failure_id: \"panic\"") != std::string::npos);
    // Panic details must NEVER leak into TAP.
    ISO_CHECK(tap.find("SECRET_INPUT_MUST_NOT_LEAK_TO_TAP") == std::string::npos);
    ISO_CHECK(tap.find("SECRET_PANIC_DETAIL") == std::string::npos);
    // Details may be written to stderr.
    ISO_CHECK(err.str().find("SECRET_INPUT_MUST_NOT_LEAK_TO_TAP") != std::string::npos);
}

void test_invalid_failure_id_bailout() {
    tf::Suite s;
    s.add("t1", []() { return tf::Verdict::pass(); });
    s.add("t2", [](tf::Ctx&) { return tf::Verdict::fail("unregistered-id", "SECRET_MSG"); });
    s.add("t3", []() { return tf::Verdict::pass(); });

    std::string tap;
    // Seed 0 keeps sorted order or deterministic shuffle; check bailout invariant.
    const tf::Summary sum = s.run(tf::Options{0, false, "cpp"}, &tap);
    ISO_CHECK_EQ_INT(sum.exit_code, 1);
    ISO_CHECK(sum.bailed);
    ISO_CHECK(tap.find("Bail out! invalid failure id\n") != std::string::npos);
    ISO_CHECK(tap.find("unregistered-id") == std::string::npos);
    ISO_CHECK(tap.find("SECRET_MSG") == std::string::npos);
}

void test_yaml_safety_and_cli_exit_codes() {
    const std::string quoted = tf::yaml_quote(std::string_view("line1\nline2\t\"q\"\\b\r\x1b", 19));
    ISO_CHECK(quoted.find('\n') == std::string::npos);
    ISO_CHECK(quoted.find('\r') == std::string::npos);
    ISO_CHECK_STR_EQ(quoted.c_str(), "\"line1\\nline2\\t\\\"q\\\"\\\\b\\r\\u001b\"");

    tf::Suite s;
    s.add("ok/one", [](tf::Ctx& ctx) {
        ISO_CHECK(ctx.seed() == tf::sub_seed(42, "ok/one"));
        return tf::Verdict::pass();
    });

    {
        const char* argv[] = {"prog", "--seed", "42", "--nocapture"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = s.run_main(4, argv, out, err);
        ISO_CHECK_EQ_INT(rc, 0);
        ISO_CHECK(out.str().find("# tf-lane: cpp\n# tf-seed: 42\n") != std::string::npos);
    }
    {
        const char* bad_argv[] = {"prog", "--bogus-flag"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = s.run_main(2, bad_argv, out, err);
        ISO_CHECK_EQ_INT(rc, tf::kUsageExit);
        ISO_CHECK(out.str().empty());
        ISO_CHECK(!err.str().empty());
    }
    {
        // Closed / bad output stream must fail with exit 1.
        std::ostringstream bad_out;
        bad_out.setstate(std::ios::badbit);
        const tf::Summary sum = s.run(tf::Options{}, bad_out, nullptr);
        ISO_CHECK_EQ_INT(sum.exit_code, 1);
    }
}

void test_dsl_describe_hooks_skip_todo_and_flags() {
    tf::Runner runner;
    tf::ScopedRunner guard(runner);

    std::vector<std::string> log;
    int shared = 0;

    tf::describe("suite", [&] {
        tf::before_all([&] {
            shared = 100;
            log.push_back("before_all_outer");
        });
        tf::after_all([&] { log.push_back("after_all_outer"); });
        tf::before_each([&] { log.push_back("before_each_outer"); });
        tf::after_each([&] { log.push_back("after_each_outer"); });

        tf::describe("inner", [&] {
            tf::before_each([&] { log.push_back("before_each_inner"); });
            tf::after_each([&] { log.push_back("after_each_inner"); });

            tf::it("passes", [&] {
                log.push_back("body_passes");
                tf::expect(shared).to_be(100);
            });
            tf::test("throws_cleanup", [&] {
                log.push_back("body_throws");
                throw std::runtime_error("boom");
            });
        });

        tf::skip("skipped_case", "pending platform");
        tf::test_skip("skipped_alias", "not ready");
        tf::todo("todo_case", "implement later");
    });

    // --list prints sorted full names and exits 0 without running hooks.
    {
        const char* argv[] = {"prog", "--list"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = tf::run_tests(2, argv, out, err);
        ISO_CHECK_EQ_INT(rc, 0);
        ISO_CHECK(log.empty());
        ISO_CHECK(out.str().find("suite/inner/passes\n") != std::string::npos);
        ISO_CHECK(out.str().find("suite/skipped_case\n") != std::string::npos);
    }

    // --filter runs only matching tests; passing + skip + todo -> exit 0.
    {
        const char* argv[] = {"prog", "--filter", "*passes", "--format=tap", "--seed", "0"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = tf::run_tests(6, argv, out, err);
        ISO_CHECK_EQ_INT(rc, 0);
        ISO_CHECK_STR_EQ(out.str().c_str(),
                         "TAP version 14\n# tf-lane: cpp\n# tf-seed: 0\n1..1\nok 1 - suite/inner/passes\n");
        // Verify hook execution order: before_all -> before_each (outer->inner) -> body -> after_each (inner->outer) -> after_all.
        const std::vector<std::string> want = {
            "before_all_outer",
            "before_each_outer",
            "before_each_inner",
            "body_passes",
            "after_each_inner",
            "after_each_outer",
            "after_all_outer",
        };
        ISO_CHECK(log == want);
    }

    // Full run includes skip, todo, passing, and throwing test (with after_each still running!).
    log.clear();
    {
        const char* argv[] = {"prog", "--format=tap", "--no-color", "--nocapture"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = tf::run_tests(4, argv, out, err);
        ISO_CHECK_EQ_INT(rc, 1);
        const std::string tap = out.str();
        ISO_CHECK(tap.find("1..5\n") != std::string::npos);
        ISO_CHECK(tap.find("# SKIP pending platform") != std::string::npos);
        ISO_CHECK(tap.find("# SKIP not ready") != std::string::npos);
        ISO_CHECK(tap.find("# TODO implement later") != std::string::npos);
        ISO_CHECK(tap.find("failure_id: \"panic\"") != std::string::npos);
        // after_each ran even when body threw.
        int after_inner_count = 0;
        for (const auto& entry : log) {
            if (entry == "after_each_inner") {
                after_inner_count++;
            }
        }
        ISO_CHECK_EQ_INT(after_inner_count, 2);
    }

    // --fail-fast stops after first failure and --format pretty works.
    {
        tf::Runner ff;
        tf::ScopedRunner ff_guard(ff);
        int ran = 0;
        tf::test("a_fail", [&] {
            ++ran;
            tf::fail("first fails");
        });
        tf::test("b_second", [&] { ++ran; });

        const char* argv[] = {"prog", "--fail-fast", "--format", "pretty", "--no-color"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = tf::run_tests(5, argv, out, err);
        ISO_CHECK_EQ_INT(rc, 1);
        ISO_CHECK_EQ_INT(ran, 1);
        ISO_CHECK(out.str().find("[FAIL] a_fail") != std::string::npos);
    }

    // Unknown DSL flag -> exit 2 and empty stdout.
    {
        const char* argv[] = {"prog", "--invalid-flag"};
        std::ostringstream out;
        std::ostringstream err;
        const int rc = tf::run_tests(2, argv, out, err);
        ISO_CHECK_EQ_INT(rc, tf::kUsageExit);
        ISO_CHECK(out.str().empty());
    }
}

}  // namespace

int main() {
    test_suite_empty_and_bailout();
    test_exception_boundary_and_raii();
    test_invalid_failure_id_bailout();
    test_yaml_safety_and_cli_exit_codes();
    test_dsl_describe_hooks_skip_todo_and_flags();
    return ISO_TEST_RESULT();
}
