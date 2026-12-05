/*
 * tf_prng.h -- Deterministic SplitMix64, FNV-1a 64, shuffle, and sub-seeds (TF01 §5).
 */
#ifndef TF_PRNG_H
#define TF_PRNG_H

#include <stddef.h>
#include <stdint.h>

typedef struct tf_splitmix64 {
    uint64_t state;
} tf_splitmix64_t;

void tf_splitmix64_init(tf_splitmix64_t *rng, uint64_t seed);
uint64_t tf_splitmix64_next(tf_splitmix64_t *rng);

/*
 * Unbiased bounded draw on [0, n) enforcing 1 <= n <= 2^32 (TF01 §8.5).
 * Returns 0 on success, -1 if n == 0 or n > 0x100000000 or out == NULL.
 */
int tf_splitmix64_bounded_strict(tf_splitmix64_t *rng, uint64_t n, uint64_t *out);

/* FNV-1a 64-bit hash over raw bytes. */
uint64_t tf_fnv1a64(const void *data, size_t len);

/* Sub-seed derivation: SplitMix64(run_seed XOR fnv1a64(utf8(test_id))).next(). */
uint64_t tf_sub_seed(uint64_t run_seed, const char *test_id);

/*
 * Sort a copy of `ids[0..count)` lexicographically by unsigned UTF-8 bytes and
 * shuffle via Fisher-Yates using SplitMix64(seed).
 * On success returns 0 and sets `*out_order` (caller frees with `tf_shuffle_free`).
 * Returns -1 on OOM or invalid arguments.
 */
int tf_shuffle_order(uint64_t seed, const char *const *ids, size_t count, char ***out_order);
void tf_shuffle_free(char **order, size_t count);

#endif /* TF_PRNG_H */
