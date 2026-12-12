// tf_harness.hpp -- Level 0 runner, exception boundary, TAP v14, and DSL (TF01k).
// ============================================================================
//
// WHAT THIS PROVIDES
// ------------------
// 1. Direct C++17 RAII binding over `tf_harness.h` (`Suite`, `Ctx`, `Options`,
//    `Summary`, `yaml_quote`, `Suite::run_main`) emitting `# tf-lane: cpp`
//    through the authoritative C engine.
// 2. An exception-safe boundary: every callback passed to C is a `noexcept`
//    trampoline.  Escaping C++ exceptions allow stack RAII objects to unwind
//    cleanly in C++ and map to `Verdict::fail("panic", "the test panicked")`
//    without leaking `e.what()` into TAP (TF01 section 5.2).
// 3. An ergonomic Jest/Vitest-style test DSL (`describe`, `it`, `test`,
//    `skip`, `test_skip`, `todo`, `before_each`, `after_each`, `before_all`,
//    `after_all`, `run_tests`) backed by the same C PRNG, byte-order sort,
//    Fisher-Yates shuffle, sub-seed derivation, YAML quoting, and 15-ID
//    failure vocabulary.

#ifndef CA_TF_HARNESS_HPP
#define CA_TF_HARNESS_HPP

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <functional>
#include <iostream>
#include <memory>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>
#include <vector>

#include "tf_prng.hpp"
#include "tf_types.hpp"
#include "tf_verdict.hpp"

extern "C" {
#include "tf_harness.h"
}

namespace ca::tf {

inline constexpr const char* kLane = "cpp";
inline constexpr int kUsageExit = TF_USAGE_EXIT;

// ---------------------------------------------------------------------------
// Exception types caught at the test-runner boundary
// ---------------------------------------------------------------------------

class AssertionFailed : public Error {
public:
    AssertionFailed(std::string failure_id, std::string message)
        : Error(message), failure_id_(std::move(failure_id)), message_(std::move(message)) {}

    const std::string& failure_id() const noexcept { return failure_id_; }
    const std::string& message() const noexcept { return message_; }

private:
    std::string failure_id_;
    std::string message_;
};

class PanicSignal : public std::exception {
public:
    explicit PanicSignal(std::string detail) : detail_(std::move(detail)) {}
    const char* what() const noexcept override { return "ca::tf::PanicSignal"; }
    const std::string& detail() const noexcept { return detail_; }

private:
    std::string detail_;
};

// ---------------------------------------------------------------------------
// YAML double-quoted scalar escaping (delegates to C tf_yaml_quote)
// ---------------------------------------------------------------------------

inline std::string yaml_quote(std::string_view text) {
    detail::OwnedCStr q(tf_yaml_quote(text.data() != nullptr ? text.data() : "", text.size()));
    if (!q) {
        throw Error("tf::yaml_quote allocation failed");
    }
    return std::string(q.get());
}

// ---------------------------------------------------------------------------
// Options, Outcome, Summary
// ---------------------------------------------------------------------------

struct Options {
    std::uint64_t seed = 0;
    bool sabotage = false;
    std::string lane = kLane;
};

struct Outcome {
    std::string id;
    Verdict verdict;
};

struct Summary {
    std::size_t total = 0;
    std::size_t passed = 0;
    std::size_t failed = 0;
    std::size_t skipped = 0;
    std::size_t todo = 0;
    bool bailed = false;
    int exit_code = 0;
    std::vector<Outcome> outcomes;
};

namespace detail {

inline tf_ctx_t*& active_cpp_ctx_slot() noexcept {
    thread_local tf_ctx_t* active = nullptr;
    return active;
}

class ActiveCtxGuard {
public:
    explicit ActiveCtxGuard(tf_ctx_t* ctx) noexcept : prev_(active_cpp_ctx_slot()) {
        active_cpp_ctx_slot() = ctx;
    }
    ~ActiveCtxGuard() { active_cpp_ctx_slot() = prev_; }

