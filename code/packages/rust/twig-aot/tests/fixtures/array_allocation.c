#include "array_layout.h"

#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern int64_t __twig_alloc_array(int64_t count, int64_t width);
extern int64_t __twig_alloc_ref_array(int64_t count);
extern int64_t __twig_load_field(int64_t base, int64_t index);
extern void __twig_store_field(int64_t base, int64_t index, int64_t value);

static int refuse_allocation;
static int forbid_allocation;
static int64_t requested_bytes;
static uint16_t requested_kind;
static int64_t field_status;
static const int64_t field_handle = 37;

int64_t __gc_register_kind(const int64_t *slots, int64_t count) {
    assert(!forbid_allocation && slots == NULL && count == 0);
    return 1;
}

int64_t __gc_register_ref_array_kind(const int64_t *slots, int64_t count, int64_t tail) {
    assert(!forbid_allocation && slots == NULL && count == 0 && tail == 8);
    return 2;
}

int64_t __gc_alloc_kind(int64_t bytes, uint16_t kind) {
    assert(!forbid_allocation);
    requested_bytes = bytes;
    requested_kind = kind;
    if (refuse_allocation) {
        fputs(" allocate", stdout);
        return 0;
    }
    return (int64_t)(intptr_t)calloc(1, (size_t)bytes);
}

/* Byte-buffer helpers are outside this contract. */
int64_t __gc_alloc_byte_buffer(int64_t len) {
    (void)len;
    abort();
}
int64_t __gc_load_byte(int64_t base, int64_t index) {
    (void)base; (void)index;
    abort();
}
int64_t __gc_store_byte(int64_t base, int64_t index, int64_t value) {
    (void)base; (void)index; (void)value;
    abort();
}
int64_t __gc_load_field(int64_t base, int64_t index, int64_t *value) {
    assert(base == field_handle && index == 1);
    if (field_status == 0) *value = -8;
    return field_status;
}
int64_t __gc_store_field(int64_t base, int64_t index, int64_t value) {
    assert(base == field_handle && index == 1 && value == -8);
    return field_status;
}

static void check_size(int64_t count, int64_t width) {
    const __int128 exact = 8 + (__int128)count * width;
    const int64_t expected = count >= 0 && exact <= PTRDIFF_MAX ? (int64_t)exact : 0;
    assert(twig_array_payload_bytes(count, width) == expected);
}

static void verify_size(void) {
    uint64_t random = UINT64_C(0x75a17001);
    for (int64_t width = 1; width <= 8; width *= 2) {
        const int64_t max_count = (PTRDIFF_MAX - 8) / width;
        for (int64_t count = -256; count <= 256; ++count) check_size(count, width);
        for (int64_t delta = -4; delta <= 4; ++delta) check_size(max_count + delta, width);
        check_size(INT64_MIN, width);
        check_size(INT64_MAX, width);
        for (int i = 0; i < 25000; ++i) {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            const int64_t count = (int64_t)(random >> 1);
            check_size((random & 1) ? count : -count, width);
        }
    }
}

static void verify_block(int64_t base, int64_t count, int64_t width, uint16_t kind) {
    int64_t *words = (int64_t *)(intptr_t)base;
    assert(words && words[0] == count);
    assert(requested_bytes == 8 + count * width && requested_kind == kind);
    for (int64_t i = 8; i < requested_bytes; ++i) {
        assert(((unsigned char *)words)[i] == 0);
    }
}

int main(int argc, char **argv) {
    if (argc == 1) {
        verify_size();
        const int64_t empty = __twig_alloc_array(0, 1);
        verify_block(empty, 0, 1, 1);
        const int64_t empty_ref = __twig_alloc_ref_array(0);
        verify_block(empty_ref, 0, 8, 2);
        assert(empty != empty_ref);
        free((void *)(intptr_t)empty);
        free((void *)(intptr_t)empty_ref);
        for (int64_t width = 1; width <= 8; width *= 2) {
            const int64_t scalar = __twig_alloc_array(5, width);
            verify_block(scalar, 5, width, 1);
            free((void *)(intptr_t)scalar);
        }
        const int64_t refs = __twig_alloc_ref_array(3);
        verify_block(refs, 3, 8, 2);
        free((void *)(intptr_t)refs);
        return 0;
    }

    const char *mode = argv[1];
    if (strncmp(mode, "field-", 6) == 0) {
        // Inject a status from the collector. Only the substitute above
        // interprets the fixture's handle.
        if (strstr(mode, "-null")) field_status = -2;
        if (strstr(mode, "-type")) field_status = -8;
        if (strstr(mode, "-bounds")) field_status = -1;
        fputs("before", stdout);
        if (strncmp(mode, "field-load-", 11) == 0) {
            assert(__twig_load_field(field_handle, 1) == -8);
        } else {
            assert(strncmp(mode, "field-store-", 12) == 0);
            __twig_store_field(field_handle, 1, -8);
        }
        return 0;
    }

    const int refs = strstr(mode, "-ref") != NULL;
    fputs("before", stdout);
    forbid_allocation = 1;
    int64_t count = INT64_MAX;
    if (strncmp(mode, "negative", 8) == 0) {
        count = -1;
    } else if (strncmp(mode, "refused", 7) == 0) {
        count = 3;
        forbid_allocation = 0;
        refuse_allocation = 1;
    }
    if (refs) {
        __twig_alloc_ref_array(count);
    } else {
        __twig_alloc_array(count, 8);
    }
    return 0; /* The Rust test requires a failure with a named ending. */
}
