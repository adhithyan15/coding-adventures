#ifndef BENCH_UNO_LIVE_GUARD_H
#define BENCH_UNO_LIVE_GUARD_H

/* Included by the Renesas sketch's C++ port. The 1 KiB painted red zone
 * below the switched stack detects writes beyond its low address. The
 * sbrk wrapper keeps a distinct 1 KiB witness below the FSP main stack. */
extern uint32_t __HeapBase;
extern uint32_t __StackLimit;
extern uint32_t __StackTop;
extern char *sbrk(int increment);
extern char *__real__sbrk(int increment);

static constexpr uintptr_t HEAP_GUARD_BYTES = 1024u;
static constexpr unsigned SWITCHED_STACK_WORDS = BVM_BENCH_UNO_STACK_BYTES / 4u;
static_assert(BVM_BENCH_UNO_STACK_BYTES % 8u == 0, "ARM stack alignment");
static constexpr uint32_t STACK_PAINT = 0xA5A5A5A5u;
static volatile uintptr_t heap_peak;
static volatile unsigned rail;
static unsigned setup_peak;
static struct alignas(8) {
  volatile uint32_t red[256];
  volatile uint32_t stack[SWITCHED_STACK_WORDS];
} region;

static uintptr_t main_guard_address() {
  return (uintptr_t)&__StackLimit - HEAP_GUARD_BYTES;
}

char *__wrap__sbrk(int increment) {
  uintptr_t start = (uintptr_t)__real__sbrk(0);
  uintptr_t limit = main_guard_address();
  if (start < (uintptr_t)&__HeapBase || start > limit ||
      (increment > 0 && (uintptr_t)increment > limit - start) ||
      (increment < 0 && (uintptr_t)(-(int64_t)increment) > start - (uintptr_t)&__HeapBase)) {
    rail |= 1u;
    return (char *)-1;
  }
  char *old = __real__sbrk(increment);
  uintptr_t end = (uintptr_t)__real__sbrk(0);
  if (end > heap_peak) heap_peak = end;
  if (old == (char *)-1) rail |= 2u;
  return old;
}

void uno_run_on_bench_stack(void (*fn)(void)) {
  __asm volatile("mov r4, sp\n"
                 "mov sp, %1\n"
                 "blx %0\n"
                 "mov sp, r4\n"
                 :
                 : "r"(fn), "r"(region.stack + SWITCHED_STACK_WORDS)
                 : "r0", "r1", "r2", "r3", "r4", "r12", "lr", "d0", "d1", "d2", "d3",
                   "d4", "d5", "d6", "d7", "memory", "cc");
}

static unsigned bench_stack_used() {
  unsigned unused = 0;
  while (unused < SWITCHED_STACK_WORDS && region.stack[unused] == STACK_PAINT) unused++;
  return (SWITCHED_STACK_WORDS - unused) * sizeof(uint32_t);
}

static void check_red() {
  for (auto word : region.red) if (word != STACK_PAINT) rail |= 4u;
  for (auto p = (volatile uint32_t *)main_guard_address(); p < &__StackLimit; p++) {
    if (*p != STACK_PAINT) rail |= 8u;
  }
}

void uno_paint_stack(void) {
  uintptr_t heap = (uintptr_t)sbrk(0);
  if (heap > main_guard_address()) {
    rail |= 16u;
    return;
  }
  if (heap > heap_peak) heap_peak = heap;
  for (auto p = (volatile uint32_t *)main_guard_address(); (uintptr_t)p + 64 < __get_MSP(); p++) {
    *p = STACK_PAINT;
  }
  for (auto &word : region.red) word = STACK_PAINT;
  for (auto &word : region.stack) word = STACK_PAINT;
}

void uno_after_setup(void) {
  setup_peak = bench_stack_used();
  check_red();
  for (auto &word : region.stack) word = STACK_PAINT;
}

size_t port_info(char *buf, size_t cap) {
  check_red();
  auto p = (volatile uint32_t *)&__StackLimit;
  while (p < &__StackTop && *p == STACK_PAINT) p++;
  uintptr_t base = (uintptr_t)&__HeapBase;
  const bsp_unique_id_t *id = R_BSP_UniqueIdGet();
  int n = snprintf(
      buf, cap, " chip=R7FA4M1AB uid=%08lx%08lx%08lx%08lx guarded_stack_bytes=%u"
      " main_used=%u setup_used=%u loop_used=%u heap_now=%u heap_peak=%u free_min=%u rail=%u",
      (unsigned long)id->unique_id_words[0], (unsigned long)id->unique_id_words[1],
      (unsigned long)id->unique_id_words[2], (unsigned long)id->unique_id_words[3],
      BVM_BENCH_UNO_STACK_BYTES,
      (unsigned)((uintptr_t)&__StackTop - (uintptr_t)p), setup_peak, bench_stack_used(),
      (unsigned)((uintptr_t)sbrk(0) - base), (unsigned)(heap_peak - base),
      (unsigned)((uintptr_t)&__StackLimit - heap_peak), rail);
  return n < 0 ? 0 : (size_t)n < cap ? (size_t)n : cap - 1;
}

#endif
