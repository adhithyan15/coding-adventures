// tf_assert.hpp -- Level 1 Expect DSL & assertions built on TF01 core (TF01k).
// ============================================================================
//
// Provides the ergonomic `expect(actual)` matcher chain with `.not_()` negation,
// `fail(msg)`, `expect_deep_equal`, `expect_error_is`, and `AssertionCapture`.
//
// Failure reporting:
// - If an `AssertionCapture` scope is active, failures increment its counter
//   and record `last_failure_id` / `last_message` without throwing.
// - Otherwise, failures throw `ca::tf::AssertionFailed`, which `Suite` and
//   `Runner` catch cleanly at the C++ exception boundary and serialize as
//   TAP v14 diagnostics.

#ifndef CA_TF_ASSERT_HPP
#define CA_TF_ASSERT_HPP

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <iterator>
#include <memory>
#include <optional>
#include <ostream>
#include <regex>
#include <sstream>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>

#include "tf_harness.hpp"
#include "tf_types.hpp"
#include "tf_verdict.hpp"

namespace ca::tf {

// ---------------------------------------------------------------------------
// AssertionCapture (for testing failing expectations without aborting)
// ---------------------------------------------------------------------------

class AssertionCapture;

namespace detail {

inline AssertionCapture*& active_capture_slot() noexcept {
    thread_local AssertionCapture* cap = nullptr;
    return cap;
}

}  // namespace detail

class AssertionCapture {
public:
    AssertionCapture() noexcept : prev_(detail::active_capture_slot()) {
        detail::active_capture_slot() = this;
    }
    ~AssertionCapture() { detail::active_capture_slot() = prev_; }

    AssertionCapture(const AssertionCapture&) = delete;
    AssertionCapture& operator=(const AssertionCapture&) = delete;

    void record(std::string fid, std::string msg) {
        ++failures_;
        last_failure_id_ = std::move(fid);
        last_message_ = std::move(msg);
    }

    void reset() noexcept {
        failures_ = 0;
        last_failure_id_.clear();
        last_message_.clear();
    }

