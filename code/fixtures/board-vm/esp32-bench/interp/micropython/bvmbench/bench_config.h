/*
 * BVM21: the bench core's configuration when MicroPython hosts it.
 *
 * Firmware builds get this file from build.sh, with the mode and workload
 * fixed at compile time. Here the mode is BVM_MODE_INTERP: the workload is
 * whatever Python function serve() is given, and its name and the emitter
 * variant reach the chunks at run time (see modbvmbench.c). The board name
 * must be a literal, because the core pastes it into its chunk headers, so
 * it comes from the build (bench_board.h).
 */
#ifndef BENCH_CONFIG_H
#define BENCH_CONFIG_H

#define BVM_MODE_LIVE 1
#define BVM_MODE_EMBEDDED 2
#define BVM_MODE_NATIVE 3
#define BVM_MODE_HANDWRITTEN 4
#define BVM_MODE_INTERP 5
#define BVM_BENCH_MODE BVM_MODE_INTERP
/* Unused in this mode: the names come from bench_interp_*_name(). */
#define BVM_BENCH_MODE_NAME "interp"
#define BVM_BENCH_WORKLOAD "none"
#define BENCH_BAUD 115200

/* build_mpy.sh writes bench_board.h, defining exactly one
   BVM_BENCH_BOARD_<BOARD>: the board is named by the build, not guessed
   from compiler macros. */
#include "bench_board.h"

#if defined(BVM_BENCH_BOARD_ESP32)
#define BENCH_BOARD "esp32"
#elif defined(BVM_BENCH_BOARD_PICO)
#define BENCH_BOARD "pico"
#elif defined(BVM_BENCH_BOARD_UNO_R4)
#define BENCH_BOARD "uno_r4"
#else
#error "bvmbench: no BENCH_BOARD for this MicroPython port"
#endif

#endif
