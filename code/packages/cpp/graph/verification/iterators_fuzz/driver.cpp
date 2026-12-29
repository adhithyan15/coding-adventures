// Replayable byte driver for the existing iterator fuzz target.
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <vector>

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t*, std::size_t);

static std::uint32_t next(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

int main() {
    constexpr std::uint32_t seed = 0xC0FFEE42u;
    std::uint32_t state = seed;
    for (std::size_t index = 0; index < 20000u; ++index) {
        const std::size_t length = 1u + next(state) % 128u;
        std::vector<std::uint8_t> bytes(length);
        for (std::uint8_t& byte : bytes) {
            byte = static_cast<std::uint8_t>(next(state) >> 24);
        }
        if (LLVMFuzzerTestOneInput(bytes.data(), bytes.size()) != 0) {
            std::fprintf(stderr, "iterator replay failed seed=0x%08x index=%zu\n",
                         seed, index);
            return 1;
        }
    }
    std::printf("20000 iterator byte inputs passed; seed=0x%08x\n", seed);
    return 0;
}