    std::size_t failures() const noexcept { return failures_; }
    const std::string& last_failure_id() const noexcept { return last_failure_id_; }
    const std::string& last_message() const noexcept { return last_message_; }

private:
    AssertionCapture* prev_;
    std::size_t failures_ = 0;
    std::string last_failure_id_;
    std::string last_message_;
};

inline void fail(std::string_view message = "explicit failure",
                 std::string_view failure_id = kFailNotDeepEqual) {
    if (auto* cap = detail::active_capture_slot()) {
        cap->record(std::string(failure_id), std::string(message));
        return;
    }
    throw AssertionFailed(std::string(failure_id), std::string(message));
}

namespace detail {

template <typename T, typename = void>
struct is_ostreamable : std::false_type {};

template <typename T>
struct is_ostreamable<T, std::void_t<decltype(std::declval<std::ostream&>() << std::declval<const T&>())>>
    : std::true_type {};

template <typename T>
inline constexpr bool is_string_like_v =
    std::is_same_v<std::decay_t<T>, std::string> ||
    std::is_same_v<std::decay_t<T>, std::string_view> ||
    std::is_same_v<std::decay_t<T>, const char*> ||
    std::is_same_v<std::decay_t<T>, char*>;

template <typename T>
struct is_optional_t : std::false_type {};
template <typename U>
struct is_optional_t<std::optional<U>> : std::true_type {};

template <typename T>
struct is_smart_ptr_t : std::false_type {};
template <typename U, typename D>
struct is_smart_ptr_t<std::unique_ptr<U, D>> : std::true_type {};
template <typename U>
struct is_smart_ptr_t<std::shared_ptr<U>> : std::true_type {};

template <typename T>
struct is_pair_t : std::false_type {};
template <typename A, typename B>
struct is_pair_t<std::pair<A, B>> : std::true_type {};

template <typename T, typename = void>
struct is_iterable_container : std::false_type {};

template <typename T>
struct is_iterable_container<
    T,
    std::void_t<decltype(std::begin(std::declval<const T&>())),
                 decltype(std::end(std::declval<const T&>())),
                 decltype(std::declval<const T&>().size())>>
    : std::bool_constant<!is_string_like_v<T> && !std::is_same_v<std::decay_t<T>, Value>> {};

template <typename T, typename = void>
struct has_key_lookup : std::false_type {};

template <typename T>
struct has_key_lookup<T, std::void_t<typename T::key_type,
                                     decltype(std::declval<const T&>().find(std::declval<const typename T::key_type&>()))>>
    : std::true_type {};

inline std::optional<std::string_view> as_string_view_opt(std::string_view s) noexcept { return s; }
inline std::optional<std::string_view> as_string_view_opt(const std::string& s) noexcept { return std::string_view(s); }
inline std::optional<std::string_view> as_string_view_opt(const char* s) noexcept {
    if (s == nullptr) {
        return std::nullopt;
    }
    return std::string_view(s);
}
inline std::optional<std::string_view> as_string_view_opt(char* s) noexcept {
    if (s == nullptr) {
        return std::nullopt;
    }
    return std::string_view(s);
}

template <typename T>
inline std::string format_any(const T& v) {
    using D = std::decay_t<T>;
    if constexpr (std::is_same_v<D, Value>) {
        return v.encode();
    } else if constexpr (std::is_same_v<D, bool>) {
        return v ? "true" : "false";
    } else if constexpr (std::is_same_v<D, std::nullptr_t>) {
        return "null";
    } else if constexpr (std::is_array_v<T> && std::is_same_v<std::remove_cv_t<std::remove_extent_t<T>>, char>) {
        return std::string("\"") + v + "\"";
    } else if constexpr (std::is_same_v<D, const char*> || std::is_same_v<D, char*>) {
        const char* p = v;
        return p == nullptr ? std::string("null") : (std::string("\"") + p + "\"");
    } else if constexpr (std::is_same_v<D, std::string> || std::is_same_v<D, std::string_view>) {
        return std::string("\"") + std::string(v) + "\"";
    } else if constexpr (is_ostreamable<D>::value) {
        std::ostringstream oss;
        oss << v;
        return oss.str();
    } else {
        return "<value>";
    }
}

template <typename A, typename B>
inline bool integral_eq(A a, B b) noexcept {
    if constexpr (std::is_signed_v<A> == std::is_signed_v<B>) {
        return a == b;
    } else if constexpr (std::is_signed_v<A>) {
        return a >= 0 && static_cast<std::make_unsigned_t<A>>(a) == b;
    } else {
        return b >= 0 && a == static_cast<std::make_unsigned_t<B>>(b);
    }
}

template <typename A, typename B>
inline bool integral_lt(A a, B b) noexcept {
    if constexpr (std::is_signed_v<A> == std::is_signed_v<B>) {
        return a < b;
    } else if constexpr (std::is_signed_v<A>) {
        return a < 0 || static_cast<std::make_unsigned_t<A>>(a) < b;
    } else {
        return b >= 0 && a < static_cast<std::make_unsigned_t<B>>(b);
    }
}

template <typename A, typename B>
inline bool same_value_eq(const A& a, const B& b) {
    using DA = std::decay_t<A>;
    using DB = std::decay_t<B>;
    if constexpr (std::is_same_v<DA, Value> && std::is_same_v<DB, Value>) {
        return values_equal(a, b);
    } else if constexpr (std::is_same_v<DA, std::nullptr_t> && std::is_same_v<DB, std::nullptr_t>) {
        return true;
    } else if constexpr (std::is_pointer_v<DA> && std::is_same_v<DB, std::nullptr_t>) {
        return a == nullptr;
    } else if constexpr (std::is_same_v<DA, std::nullptr_t> && std::is_pointer_v<DB>) {
        return b == nullptr;
    } else if constexpr (is_string_like_v<DA> && is_string_like_v<DB>) {
        return as_string_view_opt(a) == as_string_view_opt(b);
    } else if constexpr (std::is_floating_point_v<DA> && std::is_floating_point_v<DB>) {
        return canonical_f64(double_to_f64_bits(static_cast<double>(a))) ==
               canonical_f64(double_to_f64_bits(static_cast<double>(b)));
    } else if constexpr (std::is_same_v<DA, bool> || std::is_same_v<DB, bool>) {
        if constexpr (std::is_same_v<DA, bool> && std::is_same_v<DB, bool>) {
            return a == b;
        } else {
            return false;
        }
    } else if constexpr (std::is_integral_v<DA> && std::is_integral_v<DB>) {
        return integral_eq(a, b);
    } else if constexpr (std::is_arithmetic_v<DA> && std::is_arithmetic_v<DB>) {
        return static_cast<double>(a) == static_cast<double>(b);
    } else {
        return a == b;
    }
}

template <typename A, typename B>
inline bool deep_eq_any(const A& a, const B& b) {
    using DA = std::decay_t<A>;
    using DB = std::decay_t<B>;
    if constexpr (is_optional_t<DA>::value && is_optional_t<DB>::value) {
        if (a.has_value() != b.has_value()) {
            return false;
        }
        return !a.has_value() || deep_eq_any(*a, *b);
    } else if constexpr (is_pair_t<DA>::value && is_pair_t<DB>::value) {
        return deep_eq_any(a.first, b.first) && deep_eq_any(a.second, b.second);
    } else if constexpr (is_iterable_container<DA>::value && is_iterable_container<DB>::value) {
        if (a.size() != b.size()) {
            return false;
        }
        auto it_a = std::begin(a);
        auto it_b = std::begin(b);
        const auto end_a = std::end(a);
        for (; it_a != end_a; ++it_a, ++it_b) {
            if (!deep_eq_any(*it_a, *it_b)) {
                return false;
            }
        }
        return true;
    } else {
        return same_value_eq(a, b);
    }
}

template <typename A, typename B>
inline bool cmp_lt_any(const A& a, const B& b) {
    using DA = std::decay_t<A>;
    using DB = std::decay_t<B>;
    if constexpr (is_string_like_v<DA> && is_string_like_v<DB>) {
        const auto sa = as_string_view_opt(a);
        const auto sb = as_string_view_opt(b);
        return sa.has_value() && sb.has_value() && (*sa < *sb);
    } else if constexpr (std::is_integral_v<DA> && std::is_integral_v<DB> &&
                         !std::is_same_v<DA, bool> && !std::is_same_v<DB, bool>) {
        return integral_lt(a, b);
    } else if constexpr (std::is_arithmetic_v<DA> && std::is_arithmetic_v<DB>) {
        const double da = static_cast<double>(a);
        const double db = static_cast<double>(b);
        return !std::isnan(da) && !std::isnan(db) && da < db;
    } else {
        return a < b;
    }
}

template <typename A, typename B>
inline bool cmp_le_any(const A& a, const B& b) {
    using DA = std::decay_t<A>;
    using DB = std::decay_t<B>;
    if constexpr (std::is_arithmetic_v<DA> && std::is_arithmetic_v<DB>) {
        const double da = static_cast<double>(a);
        const double db = static_cast<double>(b);
        if (std::isnan(da) || std::isnan(db)) {
            return false;
        }
    }
    return cmp_lt_any(a, b) || same_value_eq(a, b);
}

}  // namespace detail

template <typename T>
class Expectation {
public:
    explicit Expectation(T actual, bool negated = false)
        : actual_(std::move(actual)), negated_(negated) {}