    ActiveCtxGuard(const ActiveCtxGuard&) = delete;
    ActiveCtxGuard& operator=(const ActiveCtxGuard&) = delete;

private:
    tf_ctx_t* prev_;
};

inline int ostream_write(void* user, const char* data, std::size_t len) noexcept {
    auto* os = static_cast<std::ostream*>(user);
    if (os == nullptr || !os->good()) {
        return -1;
    }
    if (len > 0) {
        os->write(data, static_cast<std::streamsize>(len));
        if (!os->good()) {
            return -1;
        }
    }
    return 0;
}

inline int ostream_flush(void* user) noexcept {
    auto* os = static_cast<std::ostream*>(user);
    if (os == nullptr) {
        return -1;
    }
    os->flush();
    return os->good() ? 0 : -1;
}

inline tf_sink_t make_ostream_sink(std::ostream* os) noexcept {
    tf_sink_t s{};
    s.write_fn = ostream_write;
    s.flush_fn = ostream_flush;
    s.user = os;
    return s;
}

inline void write_err_line(const tf_sink_t* err_out, std::string_view msg) noexcept {
    if (err_out != nullptr && err_out->write_fn != nullptr) {
        if (!msg.empty()) {
            (void)err_out->write_fn(err_out->user, msg.data(), msg.size());
        }
        (void)err_out->write_fn(err_out->user, "\n", 1);
    }
}

inline bool parse_u64_strict(std::string_view s, std::uint64_t& out) noexcept {
    if (s.empty()) {
        return false;
    }
    std::uint64_t acc = 0;
    for (char ch : s) {
        if (ch < '0' || ch > '9') {
            return false;
        }
        const std::uint64_t d = static_cast<std::uint64_t>(ch - '0');
        if (acc > (UINT64_MAX - d) / 10u) {
            return false;
        }
        acc = acc * 10u + d;
    }
    out = acc;
    return true;
}

inline bool byte_order_less(std::string_view a, std::string_view b) noexcept {
    const std::size_t min_len = a.size() < b.size() ? a.size() : b.size();
    for (std::size_t i = 0; i < min_len; ++i) {
        const auto ua = static_cast<unsigned char>(a[i]);
        const auto ub = static_cast<unsigned char>(b[i]);
        if (ua != ub) {
            return ua < ub;
        }
    }
    return a.size() < b.size();
}

}  // namespace detail

// ---------------------------------------------------------------------------
// Ctx (non-owning wrapper over tf_ctx_t*)
// ---------------------------------------------------------------------------

class Ctx {
public:
    explicit Ctx(tf_ctx_t* raw) noexcept : ctx_(raw) {}

    tf_ctx_t* raw() const noexcept { return ctx_; }

    std::uint64_t seed() const noexcept { return ctx_ != nullptr ? ctx_->seed : 0; }
    bool sabotage() const noexcept { return ctx_ != nullptr ? ctx_->sabotage : false; }

    Verdict deep_equal(const Value& actual, const Value& expected) const {
        return Verdict::adopt(tf_ctx_deep_equal(ctx_, actual.raw(), expected.raw()));
    }

    Verdict error_is(std::optional<std::string_view> raised, std::string_view expected_id) const {
        std::string expected(expected_id);
        if (!raised.has_value()) {
            return Verdict::adopt(tf_ctx_error_is(ctx_, nullptr, expected.c_str()));
        }
        std::string actual(*raised);
        return Verdict::adopt(tf_ctx_error_is(ctx_, actual.c_str(), expected.c_str()));
    }

    [[noreturn]] void panic(std::string_view detail) const {
        if (ctx_ != nullptr && ctx_->err_out != nullptr) {
            detail::write_err_line(ctx_->err_out, detail);
        }
        throw PanicSignal(std::string(detail));
    }

private:
    tf_ctx_t* ctx_;
};

// Returns the active `Ctx` inside a running test, or `std::nullopt` outside.
inline std::optional<Ctx> current_ctx() noexcept {
    tf_ctx_t* raw = detail::active_cpp_ctx_slot();
    if (raw == nullptr) {
        raw = tf_current_ctx();
    }
    if (raw == nullptr) {
        return std::nullopt;
    }
    return Ctx(raw);
}

// ---------------------------------------------------------------------------
// Suite (strict TF01 L0 suite wrapper over tf_suite_t)
// ---------------------------------------------------------------------------

class Suite {
public:
    Suite() noexcept {
        tf_suite_init(&suite_);
        tf_suite_set_lane(&suite_, kLane);
    }

    ~Suite() { tf_suite_free(&suite_); }

    Suite(const Suite&) = delete;
    Suite& operator=(const Suite&) = delete;

    Suite(Suite&& other) noexcept : suite_(other.suite_), closures_(std::move(other.closures_)) {
        tf_suite_init(&other.suite_);
        tf_suite_set_lane(&other.suite_, kLane);
    }

    Suite& operator=(Suite&& other) noexcept {
        if (this != &other) {
            tf_suite_free(&suite_);
            suite_ = other.suite_;
            closures_ = std::move(other.closures_);
            tf_suite_init(&other.suite_);
            tf_suite_set_lane(&other.suite_, kLane);
        }
        return *this;
    }

    const tf_suite_t* raw() const noexcept { return &suite_; }
    tf_suite_t* raw_mut() noexcept { return &suite_; }

