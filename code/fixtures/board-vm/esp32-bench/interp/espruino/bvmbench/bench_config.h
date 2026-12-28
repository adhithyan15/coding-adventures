/*
 * BVM21: the bench core's configuration when Espruino hosts it.
 *
 * As for MicroPython: the mode is BVM_MODE_INTERP, the workload is whatever
 * JavaScript function serve() is given, and its name and variant reach the
 * chunks at run time (jswrap_bvmbench.c).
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
/* The ESP32 is the only board: Espruino 2v29 has no port for the Raspberry
   Pi Pico (its PICO boards are STM32) or the RA4M1. The host build
   (build_espruino.sh linux) reports the same name, so the same checks run
   against it; its boot chunk says impl=espruino-linux. */
#define BENCH_BOARD "esp32"

#endif