    Expectation not_() const& { return Expectation(actual_, !negated_); }
    Expectation not_() && { return Expectation(std::move(actual_), !negated_); }

    template <typename E>
    void to_be(const E& expected) const {
        const bool pass = detail::same_value_eq(actual_, expected);
        check(pass, "expected " + detail::format_any(actual_) + " to be " + detail::format_any(expected));
    }

    template <typename E>
    void to_equal(const E& expected) const {
        const bool pass = detail::deep_eq_any(actual_, expected);
        check(pass, "expected " + detail::format_any(actual_) + " to equal " + detail::format_any(expected));
    }

    void to_be_truthy() const {
        bool pass = false;
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, Value>) {
            if (actual_.is_null()) {
                pass = false;
            } else if (actual_.is_bool()) {
                pass = actual_.as_bool();
            } else if (actual_.is_int()) {
                pass = actual_.as_int_dec() != "0";
            } else if (actual_.is_f64()) {
                const double d = actual_.as_f64();
                pass = (d != 0.0) && !std::isnan(d);
            } else {
                pass = actual_.size() > 0;
            }
        } else if constexpr (std::is_same_v<D, std::string> || std::is_same_v<D, std::string_view>) {
            pass = !actual_.empty();
        } else if constexpr (std::is_same_v<D, const char*> || std::is_same_v<D, char*>) {
            pass = (actual_ != nullptr) && (actual_[0] != '\0');
        } else if constexpr (std::is_floating_point_v<D>) {
            pass = (actual_ != static_cast<D>(0)) && !std::isnan(actual_);
        } else {
            pass = static_cast<bool>(actual_);
        }
        check(pass, "expected " + detail::format_any(actual_) + " to be truthy");
    }