    template <typename Fn>
    void add(std::string_view id, Fn&& fn) {
        auto closure = std::make_unique<TestFn>(wrap_fn(std::forward<Fn>(fn)));
        std::string id_str(id);
        if (tf_suite_add(&suite_, id_str.c_str(), &Suite::trampoline, closure.get()) != 0) {
            throw Error("tf::Suite::add failed (allocation error)");
        }
        closures_.push_back(std::move(closure));
    }

    Summary run(const Options& opts, std::ostream& out, std::ostream* err = nullptr) const {
        tf_options_t c_opts = tf_options_default();
        c_opts.seed = opts.seed;
        c_opts.sabotage = opts.sabotage;
        std::string lane = opts.lane.empty() ? std::string(kLane) : opts.lane;
        c_opts.lane = lane.c_str();

        tf_sink_t out_sink = detail::make_ostream_sink(&out);
        tf_sink_t err_sink = detail::make_ostream_sink(err);
        tf_summary_t c_sum;
        tf_summary_init(&c_sum);
        (void)tf_suite_run(&suite_, &c_opts, &out_sink, err != nullptr ? &err_sink : nullptr, &c_sum);

        Summary sum;
        sum.total = c_sum.total;
        sum.passed = c_sum.passed;
        sum.failed = c_sum.failed;
        sum.bailed = c_sum.bailed;
        sum.exit_code = c_sum.exit_code;
        try {
            sum.outcomes.reserve(c_sum.outcome_count);
            for (std::size_t i = 0; i < c_sum.outcome_count; ++i) {
                Outcome o;
                o.id = c_sum.outcomes[i].id != nullptr ? std::string(c_sum.outcomes[i].id) : std::string();
                o.verdict = Verdict::adopt(c_sum.outcomes[i].verdict);
                c_sum.outcomes[i].verdict = tf_verdict_pass();
                sum.outcomes.push_back(std::move(o));
            }
        } catch (...) {
            tf_summary_free(&c_sum);
            throw;
        }
        tf_summary_free(&c_sum);
        return sum;
    }

    Summary run(const Options& opts = Options{}, std::string* tap_out = nullptr) const {
        std::ostringstream oss;
        Summary s = run(opts, oss, nullptr);
        if (tap_out != nullptr) {
            *tap_out = oss.str();
        }
        return s;
    }

    int run_main(int argc, const char* const* argv, std::ostream& out = std::cout,
                 std::ostream& err = std::cerr) const {
        tf_options_t c_opts;
        char err_buf[256] = {};
        if (tf_parse_args(argc, argv, &c_opts, err_buf, sizeof err_buf) != 0) {
            err << "usage error: " << err_buf << "\n";
            err.flush();
            return kUsageExit;
        }
        c_opts.lane = kLane;
        tf_sink_t out_sink = detail::make_ostream_sink(&out);
        tf_sink_t err_sink = detail::make_ostream_sink(&err);
        return tf_suite_run(&suite_, &c_opts, &out_sink, &err_sink, nullptr);
    }

private:
    using TestFn = std::function<Verdict(Ctx&)>;

    template <typename Fn>
    static TestFn wrap_fn(Fn&& fn) {
        using Decayed = std::decay_t<Fn>;
        Decayed callable(std::forward<Fn>(fn));
        if constexpr (std::is_invocable_r_v<Verdict, Decayed&, Ctx&>) {
            return TestFn(std::move(callable));
        } else if constexpr (std::is_invocable_v<Decayed&, Ctx&>) {
            return [c = std::move(callable)](Ctx& ctx) mutable -> Verdict {
                c(ctx);
                return Verdict::pass();
            };
        } else if constexpr (std::is_invocable_r_v<Verdict, Decayed&>) {
            return [c = std::move(callable)](Ctx&) mutable -> Verdict { return c(); };
        } else {
            static_assert(std::is_invocable_v<Decayed&>,
                          "Suite::add callback must accept (Ctx&) or ()");
            return [c = std::move(callable)](Ctx&) mutable -> Verdict {
                c();
                return Verdict::pass();
            };
        }
    }

    static tf_verdict_t trampoline(tf_ctx_t* raw_ctx, void* user) noexcept {
        detail::ActiveCtxGuard ctx_guard(raw_ctx);
        const tf_sink_t* err_out = raw_ctx != nullptr ? raw_ctx->err_out : nullptr;
        try {
            auto* fn = static_cast<TestFn*>(user);
            Ctx ctx(raw_ctx);
            return (*fn)(ctx).release();
        } catch (const AssertionFailed& e) {
            return tf_verdict_fail(e.failure_id().c_str(), e.message().c_str());
        } catch (const PanicSignal&) {
            return tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked");
        } catch (const std::exception& e) {
            detail::write_err_line(err_out, e.what());
            return tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked");
        } catch (...) {
            detail::write_err_line(err_out, "unknown C++ exception");
            return tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked");
        }
    }

