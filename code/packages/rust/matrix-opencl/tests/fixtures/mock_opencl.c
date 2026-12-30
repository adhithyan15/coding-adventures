#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    unsigned mode;
    unsigned kernels;
} Context;
typedef struct {
    size_t length;
    unsigned char bytes[];
} Memory;
typedef struct {
    Context *context;
    Memory *args[3];
    unsigned multiply;
} Kernel;
typedef struct {
    int status;
} Event;
static const unsigned platforms[] = {0, 1};
static const unsigned modes[] = {0, 1, 2, 3, 4};
static unsigned live_events;

unsigned mock_live_events(void) { return live_events; }

int clGetPlatformIDs(unsigned entries, void **ids, unsigned *count) {
    *count = 2;
    for (unsigned i = 0; i < 2 && i < entries; i++) {
        ids[i] = (void *)&platforms[i];
    }
    return 0;
}
int clGetDeviceIDs(void *platform, uint64_t type, unsigned entries, void **ids,
                   unsigned *count) {
    if (type != 4) {
        return -1;
    }
    const unsigned index = *(const unsigned *)platform;
    *count = index == 0 ? 4 : 1;
    for (unsigned i = 0; i < *count && i < entries; i++) {
        ids[i] = (void *)&modes[index == 0 ? i : 4];
    }
    return 0;
}
int clGetDeviceInfo(void *device, unsigned field, size_t size, void *target,
                    size_t *length) {
    (void)device;
    uint64_t val;
    const char *name = "isolated mock OpenCL ABI";
    switch (field) {
    case 0x1000:
        val = 4;
        break;
    case 0x1010:
        val = 64 * 1024 * 1024;
        break;
    case 0x101b:
        val = 6;
        break;
    case 0x1026:
    case 0x1027:
    case 0x1028:
        val = 1;
        break;
    case 0x102b:
        if (size < strlen(name) + 1) {
            return -30;
        }
        strcpy(target, name);
        if (length) {
            *length = strlen(name) + 1;
        }
        return 0;
    default:
        return -30;
    }
    if (size == 4) {
        uint32_t value = (uint32_t)val;
        memcpy(target, &value, 4);
    } else if (size == 8) {
        memcpy(target, &val, 8);
    } else {
        return -30;
    }
    if (length) {
        *length = size;
    }
    return 0;
}
void *
clCreateContext(const intptr_t *props, unsigned count, void *const *devices,
                void (*notify)(const char *, const void *, size_t, void *),
                void *cookie, int *status) {
    (void)notify;
    (void)cookie;
    if (count != 1) {
        *status = -30;
        return NULL;
    }
    unsigned mode = *(const unsigned *)devices[0];
    if (mode == 4 && (!props || props[0] != 0x1084 ||
                      props[1] != (intptr_t)&platforms[1] || props[2] != 0)) {
        *status = -32;
        return NULL;
    }
    Context *ctx = calloc(1, sizeof(*ctx));
    ctx->mode = mode;
    *status = 0;
    return ctx;
}
void *clCreateCommandQueue(void *ctx, void *device, uint64_t props,
                           int *status) {
    (void)device;
    (void)props;
    *status = 0;
    return ctx;
}
void *clCreateProgramWithSource(void *ctx, unsigned count,
                                const char *const *src, const size_t *sizes,
                                int *status) {
    (void)count;
    (void)src;
    (void)sizes;
    *status = 0;
    return ctx;
}
int clBuildProgram(void *program, unsigned count, void *const *devices,
                   const char *options, void (*notify)(void *, void *),
                   void *cookie) {
    (void)program;
    (void)count;
    (void)devices;
    (void)options;
    (void)notify;
    (void)cookie;
    return 0;
}
void *clCreateKernel(void *ctx, const char *name, int *status) {
    unsigned multiply = strcmp(name, "multiply_f32") == 0;
    if ((!multiply && strcmp(name, "add_f32") != 0) ||
        (multiply && ((Context *)ctx)->mode == 4)) {
        *status = -46;
        return NULL;
    }
    Kernel *kernel = calloc(1, sizeof(*kernel));
    kernel->context = ctx;
    kernel->multiply = multiply;
    *status = 0;
    return kernel;
}
void *clCreateBuffer(void *ctx, uint64_t flags, size_t length, void *host,
                     int *status) {
    (void)ctx;
    (void)flags;
    (void)host;
    Memory *value = calloc(1, sizeof(*value) + length);
    value->length = length;
    *status = 0;
    return value;
}
static int completion(void **event, int status) {
    if (event) {
        Event *record = malloc(sizeof(*record));
        record->status = status;
        *event = record;
        live_events++;
    }
    return 0;
}
int clEnqueueFillBuffer(void *queue, void *handle, const void *pattern,
                        size_t pattern_size, size_t offset, size_t size,
                        unsigned wait_count, void *const *wait, void **event) {
    (void)wait_count;
    (void)wait;
    Context *ctx = queue;
    Memory *value = handle;
    if (pattern_size != 1 || offset + size > value->length) {
        return -30;
    }
    memset(value->bytes + offset, *(const unsigned char *)pattern, size);
    return completion(event, ctx->mode == 1 ? -5 : 0);
}
int clEnqueueWriteBuffer(void *queue, void *handle, unsigned block,
                         size_t offset, size_t size, const void *source,
                         unsigned wait_count, void *const *wait, void **event) {
    (void)block;
    (void)wait_count;
    (void)wait;
    Context *ctx = queue;
    Memory *value = handle;
    if (offset + size > value->length) {
        return -30;
    }
    memcpy(value->bytes + offset, source, size);
    return completion(event, ctx->mode == 2 ? -5 : 0);
}
int clEnqueueReadBuffer(void *queue, void *handle, unsigned block,
                        size_t offset, size_t size, void *target,
                        unsigned wait_count, void *const *wait, void **event) {
    (void)block;
    (void)wait_count;
    (void)wait;
    Context *ctx = queue;
    Memory *value = handle;
    if (offset + size > value->length) {
        return -30;
    }
    memcpy(target, value->bytes + offset, size);
    return completion(event, ctx->mode == 3 ? -5 : 0);
}
int clSetKernelArg(void *kernel, unsigned index, size_t size,
                   const void *data) {
    if (index >= 3 || size != sizeof(Memory *)) {
        return -30;
    }
    memcpy(&((Kernel *)kernel)->args[index], data, size);
    return 0;
}
int clEnqueueNDRangeKernel(void *queue, void *kernel, unsigned dims,
                           const size_t *offset, const size_t *global,
                           const size_t *local, unsigned wait_count,
                           void *const *wait, void **event) {
    (void)offset;
    (void)local;
    (void)wait_count;
    (void)wait;
    Context *ctx = queue;
    Kernel *value = kernel;
    if (dims != 1 || ctx != value->context) {
        return -30;
    }
    ctx->kernels++;
    if (ctx->mode == 0 && ctx->kernels == 2) {
        return completion(event, -5);
    }
    for (size_t i = 0; i < global[0]; i++) {
        float a, b, c;
        memcpy(&a, value->args[0]->bytes + 4 * i, 4);
        memcpy(&b, value->args[1]->bytes + 4 * i, 4);
        c = value->multiply ? a * b : a + b;
        memcpy(value->args[2]->bytes + 4 * i, &c, 4);
    }
    return completion(event, 0);
}
int clFinish(void *queue) {
    (void)queue;
    return 0;
}
int clWaitForEvents(unsigned n, void *const *events) {
    if (n != 1 || !events[0]) {
        return -58;
    }
    return ((Event *)events[0])->status < 0 ? -14 : 0;
}
int clReleaseEvent(void *event) {
    free(event);
    live_events--;
    return 0;
}
int clReleaseMemObject(void *value) {
    free(value);
    return 0;
}
int clReleaseKernel(void *kernel) {
    free(kernel);
    return 0;
}
int clReleaseProgram(void *program) {
    (void)program;
    return 0;
}
int clReleaseCommandQueue(void *queue) {
    (void)queue;
    return 0;
}
int clReleaseContext(void *context) {
    free(context);
    return 0;
}