    void to_be_falsy() const {
        bool truthy = false;
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, Value>) {
            if (actual_.is_null()) {
                truthy = false;
            } else if (actual_.is_bool()) {
                truthy = actual_.as_bool();
            } else if (actual_.is_int()) {
                truthy = actual_.as_int_dec() != "0";
            } else if (actual_.is_f64()) {
                const double d = actual_.as_f64();
                truthy = (d != 0.0) && !std::isnan(d);
            } else {
                truthy = actual_.size() > 0;
            }
        } else if constexpr (std::is_same_v<D, std::string> || std::is_same_v<D, std::string_view>) {
            truthy = !actual_.empty();
        } else if constexpr (std::is_same_v<D, const char*> || std::is_same_v<D, char*>) {
            truthy = (actual_ != nullptr) && (actual_[0] != '\0');
        } else if constexpr (std::is_floating_point_v<D>) {
            truthy = (actual_ != static_cast<D>(0)) && !std::isnan(actual_);
        } else {
            truthy = static_cast<bool>(actual_);
        }
        check(!truthy, "expected " + detail::format_any(actual_) + " to be falsy");
    }

    void to_be_null() const {
        check(is_null_impl(), "expected " + detail::format_any(actual_) + " to be null");
    }

    void to_be_defined() const {
        check(!is_null_impl(), "expected value to be defined");
    }

    void to_be_nan() const {
        bool pass = false;
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, Value>) {
            pass = actual_.is_f64() && std::isnan(actual_.as_f64());
        } else if constexpr (std::is_floating_point_v<D>) {
            pass = std::isnan(actual_);
        }
        check(pass, "expected " + detail::format_any(actual_) + " to be NaN");
    }

    template <typename E>
    void to_be_greater_than(const E& expected) const {
        const bool pass = detail::cmp_lt_any(expected, actual_);
        check(pass, "expected " + detail::format_any(actual_) + " > " + detail::format_any(expected));
    }

    template <typename E>
    void to_be_greater_than_or_equal(const E& expected) const {
        const bool pass = detail::cmp_le_any(expected, actual_);
        check(pass, "expected " + detail::format_any(actual_) + " >= " + detail::format_any(expected));
    }

    template <typename E>
    void to_be_less_than(const E& expected) const {
        const bool pass = detail::cmp_lt_any(actual_, expected);
        check(pass, "expected " + detail::format_any(actual_) + " < " + detail::format_any(expected));
    }

    template <typename E>
    void to_be_less_than_or_equal(const E& expected) const {
        const bool pass = detail::cmp_le_any(actual_, expected);
        check(pass, "expected " + detail::format_any(actual_) + " <= " + detail::format_any(expected));
    }

    void to_be_close_to(double expected, int precision = 2) const {
        const double actual_d = static_cast<double>(actual_);
        bool pass = false;
        if (!std::isnan(actual_d) && !std::isnan(expected)) {
            if (actual_d == expected) {
                pass = true;
            } else {
                double tol = 0.5;
                if (precision > 0) {
                    const int lim = precision > 308 ? 308 : precision;
                    for (int i = 0; i < lim; ++i) {
                        tol *= 0.1;
                    }
                } else if (precision < 0) {
                    const int lim = precision < -308 ? -308 : precision;
                    for (int i = 0; i > lim; --i) {
                        tol *= 10.0;
                    }
                }
                const double diff = actual_d > expected ? (actual_d - expected) : (expected - actual_d);
                pass = diff < tol;
            }
        }
        std::ostringstream oss;
        oss << "expected " << actual_d << " to be close to " << expected << " (precision " << precision << ")";
        check(pass, oss.str());
    }

    template <typename Item>
    void to_contain(const Item& item) const {
        bool pass = false;
        using D = std::decay_t<T>;
        if constexpr (detail::is_string_like_v<D>) {
            const auto hay = detail::as_string_view_opt(actual_);
            const auto needle = detail::as_string_view_opt(item);
            if (hay.has_value() && needle.has_value()) {
                pass = hay->find(*needle) != std::string_view::npos;
            }
        } else if constexpr (std::is_same_v<D, Value>) {
            if (actual_.is_list()) {
                if constexpr (std::is_same_v<std::decay_t<Item>, Value>) {
                    const std::size_t n = actual_.size();
                    for (std::size_t i = 0; i < n; ++i) {
                        if (values_equal(actual_.at(i), item)) {
                            pass = true;
                            break;
                        }
                    }
                }
            } else if (actual_.is_text()) {
                if constexpr (detail::is_string_like_v<Item>) {
                    const auto needle = detail::as_string_view_opt(item);
                    if (needle.has_value()) {
                        pass = actual_.as_text().find(*needle) != std::string::npos;
                    }
                } else if constexpr (std::is_same_v<std::decay_t<Item>, Value>) {
                    if (item.is_text()) {
                        pass = actual_.as_text().find(item.as_text()) != std::string::npos;
                    }
                }
            }
        } else if constexpr (detail::has_key_lookup<D>::value) {
            pass = (actual_.find(item) != actual_.end());
        } else {
            for (const auto& elem : actual_) {
                if (detail::deep_eq_any(elem, item)) {
                    pass = true;
                    break;
                }
            }
        }
        check(pass, "expected " + detail::format_any(actual_) + " to contain " + detail::format_any(item));
    }

    void to_have_length(std::size_t expected_len) const {
        std::size_t actual_len = 0;
        bool valid_target = true;
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, const char*> || std::is_same_v<D, char*>) {
            if (actual_ == nullptr) {
                valid_target = false;
            } else {
                actual_len = std::strlen(actual_);
            }
        } else {
            actual_len = actual_.size();
        }
        std::ostringstream oss;
        oss << "expected length " << actual_len << " to equal " << expected_len;
        check(valid_target && actual_len == expected_len, oss.str());
    }

    void to_match(std::string_view pattern) const {
        std::string text;
        bool has_text = false;
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, Value>) {
            if (actual_.is_text()) {
                text = actual_.as_text();
                has_text = true;
            }
        } else if constexpr (detail::is_string_like_v<D>) {
            const auto sv = detail::as_string_view_opt(actual_);
            if (sv.has_value()) {
                text = std::string(*sv);
                has_text = true;
            }
        }
        bool pass = false;
        if (has_text) {
            try {
                const std::regex re(pattern.data(), pattern.size());
                pass = std::regex_search(text, re);
            } catch (const std::regex_error&) {
                pass = false;
            }
        }
        check(pass, "expected " + detail::format_any(actual_) + " to match /" + std::string(pattern) + "/");
    }

    void to_throw() const {
        bool threw = false;
        try {
            actual_();
        } catch (...) {
            threw = true;
        }
        check(threw, "expected callable to throw an exception");
    }

    template <typename Ex>
    void to_throw() const {
        bool threw_expected = false;
        try {
            actual_();
        } catch (const Ex&) {
            threw_expected = true;
        } catch (...) {
            threw_expected = false;
        }
        check(threw_expected, "expected callable to throw requested exception type");
    }

    void to_throw(std::string_view expected_substr) const {
        bool matched = false;
        std::string seen;
        try {
            actual_();
        } catch (const std::exception& e) {
            seen = e.what();
            matched = seen.find(expected_substr) != std::string::npos;
        } catch (...) {
            seen = "<non-std::exception>";
            matched = false;
        }
        check(matched, "expected callable to throw exception containing \"" + std::string(expected_substr) +
                           "\", got \"" + seen + "\"");
    }