    tf_suite_t suite_{};
    std::vector<std::unique_ptr<TestFn>> closures_;
};

// ---------------------------------------------------------------------------
// Ergonomic Suite DSL: describe / it / test / skip / todo / hooks / run_tests
// ---------------------------------------------------------------------------

enum class TestKind { Normal, Skip, Todo };
enum class OutputFormat { Tap, Pretty };

struct RunConfig {
    std::uint64_t seed = 0;
    bool sabotage = false;
    std::string filter;
    bool fail_fast = false;
    bool list_only = false;
    OutputFormat format = OutputFormat::Tap;
    bool no_color = false;
};

namespace detail {

inline bool glob_match(std::string_view pattern, std::string_view text) noexcept {
    if (pattern.find('*') == std::string_view::npos) {
        return text.find(pattern) != std::string_view::npos;
    }
    std::size_t p = 0;
    std::size_t t = 0;
    std::size_t star = std::string_view::npos;
    std::size_t match = 0;
    while (t < text.size()) {
        if (p < pattern.size() && pattern[p] == text[t]) {
            ++p;
            ++t;
        } else if (p < pattern.size() && pattern[p] == '*') {
            star = p++;
            match = t;
        } else if (star != std::string_view::npos) {
            p = star + 1;
            t = ++match;
        } else {
            return false;
        }
    }
    while (p < pattern.size() && pattern[p] == '*') {
        ++p;
    }
    return p == pattern.size();
}

}  // namespace detail

class Runner {
public:
    Runner() { scopes_.push_back(Scope{""}); }

    void clear() {
        scopes_.clear();
        scopes_.push_back(Scope{""});
        scope_stack_.clear();
        scope_stack_.push_back(0);
        tests_.clear();
    }

    template <typename Fn>
    void describe(std::string_view name, Fn&& fn) {
        const std::size_t parent_idx = scope_stack_.back();
        const std::string& parent_name = scopes_[parent_idx].name;
        std::string full_name = parent_name.empty() ? std::string(name) : (parent_name + "/" + std::string(name));
        const std::size_t new_idx = scopes_.size();
        scopes_.push_back(Scope{std::move(full_name)});
        scope_stack_.push_back(new_idx);
        struct PopGuard {
            std::vector<std::size_t>& stack;
            ~PopGuard() { stack.pop_back(); }
        } pop{scope_stack_};
        fn();
    }

    template <typename Fn>
    void add_test(std::string_view name, Fn&& fn) {
        std::string full_name = qualify_name(name);
        tests_.push_back(Entry{
            std::move(full_name),
            TestKind::Normal,
            "",
            wrap_dsl_fn(std::forward<Fn>(fn)),
            scope_stack_,
        });
    }

    void add_skip(std::string_view name, std::string_view reason = {}) {
        tests_.push_back(Entry{
            qualify_name(name),
            TestKind::Skip,
            std::string(reason),
            {},
            scope_stack_,
        });
    }

    template <typename Fn>
    void add_todo(std::string_view name, std::string_view reason, Fn&& fn) {
        tests_.push_back(Entry{
            qualify_name(name),
            TestKind::Todo,
            std::string(reason),
            wrap_dsl_fn(std::forward<Fn>(fn)),
            scope_stack_,
        });
    }

    void add_todo(std::string_view name, std::string_view reason = {}) {
        tests_.push_back(Entry{
            qualify_name(name),
            TestKind::Todo,
            std::string(reason),
            {},
            scope_stack_,
        });
    }

    template <typename Fn>
    void add_before_all(Fn&& fn) {
        scopes_[scope_stack_.back()].before_all.emplace_back(std::forward<Fn>(fn));
    }

    template <typename Fn>
    void add_after_all(Fn&& fn) {
        scopes_[scope_stack_.back()].after_all.emplace_back(std::forward<Fn>(fn));
    }

    template <typename Fn>
    void add_before_each(Fn&& fn) {
        scopes_[scope_stack_.back()].before_each.emplace_back(std::forward<Fn>(fn));
    }

    template <typename Fn>
    void add_after_each(Fn&& fn) {
        scopes_[scope_stack_.back()].after_each.emplace_back(std::forward<Fn>(fn));
    }

