# BVM21: the bvmbench user C module for Make-built MicroPython ports
# (renesas-ra, for the Uno R4 WiFi). build_mpy.sh stages it like the CMake one.
BVMBENCH_MOD_DIR := $(USERMOD_DIR)
SRC_USERMOD_C += $(BVMBENCH_MOD_DIR)/modbvmbench.c
SRC_USERMOD_C += $(BVMBENCH_MOD_DIR)/bench_port_micropython.c
SRC_USERMOD_C += $(BVMBENCH_MOD_DIR)/bench_core.c
CFLAGS_USERMOD += -I$(BVMBENCH_MOD_DIR)
