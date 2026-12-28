#ifndef TWIG_ARRAY_LAYOUT_H
#define TWIG_ARRAY_LAYOUT_H

#include <stdint.h>

#define TWIG_ARRAY_HEADER_BYTES INT64_C(8)

/* Zero means no representable payload. A valid width is positive. */
static inline int64_t twig_array_payload_bytes(int64_t count, int64_t width) {
    if (count < 0 || count > (PTRDIFF_MAX - TWIG_ARRAY_HEADER_BYTES) / width) {
        return 0;
    }
    return TWIG_ARRAY_HEADER_BYTES + count * width;
}

#endif