    static bool parse_args(int argc, const char* const* argv, RunConfig& cfg, std::string& err) {
        cfg = RunConfig{};
        err.clear();
        for (int i = 1; i < argc; ++i) {
            if (argv[i] == nullptr) {
                err = "null argument";
                return false;
            }
            const std::string_view arg(argv[i]);
            if (arg == "--seed") {
                if (++i >= argc || argv[i] == nullptr) {
                    err = "--seed needs a decimal u64 value";
                    return false;
                }
                if (!detail::parse_u64_strict(argv[i], cfg.seed)) {
                    err = std::string("--seed needs a valid decimal u64, got \"") + argv[i] + "\"";
                    return false;
                }
            } else if (arg == "--sabotage") {
                if (++i >= argc || argv[i] == nullptr || std::string_view(argv[i]) != "always-pass") {
                    err = "--sabotage needs mode always-pass";
                    return false;
                }
                cfg.sabotage = true;
            } else if (arg == "--filter") {
                if (++i >= argc || argv[i] == nullptr) {
                    err = "--filter needs a pattern";
                    return false;
                }
                cfg.filter = argv[i];
            } else if (arg.rfind("--filter=", 0) == 0) {
                cfg.filter = std::string(arg.substr(9));
            } else if (arg == "--fail-fast") {
                cfg.fail_fast = true;
            } else if (arg == "--list") {
                cfg.list_only = true;
            } else if (arg == "--format=tap") {
                cfg.format = OutputFormat::Tap;
            } else if (arg == "--format=pretty") {
                cfg.format = OutputFormat::Pretty;
            } else if (arg == "--format") {
                if (++i >= argc || argv[i] == nullptr) {
                    err = "--format needs tap or pretty";
                    return false;
                }
                const std::string_view fmt(argv[i]);
                if (fmt == "tap") {
                    cfg.format = OutputFormat::Tap;
                } else if (fmt == "pretty") {
                    cfg.format = OutputFormat::Pretty;
                } else {
                    err = std::string("unknown --format value \"") + argv[i] + "\"";
                    return false;
                }
            } else if (arg == "--no-color") {
                cfg.no_color = true;
            } else if (arg == "--nocapture") {
                // Accepted and ignored per TF01 section 5.3.
            } else {
                err = std::string("unknown argument \"") + std::string(arg) + "\"";
                return false;
            }
        }
        return true;
    }

