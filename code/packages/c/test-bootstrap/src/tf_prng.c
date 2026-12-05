/*
 * tf_prng.c -- SplitMix64, strict bounded draws, FNV-1a 64, sub-seeds, and shuffle (TF01 §5).
 */
#include "tf_prng.h"
#include "tf_internal.h"

#include <stdlib.h>
#include <string.h>

void tf_splitmix64_init(tf_splitmix64_t *rng, uint64_t seed)
{
    rng->state = seed;
}

uint64_t tf_splitmix64_next(tf_splitmix64_t *rng)
{
    uint64_t z;
    rng->state += UINT64_C(0x9e3779b97f4a7c15);
    z = rng->state;
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}

int tf_splitmix64_bounded_strict(tf_splitmix64_t *rng, uint64_t n, uint64_t *out)
{
    uint64_t threshold;
    if (rng == NULL || out == NULL || n == 0 || n > UINT64_C(0x100000000)) {
        return -1;
    }
    threshold = (UINT64_C(0) - n) % n;
    for (;;) {
        uint64_t x = tf_splitmix64_next(rng);
        if (x >= threshold) {
            *out = x % n;
            return 0;
        }
    }
}

uint64_t tf_fnv1a64(const void *data, size_t len)
{
    const unsigned char *p = (const unsigned char *)data;
    uint64_t h = UINT64_C(0xcbf29ce484222325);
    size_t i;
    for (i = 0; i < len; i++) {
        h ^= (uint64_t)p[i];
        h *= UINT64_C(0x100000001b3);
    }
    return h;
}

uint64_t tf_sub_seed(uint64_t run_seed, const char *test_id)
{
    tf_splitmix64_t rng;
    size_t len = test_id != NULL ? strlen(test_id) : 0;
    tf_splitmix64_init(&rng, run_seed ^ tf_fnv1a64(test_id, len));
    return tf_splitmix64_next(&rng);
}

static int cmp_utf8_bytes(const void *a, const void *b)
{
    const unsigned char *sa = *(const unsigned char *const *)a;
    const unsigned char *sb = *(const unsigned char *const *)b;
    for (;;) {
        unsigned char ca = *sa++;
        unsigned char cb = *sb++;
        if (ca != cb) {
            return ca < cb ? -1 : 1;
        }
        if (ca == '\0') {
            return 0;
        }
    }
}

int tf_shuffle_order(uint64_t seed, const char *const *ids, size_t count, char ***out_order)
{
    char **order;
    size_t i;
    tf_splitmix64_t rng;

    if (out_order == NULL) {
        return -1;
    }
    *out_order = NULL;
    if (count == 0) {
        return 0;
    }
    if (ids == NULL) {
        return -1;
    }

    order = (char **)tf_calloc(count, sizeof *order);
    if (order == NULL) {
        return -1;
    }
    for (i = 0; i < count; i++) {
        if (ids[i] == NULL) {
            tf_shuffle_free(order, i);
            return -1;
        }
        order[i] = tf_strdup_n(ids[i], strlen(ids[i]));
        if (order[i] == NULL) {
            tf_shuffle_free(order, i);
            return -1;
        }
    }

    qsort(order, count, sizeof *order, cmp_utf8_bytes);

    tf_splitmix64_init(&rng, seed);
    for (i = count - 1; i > 0; i--) {
        uint64_t j = 0;
        char *tmp;
        if (tf_splitmix64_bounded_strict(&rng, (uint64_t)i + 1u, &j) != 0) {
            tf_shuffle_free(order, count);
            return -1;
        }
        tmp = order[i];
        order[i] = order[(size_t)j];
        order[(size_t)j] = tmp;
    }

    *out_order = order;
    return 0;
}

void tf_shuffle_free(char **order, size_t count)
{
    size_t i;
    if (order == NULL) {
        return;
    }
    for (i = 0; i < count; i++) {
        tf_free(order[i]);
    }
    tf_free(order);
}
