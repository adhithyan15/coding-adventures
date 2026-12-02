// tf_types.hpp -- C++17 RAII AST, errors, and closed 15-ID vocabulary (TF01k).
// ============================================================================
//
// WHAT THIS IS
// ------------
// Idiomatic C++17 ownership wrappers over `tf_types.h`, `tf_tfv.h`, and
// `tf_verdict.h` from `code/packages/c/test-bootstrap` (spec TF01j).
//
// POLICY WD-901
// -------------
// C++ binds over the authoritative C engine; there is NO second TFV parser,
// canonical encoder, IEEE-754 bit-canonicalizer, or deep-equality implementation
// here.  `Value` owns one `tf_value_t`: copy performs `tf_value_clone`, move
// steals ownership and resets the moved-from value to `Null`, and destruction
// calls `tf_value_free`.
//
// LINK-TIME LAZINESS
// ------------------
// Every function in this header is `inline` with zero static-initialization
// calls into `tf_*` C symbols.  Existing downstream packages (such as
// `cpp/historical-web`) that `#include "test_bootstrap.hpp"` for `ca::pbt` and
// link only `pbt_*.c` / `fuzz_*.c` incur zero link-time dependency on `tf_*.c`
// unless they actually call `ca::tf` / `tf` APIs.

#ifndef CA_TF_TYPES_HPP
#define CA_TF_TYPES_HPP

#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

extern "C" {
#include "tf_tfv.h"
#include "tf_types.h"
#include "tf_verdict.h"
}