    Summary run_with_config(const RunConfig& cfg, std::ostream& out, std::ostream& err) const {
        Summary sum;

        // Check registration problems (empty or duplicate names) before running any test.
        std::vector<std::string> problems;
        for (std::size_t i = 0; i < tests_.size(); ++i) {
            if (tests_[i].name.empty()) {
                problems.emplace_back("empty test id");
            }
            for (std::size_t j = i + 1; j < tests_.size(); ++j) {
                if (tests_[i].name == tests_[j].name) {
                    problems.push_back("duplicate test id \"" + tests_[i].name + "\"");
                }
            }
        }

        if (!problems.empty()) {
            if (cfg.format == OutputFormat::Tap) {
                out << "TAP version 14\n# tf-lane: " << kLane << "\n# tf-seed: " << cfg.seed << "\nBail out! ";
                for (std::size_t i = 0; i < problems.size(); ++i) {
                    if (i > 0) {
                        out << "; ";
                    }
                    out << problems[i];
                }
                out << "\n";
                out.flush();
            } else {
                err << "Bail out! " << problems.front() << "\n";
                err.flush();
            }
            sum.total = tests_.size();
            sum.bailed = true;
            sum.exit_code = 1;
            return sum;
        }

        // Filter tests and sort by UTF-8 byte order.
        std::vector<std::size_t> selected;
        selected.reserve(tests_.size());
        for (std::size_t i = 0; i < tests_.size(); ++i) {
            if (cfg.filter.empty() || detail::glob_match(cfg.filter, tests_[i].name)) {
                selected.push_back(i);
            }
        }
        std::sort(selected.begin(), selected.end(), [&](std::size_t a, std::size_t b) {
            return detail::byte_order_less(tests_[a].name, tests_[b].name);
        });

        if (cfg.list_only) {
            for (std::size_t idx : selected) {
                out << tests_[idx].name << "\n";
            }
            out.flush();
            sum.total = selected.size();
            sum.exit_code = out.good() ? 0 : 1;
            return sum;
        }

        // Deterministic Fisher-Yates shuffle using the C engine.
        std::vector<std::string> sorted_names;
        sorted_names.reserve(selected.size());
        for (std::size_t idx : selected) {
            sorted_names.push_back(tests_[idx].name);
        }
        const std::vector<std::string> shuffled_names = shuffle_order(cfg.seed, sorted_names);

        std::vector<std::size_t> exec_order;
        exec_order.reserve(shuffled_names.size());
        for (const auto& sname : shuffled_names) {
            for (std::size_t idx : selected) {
                if (tests_[idx].name == sname) {
                    exec_order.push_back(idx);
                    break;
                }
            }
        }

        sum.total = exec_order.size();

        if (cfg.format == OutputFormat::Tap) {
            out << "TAP version 14\n# tf-lane: " << kLane << "\n# tf-seed: " << cfg.seed << "\n1.."
                << exec_order.size() << "\n";
        } else {
            out << "Running " << exec_order.size() << " test(s) [lane=" << kLane << ", seed=" << cfg.seed << "]\n";
        }
        out.flush();
        if (!out.good()) {
            sum.exit_code = 1;
            return sum;
        }

        std::vector<bool> scope_entered(scopes_.size(), false);
        std::vector<std::optional<Verdict>> scope_before_err(scopes_.size());
        std::vector<std::size_t> entered_order;
        bool hook_failed = false;

        for (std::size_t pos = 0; pos < exec_order.size(); ++pos) {
            const Entry& entry = tests_[exec_order[pos]];
            const std::size_t num = pos + 1;

            if (entry.kind == TestKind::Skip) {
                sum.skipped++;
                if (cfg.format == OutputFormat::Tap) {
                    out << "ok " << num << " - " << entry.name << " # SKIP";
                    if (!entry.reason.empty()) {
                        out << " " << entry.reason;
                    }
                    out << "\n";
                } else {
                    out << "[SKIP] " << entry.name;
                    if (!entry.reason.empty()) {
                        out << " (" << entry.reason << ")";
                    }
                    out << "\n";
                }
                if (!out.good()) {
                    sum.exit_code = 1;
                    break;
                }
                continue;
            }

            if (entry.kind == TestKind::Todo) {
                sum.todo++;
                bool todo_passed = false;
                if (entry.fn) {
                    Verdict v = run_entry_body(entry, cfg, err, scope_entered, scope_before_err, entered_order);
                    todo_passed = v.passed();
                }
                if (cfg.format == OutputFormat::Tap) {
                    out << (todo_passed ? "ok " : "not ok ") << num << " - " << entry.name << " # TODO";
                    if (!entry.reason.empty()) {
                        out << " " << entry.reason;
                    }
                    out << "\n";
                } else {
                    out << "[TODO] " << entry.name;
                    if (!entry.reason.empty()) {
                        out << " (" << entry.reason << ")";
                    }
                    out << "\n";
                }
                if (!out.good()) {
                    sum.exit_code = 1;
                    break;
                }
                continue;
            }

            Verdict verdict = run_entry_body(entry, cfg, err, scope_entered, scope_before_err, entered_order);
            if (verdict.failed() && !is_registered_failure_id(verdict.failure_id())) {
                if (cfg.format == OutputFormat::Tap) {
                    out << "Bail out! invalid failure id\n";
                    out.flush();
                } else {
                    err << "Bail out! invalid failure id\n";
                    err.flush();
                }
                sum.bailed = true;
                sum.exit_code = 1;
                break;
            }

            if (verdict.passed()) {
                sum.passed++;
                if (cfg.format == OutputFormat::Tap) {
                    out << "ok " << num << " - " << entry.name << "\n";
                } else {
                    const char* ok_tag = cfg.no_color ? "[PASS] " : "\033[32m[PASS]\033[0m ";
                    out << ok_tag << entry.name << "\n";
                }
            } else {
                sum.failed++;
                if (cfg.format == OutputFormat::Tap) {
                    out << "not ok " << num << " - " << entry.name << "\n"
                        << "  ---\n"
                        << "  failure_id: " << yaml_quote(verdict.failure_id()) << "\n"
                        << "  message: " << yaml_quote(verdict.message()) << "\n"
                        << "  ...\n";
                } else {
                    const char* fail_tag = cfg.no_color ? "[FAIL] " : "\033[31m[FAIL]\033[0m ";
                    out << fail_tag << entry.name << " [" << verdict.failure_id() << "]: " << verdict.message()
                        << "\n";
                }
            }

            Outcome outcome;
            outcome.id = entry.name;
            outcome.verdict = std::move(verdict);
            sum.outcomes.push_back(std::move(outcome));

            if (!out.good()) {
                sum.exit_code = 1;
                break;
            }
            if (cfg.fail_fast && sum.failed > 0) {
                break;
            }
        }

        // Run after_all hooks in reverse order of entered scopes (inner-to-outer).
        for (auto it = entered_order.rbegin(); it != entered_order.rend(); ++it) {
            const Scope& sc = scopes_[*it];
            for (const auto& hook : sc.after_all) {
                try {
                    hook();
                } catch (const std::exception& e) {
                    err << "after_all hook failed in \"" << sc.name << "\": " << e.what() << "\n";
                    hook_failed = true;
                } catch (...) {
                    err << "after_all hook failed in \"" << sc.name << "\": unknown exception\n";
                    hook_failed = true;
                }
            }
        }

        out.flush();
        if (sum.bailed || sum.failed > 0 || hook_failed || !out.good()) {
            sum.exit_code = 1;
        } else {
            sum.exit_code = 0;
        }
        return sum;
    }

