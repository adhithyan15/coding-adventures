#import <Foundation/Foundation.h>
#import <Metal/Metal.h>

#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <sys/mman.h>
#include <unistd.h>

struct nv_owned_page_status {
    uint32_t callbacks;
    uint32_t matching_callback;
    uint32_t unmap_attempts;
    uint32_t released;
    int32_t unmap_error;
};

// The deallocator owns the receipt, never the native buffer that retains it.
@interface NVMappedPageRecord : NSObject {
@public
    void *address;
    size_t length;
    bool wrapped;
    struct nv_owned_page_status status;
}
@end

static void unmap_once(NVMappedPageRecord *page) {
    if (page->address == NULL || page->status.unmap_attempts != 0) {
        return;
    }
    page->status.unmap_attempts = 1;
    if (munmap(page->address, page->length) == 0) {
        page->address = NULL;
        page->status.released = 1;
    } else {
        page->status.unmap_error = errno;
    }
}

@implementation NVMappedPageRecord
- (void)dealloc {
    // For an unwrapped allocation, there cannot be a native claimant.
    if (!wrapped) {
        unmap_once(self);
    }
}
@end

size_t nv_owned_page_size(void) {
    return (size_t)getpagesize();
}

void *nv_owned_page_create(size_t length) {
    if (length == 0 || length != nv_owned_page_size()) {
        return NULL;
    }
    @autoreleasepool {
        NVMappedPageRecord *page = [NVMappedPageRecord new];
        if (page == nil) {
            return NULL;
        }
        void *bytes = mmap(NULL, length, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
        if (bytes == MAP_FAILED) {
            return NULL;
        }
        if (bytes == NULL || (uintptr_t)bytes % length != 0) {
            (void)munmap(bytes, length);
            return NULL;
        }
        page->address = bytes;
        page->length = length;
        return (__bridge_retained void *)page;
    }
}

// Rust obtains its exclusive fill slice only before calling the factory.
void *nv_owned_page_contents(void *record) {
    NVMappedPageRecord *page = (__bridge NVMappedPageRecord *)record;
    return page->address;
}

void *nv_owned_page_import(void *device_handle, void *record) {
    @autoreleasepool {
        id<MTLDevice> device = (__bridge id<MTLDevice>)device_handle;
        NVMappedPageRecord *page = (__bridge NVMappedPageRecord *)record;
        @synchronized(page) {
            page->wrapped = true;
        }
        id<MTLBuffer> buffer = [device newBufferWithBytesNoCopy:page->address
                                                      length:page->length
                                                     options:MTLResourceStorageModeShared
                                                 deallocator:^(void *bytes, NSUInteger length) {
            @synchronized(page) {
                if (page->status.callbacks != UINT32_MAX) {
                    ++page->status.callbacks;
                }
                if (page->status.callbacks == 1 && bytes == page->address && length == page->length) {
                    page->status.matching_callback = 1;
                    unmap_once(page);
                }
            }
        }];
        if (buffer == nil) {
            @synchronized(page) {
                page->wrapped = false;
            }
        }
        return (__bridge_retained void *)buffer;
    }
}

void nv_owned_page_cancel(void *record) {
    NVMappedPageRecord *page = (__bridge NVMappedPageRecord *)record;
    @synchronized(page) {
        if (!page->wrapped) {
            unmap_once(page);
        }
    }
}

void nv_owned_page_snapshot(void *record, struct nv_owned_page_status *status) {
    NVMappedPageRecord *page = (__bridge NVMappedPageRecord *)record;
    @synchronized(page) {
        *status = page->status;
    }
}