namespace ca::tf {

// ---------------------------------------------------------------------------
// Constants & closed 15-ID failure vocabulary (TF01 section 5.3)
// ---------------------------------------------------------------------------

inline constexpr std::size_t kMaxDepth = TF_TFV_MAX_DEPTH;
inline constexpr std::size_t kMaxIntDigits = TF_TFV_MAX_INT_DIGITS;

inline constexpr std::string_view kFailNotDeepEqual = TF_FAIL_NOT_DEEP_EQUAL;
inline constexpr std::string_view kFailNoError = TF_FAIL_NO_ERROR;
inline constexpr std::string_view kFailWrongError = TF_FAIL_WRONG_ERROR;
inline constexpr std::string_view kFailPanic = TF_FAIL_PANIC;
inline constexpr std::string_view kFailCorpusMismatch = TF_FAIL_CORPUS_MISMATCH;
inline constexpr std::string_view kFailCorpusMalformed = TF_FAIL_CORPUS_MALFORMED;

inline constexpr std::string_view kFailPropertyCounterexample = TF_FAIL_PROPERTY_COUNTEREXAMPLE;
inline constexpr std::string_view kFailPropertyExhausted = TF_FAIL_PROPERTY_EXHAUSTED;
inline constexpr std::string_view kFailPropertyTimeout = TF_FAIL_PROPERTY_TIMEOUT;
inline constexpr std::string_view kFailPropertyPanic = TF_FAIL_PROPERTY_PANIC;

inline constexpr std::string_view kFailFuzzCrash = TF_FAIL_FUZZ_CRASH;
inline constexpr std::string_view kFailFuzzTimeout = TF_FAIL_FUZZ_TIMEOUT;
inline constexpr std::string_view kFailFuzzOom = TF_FAIL_FUZZ_OOM;
inline constexpr std::string_view kFailFuzzLeak = TF_FAIL_FUZZ_LEAK;
inline constexpr std::string_view kFailFuzzPanic = TF_FAIL_FUZZ_PANIC;

// Returns true iff `id` contains no embedded NULs and is one of the 15
// registered TF01/VER05/VER06 protocol failure IDs.
inline bool is_registered_failure_id(std::string_view id) noexcept {
    if (id.empty() || id.find('\0') != std::string_view::npos) {
        return false;
    }
    std::string nul_terminated(id);
    return tf_is_registered_failure_id(nul_terminated.c_str());
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

class Error : public std::runtime_error {
public:
    explicit Error(const std::string& what) : std::runtime_error(what) {}
};

class TfvError : public Error {
public:
    explicit TfvError(const std::string& what) : Error(what) {}
};

// ---------------------------------------------------------------------------
// ValueKind & Value (RAII owner over tf_value_t)
// ---------------------------------------------------------------------------

enum class ValueKind {
    Null = TF_VAL_NULL,
    Bool = TF_VAL_BOOL,
    Int = TF_VAL_INT,
    F64 = TF_VAL_F64,
    Bytes = TF_VAL_BYTES,
    Text = TF_VAL_TEXT,
    List = TF_VAL_LIST,
    Map = TF_VAL_MAP
};

namespace detail {
struct CFreeDeleter {
    void operator()(char* p) const noexcept { std::free(p); }
};
using OwnedCStr = std::unique_ptr<char, CFreeDeleter>;
}  // namespace detail

class Value {
public:
    Value() noexcept { tf_value_init_null(&val_); }
    ~Value() { tf_value_free(&val_); }

    Value(const Value& other) {
        tf_value_init_null(&val_);
        if (tf_value_clone(&val_, &other.val_) != 0) {
            throw Error("tf::Value clone failed (out of memory or nesting error)");
        }
    }

    Value(Value&& other) noexcept : val_(other.val_) { tf_value_init_null(&other.val_); }

    Value& operator=(const Value& other) {
        if (this != &other) {
            Value copy(other);
            swap(copy);
        }
        return *this;
    }

    Value& operator=(Value&& other) noexcept {
        if (this != &other) {
            Value moved(std::move(other));
            swap(moved);
        }
        return *this;
    }

    void swap(Value& other) noexcept {
        tf_value_t tmp = val_;
        val_ = other.val_;
        other.val_ = tmp;
    }

    const tf_value_t* raw() const noexcept { return &val_; }
    tf_value_t* raw_mut() noexcept { return &val_; }

    // ---- Factories ---------------------------------------------------------

    static Value null() noexcept { return Value(); }

    static Value boolean(bool b) noexcept {
        Value v;
        tf_value_init_bool(&v.val_, b);
        return v;
    }

    static Value integer(std::int64_t x) {
        Value v;
        if (tf_value_init_int_i64(&v.val_, x) != 0) {
            throw Error("tf::Value::integer allocation failed");
        }
        return v;
    }

    static Value integer_u64(std::uint64_t x) {
        Value v;
        if (tf_value_init_int_u64(&v.val_, x) != 0) {
            throw Error("tf::Value::integer_u64 allocation failed");
        }
        return v;
    }

    static Value integer_dec(std::string_view dec) {
        Value v;
        if (tf_value_init_int_str(&v.val_, dec.data(), dec.size()) != 0) {
            throw Error("tf::Value::integer_dec rejected decimal integer");
        }
        return v;
    }

    static Value f64_bits(std::uint64_t bits) noexcept {
        Value v;
        tf_value_init_f64_bits(&v.val_, bits);
        return v;
    }

    static Value f64(double d) noexcept {
        Value v;
        tf_value_init_f64(&v.val_, d);
        return v;
    }

    static Value bytes(const std::uint8_t* data, std::size_t len) {
        Value v;
        if (tf_value_init_bytes(&v.val_, data, len) != 0) {
            throw Error("tf::Value::bytes allocation or size limit failed");
        }
        return v;
    }

    static Value bytes(const std::vector<std::uint8_t>& data) {
        return bytes(data.data(), data.size());
    }

    static Value text(std::string_view s) {
        Value v;
        if (tf_value_init_text(&v.val_, s.data(), s.size()) != 0) {
            throw Error("tf::Value::text rejected invalid UTF-8 or out-of-memory");
        }
        return v;
    }

    static Value list(std::vector<Value> items) {
        Value v;
        if (tf_value_init_list(&v.val_, items.size()) != 0) {
            throw Error("tf::Value::list allocation failed");
        }
        for (std::size_t i = 0; i < items.size(); ++i) {
            v.val_.as.list.items[i] = items[i].release();
        }
        return v;
    }

    static Value map(std::vector<std::pair<Value, Value>> entries) {
        for (std::size_t i = 0; i < entries.size(); ++i) {
            for (std::size_t j = i + 1; j < entries.size(); ++j) {
                if (tf_values_equal(entries[i].first.raw(), entries[j].first.raw())) {
                    throw Error("tf::Value::map rejected duplicate map key");
                }
            }
        }
        Value v;
        if (tf_value_init_map(&v.val_, entries.size()) != 0) {
            throw Error("tf::Value::map allocation failed");
        }
        for (std::size_t i = 0; i < entries.size(); ++i) {
            v.val_.as.map.entries[i].key = entries[i].first.release();
            v.val_.as.map.entries[i].value = entries[i].second.release();
        }
        return v;
    }

    static Value from_c(const tf_value_t& src) {
        Value v;
        if (tf_value_clone(&v.val_, &src) != 0) {
            throw Error("tf::Value::from_c clone failed");
        }
        return v;
    }

    static Value adopt(tf_value_t& src) noexcept {
        Value v;
        v.val_ = src;
        tf_value_init_null(&src);
        return v;
    }

    tf_value_t release() noexcept {
        tf_value_t out = val_;
        tf_value_init_null(&val_);
        return out;
    }

    // ---- Introspection & Accessors -----------------------------------------

    ValueKind kind() const noexcept { return static_cast<ValueKind>(val_.kind); }

    bool is_null() const noexcept { return val_.kind == TF_VAL_NULL; }
    bool is_bool() const noexcept { return val_.kind == TF_VAL_BOOL; }
    bool is_int() const noexcept { return val_.kind == TF_VAL_INT; }
    bool is_f64() const noexcept { return val_.kind == TF_VAL_F64; }
    bool is_bytes() const noexcept { return val_.kind == TF_VAL_BYTES; }
    bool is_text() const noexcept { return val_.kind == TF_VAL_TEXT; }
    bool is_list() const noexcept { return val_.kind == TF_VAL_LIST; }
    bool is_map() const noexcept { return val_.kind == TF_VAL_MAP; }

    bool as_bool() const {
        require(TF_VAL_BOOL, "bool");
        return val_.as.boolean;
    }

    std::string as_int_dec() const {
        require(TF_VAL_INT, "int");
        return std::string(val_.as.integer.dec, val_.as.integer.len);
    }

    std::uint64_t as_u64() const {
        require(TF_VAL_INT, "int");
        std::uint64_t out = 0;
        if (tf_value_to_u64(&val_, &out) != 0) {
            throw Error("tf::Value integer out of uint64_t range");
        }
        return out;
    }

    std::uint64_t as_f64_bits() const {
        require(TF_VAL_F64, "f64");
        return val_.as.f64_bits;
    }

    double as_f64() const {
        require(TF_VAL_F64, "f64");
        return tf_f64_bits_to_double(val_.as.f64_bits);
    }

    std::vector<std::uint8_t> as_bytes() const {
        require(TF_VAL_BYTES, "bytes");
        if (val_.as.bytes.len == 0) {
            return {};
        }
        return std::vector<std::uint8_t>(val_.as.bytes.data, val_.as.bytes.data + val_.as.bytes.len);
    }

    std::string as_text() const {
        require(TF_VAL_TEXT, "text");
        return std::string(val_.as.text.data, val_.as.text.len);
    }

    std::size_t size() const {
        switch (val_.kind) {
            case TF_VAL_BYTES:
                return val_.as.bytes.len;
            case TF_VAL_TEXT:
                return val_.as.text.len;
            case TF_VAL_LIST:
                return val_.as.list.len;
            case TF_VAL_MAP:
                return val_.as.map.len;
            default:
                throw Error("tf::Value::size requires bytes, text, list, or map");
        }
    }

    Value at(std::size_t idx) const {
        require(TF_VAL_LIST, "list");
        if (idx >= val_.as.list.len) {
            throw Error("tf::Value::at index out of bounds");
        }
        return from_c(val_.as.list.items[idx]);
    }

    std::vector<Value> items() const {
        require(TF_VAL_LIST, "list");
        std::vector<Value> out;
        out.reserve(val_.as.list.len);
        for (std::size_t i = 0; i < val_.as.list.len; ++i) {
            out.push_back(from_c(val_.as.list.items[i]));
        }
        return out;
    }

    std::vector<std::pair<Value, Value>> map_entries() const {
        require(TF_VAL_MAP, "map");
        std::vector<std::pair<Value, Value>> out;
        out.reserve(val_.as.map.len);
        for (std::size_t i = 0; i < val_.as.map.len; ++i) {
            out.emplace_back(from_c(val_.as.map.entries[i].key), from_c(val_.as.map.entries[i].value));
        }
        return out;
    }

    std::optional<Value> get(const Value& key) const {
        require(TF_VAL_MAP, "map");
        for (std::size_t i = 0; i < val_.as.map.len; ++i) {
            if (tf_values_equal(&val_.as.map.entries[i].key, key.raw())) {
                return from_c(val_.as.map.entries[i].value);
            }
        }
        return std::nullopt;
    }

    std::string encode() const {
        std::size_t len = 0;
        detail::OwnedCStr raw_str(tf_tfv_encode_value(&val_, &len));
        if (!raw_str) {
            throw Error("tf::Value::encode failed");
        }
        return std::string(raw_str.get(), len);
    }

    friend bool operator==(const Value& a, const Value& b) noexcept {
        return tf_values_equal(a.raw(), b.raw());
    }
    friend bool operator!=(const Value& a, const Value& b) noexcept {
        return !tf_values_equal(a.raw(), b.raw());
    }

private:
    void require(tf_value_kind_t k, const char* what) const {
        if (val_.kind != k) {
            throw Error(std::string("tf::Value is not a ") + what);
        }
    }

    tf_value_t val_{};
};

}  // namespace ca::tf

namespace tf = ca::tf;

#endif  // CA_TF_TYPES_HPP