    int run(int argc, const char* const* argv, std::ostream& out = std::cout,
            std::ostream& err = std::cerr) const {
        RunConfig cfg;
        std::string parse_err;
        if (!parse_args(argc, argv, cfg, parse_err)) {
            err << "usage error: " << parse_err << "\n";
            err.flush();
            return kUsageExit;
        }
        return run_with_config(cfg, out, err).exit_code;
    }

private:
    struct Scope {
        std::string name;
        std::vector<std::function<void()>> before_all{};
        std::vector<std::function<void()>> after_all{};
        std::vector<std::function<void()>> before_each{};
        std::vector<std::function<void()>> after_each{};
        explicit Scope(std::string n) : name(std::move(n)) {}
    };

    using TestBody = std::function<Verdict(Ctx&)>;

    struct Entry {
        std::string name;
        TestKind kind;
        std::string reason;
        TestBody fn;
        std::vector<std::size_t> scope_chain;
    };

    std::string qualify_name(std::string_view name) const {
        const std::string& prefix = scopes_[scope_stack_.back()].name;
        if (prefix.empty()) {
            return std::string(name);
        }
        return prefix + "/" + std::string(name);
    }

    template <typename Fn>
    static TestBody wrap_dsl_fn(Fn&& fn) {
        using Decayed = std::decay_t<Fn>;
        Decayed callable(std::forward<Fn>(fn));
        if constexpr (std::is_invocable_r_v<Verdict, Decayed&, Ctx&>) {
            return TestBody(std::move(callable));
        } else if constexpr (std::is_invocable_v<Decayed&, Ctx&>) {
            return [c = std::move(callable)](Ctx& ctx) mutable -> Verdict {
                c(ctx);
                return Verdict::pass();
            };
        } else if constexpr (std::is_invocable_r_v<Verdict, Decayed&>) {
            return [c = std::move(callable)](Ctx&) mutable -> Verdict { return c(); };
        } else {
            return [c = std::move(callable)](Ctx&) mutable -> Verdict {
                c();
                return Verdict::pass();
            };
        }
    }

    Verdict run_entry_body(const Entry& entry, const RunConfig& cfg, std::ostream& err,
                           std::vector<bool>& scope_entered,
                           std::vector<std::optional<Verdict>>& scope_before_err,
                           std::vector<std::size_t>& entered_order) const {
        tf_sink_t err_sink = detail::make_ostream_sink(&err);
        tf_ctx_t raw_ctx{};
        raw_ctx.seed = sub_seed(cfg.seed, entry.name);
        raw_ctx.sabotage = cfg.sabotage;
        raw_ctx.err_out = &err_sink;

        detail::ActiveCtxGuard ctx_guard(&raw_ctx);
        Ctx ctx(&raw_ctx);

        // Ensure before_all hooks for enclosing scopes have executed (outer-to-inner).
        for (std::size_t sidx : entry.scope_chain) {
            if (!scope_entered[sidx]) {
                scope_entered[sidx] = true;
                entered_order.push_back(sidx);
                for (const auto& hook : scopes_[sidx].before_all) {
                    try {
                        hook();
                    } catch (const AssertionFailed& e) {
                        scope_before_err[sidx] = Verdict::fail(e.failure_id(), e.message());
                        break;
                    } catch (const PanicSignal&) {
                        scope_before_err[sidx] = Verdict::fail(kFailPanic, "the test panicked");
                        break;
                    } catch (const std::exception& e) {
                        err << e.what() << "\n";
                        scope_before_err[sidx] = Verdict::fail(kFailPanic, "the test panicked");
                        break;
                    } catch (...) {
                        err << "unknown C++ exception\n";
                        scope_before_err[sidx] = Verdict::fail(kFailPanic, "the test panicked");
                        break;
                    }
                }
            }
            if (scope_before_err[sidx].has_value()) {
                return *scope_before_err[sidx];
            }
        }

        // Run before_each hooks (outer-to-inner), test body, then after_each hooks (inner-to-outer).
        std::optional<Verdict> result;
        bool body_ok = false;
        std::size_t ran_before_scopes = 0;

        try {
            for (std::size_t sidx : entry.scope_chain) {
                for (const auto& hook : scopes_[sidx].before_each) {
                    hook();
                }
                ran_before_scopes++;
            }
            result = entry.fn(ctx);
            body_ok = true;
        } catch (const AssertionFailed& e) {
            result = Verdict::fail(e.failure_id(), e.message());
        } catch (const PanicSignal&) {
            result = Verdict::fail(kFailPanic, "the test panicked");
        } catch (const std::exception& e) {
            err << e.what() << "\n";
            result = Verdict::fail(kFailPanic, "the test panicked");
        } catch (...) {
            err << "unknown C++ exception\n";
            result = Verdict::fail(kFailPanic, "the test panicked");
        }

        // Always execute after_each hooks for all scopes whose before_each started (inner-to-outer).
        const std::size_t limit = body_ok ? entry.scope_chain.size() : ran_before_scopes;
        for (std::size_t k = limit; k > 0; --k) {
            const Scope& sc = scopes_[entry.scope_chain[k - 1]];
            for (auto hit = sc.after_each.rbegin(); hit != sc.after_each.rend(); ++hit) {
                try {
                    (*hit)();
                } catch (const AssertionFailed& e) {
                    if (!result.has_value() || result->passed()) {
                        result = Verdict::fail(e.failure_id(), e.message());
                    }
                } catch (const std::exception& e) {
                    err << e.what() << "\n";
                    if (!result.has_value() || result->passed()) {
                        result = Verdict::fail(kFailPanic, "the test panicked");
                    }
                } catch (...) {
                    err << "unknown C++ exception\n";
                    if (!result.has_value() || result->passed()) {
                        result = Verdict::fail(kFailPanic, "the test panicked");
                    }
                }
            }
        }

        return result.has_value() ? std::move(*result) : Verdict::pass();
    }

