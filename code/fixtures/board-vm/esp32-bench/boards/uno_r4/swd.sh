# Sourced by flash.sh and interp/micropython/flash_mpy.sh: hold the Uno R4
# WiFi's RA4M1 in its bootloader over SWD, and let it go again.
#
# The bridge is meant to reset the RA4M1 into its bootloader when the host
# sets 1200 baud. On our board it did not: the sketch kept running, with no
# reset at all, so every touch-based upload failed. Instead we do over SWD
# what that reset would do. The bootloader stays (rather than starting the
# sketch) when VBTBKR[0] holds 0x07738135 at reset, so: halt, unlock the
# register (PRCR = 0xA502), write the value, lock, and reset. The write
# reports an error from this OpenOCD even though it lands; whether it
# worked is decided by the bootloader answering (uno_wait_bootloader).
#
# After the upload the same value must be cleared. bossac resets the
# RA4M1 when it is done, and once in about a dozen flashes the value was
# still there at that reset, so the bootloader stayed and the new sketch
# never ran (the board was found halted at a bootloader address). So the
# value is always written back to 0 over SWD and the RA4M1 reset into the
# sketch, whatever the bootloader did with it.
#
# Needs: $data (the Arduino data directory), $core (its renesas_uno core),
# $openocd and $bossac (its tools).

swd_set_stay_and_reset() { # <VBTBKR[0] value>
    # The value goes into an OpenOCD Tcl command: accept a hex word only.
    if [[ ! "$1" =~ ^(0|0x[0-9a-fA-F]{1,8})$ ]]; then
        echo "swd_set_stay_and_reset: not a 32-bit hex value: $1" >&2
        return 1
    fi
    "$openocd/bin/openocd" -s "$openocd/share/openocd/scripts" \
        -f interface/cmsis-dap.cfg -f "$core/debugger/select_swd.cfg" \
        -f "$core/debugger/R7FA4M1AB.cfg" \
        -c "cmsis_dap_vid_pid 0x2341 0x1002; cmsis_dap_backend hid" \
        -c "gdb_port disabled; telnet_port disabled; tcl_port disabled" \
        -c "init; halt 700; mwh 0x4001e3fe 0xa502; catch {mww 0x4001e500 $1}; \
            mwh 0x4001e3fe 0xa500; reset run; shutdown" >&2
}

uno_wait_bootloader() { # <device path>; fails if the bootloader is silent
    local _
    for _ in $(seq 1 40); do
        if "$bossac" --port="${1#/dev/}" -U -i 2>/dev/null | grep -q "SAM-BA"; then
            return 0
        fi
        sleep 0.25
    done
    echo "Uno R4 bootloader did not answer after SWD entry" >&2
    return 1
}
