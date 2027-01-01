# blink.awk -- blink a pin five times.
#
#   awk -v bvm_command=/path/to/board-vm-session -v bvm_tmpdir=/tmp \
#       -v bvm_endpoint=sim:// -f src/bvm.awk -f examples/blink.awk
#
# Optional: -v bvm_port=/dev/... (instead of bvm_endpoint), -v pin=13
# Note: `-v` processes backslash escapes in the value it is given.

BEGIN {
    config["command"] = bvm_command
    config["tmpdir"] = bvm_tmpdir
    if (bvm_port != "") {
        config["port"] = bvm_port
    } else {
        config["endpoint"] = bvm_endpoint
    }
    if (pin == "") {
        pin = 13
    }
    bvm_check(bvm_open(config))

    bvm_program_new()
    led = bvm_gpio_open(pin, "output")
    bvm_repeat(5)
    bvm_high(led)
    bvm_sleep_ms(100)
    bvm_low(led)
    bvm_sleep_ms(100)
    bvm_end_repeat()
    bvm_pin_close(led)

    bvm_check(bvm_upload_asm(1, bvm_program_asm()))
    bvm_check(bvm_run(1, 10000, "foreground"))
    print "status=" bvm_field("status"), "instructions=" bvm_field("instructions")
    bvm_check(bvm_close())
}