    std::vector<Scope> scopes_;
    std::vector<std::size_t> scope_stack_{0};
    std::vector<Entry> tests_;
};

namespace detail {

inline Runner*& active_runner_slot() noexcept {
    static Runner default_runner;
    static Runner* current = &default_runner;
    return current;
}

}  // namespace detail

class ScopedRunner {
public:
    explicit ScopedRunner(Runner& r) noexcept : prev_(detail::active_runner_slot()) {
        detail::active_runner_slot() = &r;
    }
    ~ScopedRunner() { detail::active_runner_slot() = prev_; }

    ScopedRunner(const ScopedRunner&) = delete;
    ScopedRunner& operator=(const ScopedRunner&) = delete;

private:
    Runner* prev_;
};

inline Runner& active_runner() noexcept {
    return *detail::active_runner_slot();
}

inline void clear_registered_tests() {
    active_runner().clear();
}

template <typename Fn>
inline void describe(std::string_view name, Fn&& fn) {
    active_runner().describe(name, std::forward<Fn>(fn));
}

template <typename Fn>
inline void test(std::string_view name, Fn&& fn) {
    active_runner().add_test(name, std::forward<Fn>(fn));
}

template <typename Fn>
inline void it(std::string_view name, Fn&& fn) {
    active_runner().add_test(name, std::forward<Fn>(fn));
}

inline void skip(std::string_view name, std::string_view reason = {}) {
    active_runner().add_skip(name, reason);
}

inline void test_skip(std::string_view name, std::string_view reason = {}) {
    active_runner().add_skip(name, reason);
}

template <typename Fn>
inline void todo(std::string_view name, std::string_view reason, Fn&& fn) {
    active_runner().add_todo(name, reason, std::forward<Fn>(fn));
}

inline void todo(std::string_view name, std::string_view reason = {}) {
    active_runner().add_todo(name, reason);
}

template <typename Fn>
inline void before_all(Fn&& fn) {
    active_runner().add_before_all(std::forward<Fn>(fn));
}

template <typename Fn>
inline void after_all(Fn&& fn) {
    active_runner().add_after_all(std::forward<Fn>(fn));
}

template <typename Fn>
inline void before_each(Fn&& fn) {
    active_runner().add_before_each(std::forward<Fn>(fn));
}

template <typename Fn>
inline void after_each(Fn&& fn) {
    active_runner().add_after_each(std::forward<Fn>(fn));
}

inline int run_tests(int argc, const char* const* argv, std::ostream& out = std::cout,
                     std::ostream& err = std::cerr) {
    return active_runner().run(argc, argv, out, err);
}

inline int run_tests(std::ostream& out = std::cout, std::ostream& err = std::cerr) {
    const char* argv[] = {"test-bootstrap"};
    return active_runner().run(1, argv, out, err);
}

}  // namespace ca::tf

#endif  // CA_TF_HARNESS_HPP
