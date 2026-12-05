// tf_prng.hpp -- Deterministic SplitMix64, FNV-1a 64, shuffle, sub-seeds (TF01k).
// ============================================================================
//
// Thin C++17 binding over `tf_prng.h` (TF01 section 5).

#ifndef CA_TF_PRNG_HPP
#define CA_TF_PRNG_HPP

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

#include "tf_types.hpp"

extern "C" {
#include "tf_prng.h"
}

namespace ca::tf {

class Prng {
public:
    explicit Prng(std::uint64_t seed = 0) noexcept { tf_splitmix64_init(&rng_, seed); }

    std::uint64_t next() noexcept { return tf_splitmix64_next(&rng_); }

    // Unbiased bounded draw on [0, n) enforcing 1 <= n <= 2^32 (TF01 section 8.5).
    std::uint64_t bounded(std::uint64_t n) {
        std::uint64_t out = 0;
        if (tf_splitmix64_bounded_strict(&rng_, n, &out) != 0) {
            throw Error("tf::Prng::bounded requires 1 <= n <= 2^32");
        }
        return out;
    }

    const tf_splitmix64_t* raw() const noexcept { return &rng_; }
    tf_splitmix64_t* raw_mut() noexcept { return &rng_; }

private:
    tf_splitmix64_t rng_{};
};

inline std::uint64_t fnv1a64(const std::uint8_t* data, std::size_t len) noexcept {
    return tf_fnv1a64(data, len);
}

inline std::uint64_t fnv1a64(std::string_view text) noexcept {
    return tf_fnv1a64(text.data(), text.size());
}

inline std::uint64_t fnv1a64(const std::vector<std::uint8_t>& bytes) noexcept {
    return tf_fnv1a64(bytes.data(), bytes.size());
}

inline std::uint64_t sub_seed(std::uint64_t run_seed, std::string_view test_id) {
    std::string id(test_id);
    return tf_sub_seed(run_seed, id.c_str());
}

// Sorts a copy of `ids` by unsigned UTF-8 byte order and shuffles via
// Fisher-Yates using SplitMix64(seed).
inline std::vector<std::string> shuffle_order(std::uint64_t seed, const std::vector<std::string>& ids) {
    if (ids.empty()) {
        return {};
    }
    std::vector<const char*> ptrs;
    ptrs.reserve(ids.size());
    for (const auto& id : ids) {
        ptrs.push_back(id.c_str());
    }
    char** raw_order = nullptr;
    if (tf_shuffle_order(seed, ptrs.data(), ptrs.size(), &raw_order) != 0) {
        throw Error("tf::shuffle_order failed");
    }
    std::vector<std::string> result;
    try {
        result.reserve(ids.size());
        for (std::size_t i = 0; i < ids.size(); ++i) {
            result.emplace_back(raw_order[i]);
        }
    } catch (...) {
        tf_shuffle_free(raw_order, ids.size());
        throw;
    }
    tf_shuffle_free(raw_order, ids.size());
    return result;
}

}  // namespace ca::tf

#endif  // CA_TF_PRNG_HPP
