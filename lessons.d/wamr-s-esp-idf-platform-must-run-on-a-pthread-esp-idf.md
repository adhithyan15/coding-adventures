---
category: Compiler / VM / language pipeline
---

# WAMR's ESP-IDF platform must run on a pthread; ESP-IDF's pthread_self asserts on any other task

**What happened.** WAMR 2.4.6's classic and fast interpreters, built into
the BVM20 ESP32 firmware (Arduino core 3.3.13, ESP-IDF 5.5) and run from
the Arduino loop task, passed every host test and then rebooted the board
at the first trial of every cell: `assert failed: pthread_self pthread.c:583
(false && "Failed to find current thread ID!")`.

**Why.** WAMR's ESP-IDF platform implements `os_self_thread()` as
`pthread_self()`, and calls it when an execution environment is created.
ESP-IDF answers `pthread_self()` only on a task that `pthread_create`
made; the comment in `core/shared/platform/esp-idf/espidf_thread.c` says
so ("xTaskCreate is not enough"), and WAMR's own ESP-IDF example runs WAMR
on a pthread. The host tests used the darwin platform layer, where every
thread is a pthread, so they could not see it.

**What to do.** Read a runtime's platform layer and its own example for
the target before embedding it, and run it the way the example does
(`hosts/wamr_host.c` now starts one pthread, pinned to the caller's core
because the ESP32's cycle counter is per core, and hands each trial to it).
Bring a runtime up on the board with a single manual trial before
scheduling a sweep around it.
