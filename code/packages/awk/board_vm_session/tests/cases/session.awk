# Real conversations with board-vm-session against its simulated board.
BEGIN {
    config["command"] = session; config["tmpdir"] = tmp; config["endpoint"] = "sim://"
    check(bvm_open(config), "open")
    is(BVM_SESSION["board"], "loopback-uno-r4", "board")
    check(bvm_hello(), "hello")
    check(bvm_caps(), "caps"); check(bvm_field("capabilities") ~ /gpio\.open/, "capability")

    bvm_program_new()
    led = bvm_gpio_open(13, "output")
    bvm_repeat(3); bvm_high(led); bvm_sleep_ms(250); bvm_low(led); bvm_sleep_ms(250); bvm_end_repeat()
    bvm_pin_close(led)
    check(bvm_upload_asm(1, bvm_program_asm()), "upload")
    check(bvm_run(1, 1000, "foreground"), "run")
    is(bvm_field("status"), "halted", "status")
    is(bvm_field("elapsed_ms"), "1500", "elapsed")
    cycle = "gpio_write:13:high;sleep:250;gpio_write:13:low;sleep:250;"
    is(bvm_field("events"), "gpio_open:13:output;" cycle cycle cycle "gpio_close:13", "events")

    check(bvm_run(1, 5, "foreground"), "short budget"); is(bvm_field("status"), "budget_exceeded", "exceeded")
    check(bvm_run(1, 5), "background"); is(bvm_field("status"), "running", "running")
    check(bvm_stop(), "stop"); is(bvm_field("status"), "stopped", "stopped")
    check(bvm_reset(), "reset"); check(bvm_ping(), "ping")
    first = bvm_clock(); second = bvm_clock()
    check(first ~ /^[0-9]+$/ && second + 0 >= first + 0, "clock")

    check(!bvm_run(9, 10), "unknown program"); is(BVM_ERROR_KIND, "board", "board kind")
    check(bvm_field("code") ~ /^[0-9]+$/, "code")
    check(!bvm_upload_asm(1, "jump:nowhere"), "label"); is(BVM_ERROR_KIND, "unknown_label", "label kind")
    check(!bvm_upload_asm(1, "drop"), "invalid"); is(BVM_ERROR_KIND, "invalid_module", "invalid kind")
    check(!bvm_upload_hex(1, "00"), "bad module"); is(BVM_ERROR_KIND, "invalid_module", "bad module kind")
    check(!bvm_run(0, 10), "id zero"); is(BVM_ERROR_KIND, "out_of_range", "range kind")
    bvm_program_new(); bvm_emit("frobnicate")
    check(!bvm_upload_asm(1, bvm_program_asm()), "op"); is(BVM_ERROR_KIND, "unknown_op", "op kind")
    check(bvm_ping(), "session survives errors")
    check(bvm_close(), "close"); is(BVM_EXIT_STATUS, 0, "status")
    check(tmp_is_empty(), "tidy")

    config["port"] = "/nonexistent"
    check(!bvm_open(config), "endpoint and port"); is(BVM_ERROR_KIND, "usage", "usage kind")
    delete config["endpoint"]; config["console_prefix"] = "#BVM"; config["baud"] = 921600; config["timeout_ms"] = 100
    check(!bvm_open(config), "no such port"); is(BVM_ERROR_KIND, "connect", "connect kind")
    check(tmp_is_empty(), "tidy")
    done()
}