private:
    bool is_null_impl() const noexcept {
        using D = std::decay_t<T>;
        if constexpr (std::is_same_v<D, std::nullptr_t>) {
            return true;
        } else if constexpr (std::is_pointer_v<D> || detail::is_smart_ptr_t<D>::value) {
            return actual_ == nullptr;
        } else if constexpr (detail::is_optional_t<D>::value) {
            return !actual_.has_value();
        } else if constexpr (std::is_same_v<D, Value>) {
            return actual_.is_null();
        } else {
            return false;
        }
    }

    void check(bool raw_pass, std::string msg) const {
        const bool ok = negated_ ? !raw_pass : raw_pass;
        if (!ok) {
            if (negated_) {
                msg = "not " + msg;
            }
            fail(msg, kFailNotDeepEqual);
        }
    }

    T actual_;
    bool negated_;
};

template <typename T>
inline Expectation<std::decay_t<T>> expect(T&& actual) {
    return Expectation<std::decay_t<T>>(std::forward<T>(actual), false);
}

inline void expect_deep_equal(const Value& actual, const Value& expected) {
    const Verdict v = deep_equal(actual, expected);
    if (v.failed()) {
        fail(v.message(), v.failure_id());
    }
}

inline void expect_error_is(std::optional<std::string_view> raised, std::string_view expected_id) {
    const Verdict v = error_is(raised, expected_id);
    if (v.failed()) {
        fail(v.message(), v.failure_id());
    }
}

}  // namespace ca::tf

#endif  // CA_TF_ASSERT_HPP
