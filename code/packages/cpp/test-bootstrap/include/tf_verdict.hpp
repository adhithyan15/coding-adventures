// tf_verdict.hpp -- Pure verdict core and IEEE-754 bit comparison (TF01k).
// ============================================================================
//
// `Verdict` is marked `[[nodiscard]]` (matching Rust `#[must_use]` in TF01
// section 8.3 item 2) so computing a verdict and silently dropping it fails
// compilation under `-Werror` / `/WX`.

#ifndef CA_TF_VERDICT_HPP
#define CA_TF_VERDICT_HPP

#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "tf_types.hpp"

namespace ca::tf {

inline constexpr std::uint64_t kCanonicalNanBits = TF_CANONICAL_NAN_BITS;

inline std::uint64_t double_to_f64_bits(double value) noexcept {
    return tf_double_to_f64_bits(value);
}

inline double f64_bits_to_double(std::uint64_t bits) noexcept {
    return tf_f64_bits_to_double(bits);
}

inline std::uint64_t canonical_f64(std::uint64_t bits) noexcept {
    return tf_canonical_f64(bits);
}

// RAII owner over `tf_verdict_t`.  Copyable and movable; `[[nodiscard]]` guards
// against accidentally discarding a computed verdict.
class [[nodiscard]] Verdict {
public:
    Verdict() noexcept : v_(tf_verdict_pass()) {}
    ~Verdict() { tf_verdict_free(&v_); }

    Verdict(const Verdict& other) {
        if (other.v_.passed != 0) {
            v_ = tf_verdict_pass();
        } else {
            v_ = tf_verdict_fail(other.v_.failure_id != nullptr ? other.v_.failure_id : "",
                                 other.v_.message != nullptr ? other.v_.message : "");
        }
    }

    Verdict(Verdict&& other) noexcept : v_(other.v_) { other.v_ = tf_verdict_pass(); }

    Verdict& operator=(const Verdict& other) {
        if (this != &other) {
            Verdict copy(other);
            swap(copy);
        }
        return *this;
    }

    Verdict& operator=(Verdict&& other) noexcept {
        if (this != &other) {
            tf_verdict_free(&v_);
            v_ = other.v_;
            other.v_ = tf_verdict_pass();
        }
        return *this;
    }

    void swap(Verdict& other) noexcept {
        tf_verdict_t tmp = v_;
        v_ = other.v_;
        other.v_ = tmp;
    }

    static Verdict pass() noexcept { return Verdict(); }

    static Verdict fail(std::string_view failure_id, std::string_view message = {}) {
        std::string fid(failure_id);
        std::string msg(message);
        Verdict out;
        out.v_ = tf_verdict_fail(fid.c_str(), msg.c_str());
        return out;
    }

    static Verdict adopt(tf_verdict_t raw_verdict) noexcept {
        Verdict out;
        out.v_ = raw_verdict;
        return out;
    }

    bool passed() const noexcept { return v_.passed != 0; }
    bool failed() const noexcept { return v_.passed == 0; }

    std::string_view failure_id() const noexcept {
        return v_.failure_id != nullptr ? std::string_view(v_.failure_id) : std::string_view{};
    }

    std::string_view message() const noexcept {
        return v_.message != nullptr ? std::string_view(v_.message) : std::string_view{};
    }

    const tf_verdict_t& raw() const noexcept { return v_; }

    tf_verdict_t release() noexcept {
        tf_verdict_t out = v_;
        v_ = tf_verdict_pass();
        return out;
    }

private:
    tf_verdict_t v_;
};

inline bool values_equal(const Value& a, const Value& b) noexcept {
    return tf_values_equal(a.raw(), b.raw());
}

inline Verdict deep_equal(const Value& actual, const Value& expected) {
    return Verdict::adopt(tf_deep_equal(actual.raw(), expected.raw()));
}

inline Verdict error_is(std::optional<std::string_view> raised, std::string_view expected_id) {
    std::string expected(expected_id);
    if (!raised.has_value()) {
        return Verdict::adopt(tf_error_is(nullptr, expected.c_str()));
    }
    std::string actual(*raised);
    return Verdict::adopt(tf_error_is(actual.c_str(), expected.c_str()));
}

}  // namespace ca::tf

#endif  // CA_TF_VERDICT_HPP
