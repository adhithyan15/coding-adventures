# The builder writes exactly the words asked for, and refuses the rest.
function poisoned(label) {
    is(bvm_program_asm(), "", label)
    check(BVM_ERROR_KIND == "usage", label " kind")
    bvm_program_new()
}

BEGIN {
    bvm_program_new()
    is(bvm_program_asm(), "halt", "empty program")

    bvm_program_new()
    led = bvm_gpio_open(13, "output")
    in1 = bvm_gpio_open(300, "input")
    in2 = bvm_gpio_open(4, "input_pullup")
    in3 = bvm_gpio_open(5, "input_pulldown")
    is(led " " in1 " " in2 " " in3, "1 2 3 4", "handles")
    bvm_high(led); bvm_low(led); bvm_write(led, 1); bvm_write(led, 0)
    bvm_read(in1); bvm_emit("drop"); bvm_time_now(); bvm_return_top()
    bvm_pin_close(in3); bvm_sleep_ms(65535)
    is(bvm_program_asm(), "push_u8:13 push_u8:1 call:gpio_open local_set:0 " \
        "push_u16:300 push_u8:0 call:gpio_open local_set:1 " \
        "push_u8:4 push_u8:2 call:gpio_open local_set:2 " \
        "push_u8:5 push_u8:3 call:gpio_open local_set:3 " \
        "local_get:0 push_true call:gpio_write local_get:0 push_false call:gpio_write " \
        "local_get:0 push_true call:gpio_write local_get:0 push_false call:gpio_write " \
        "local_get:1 call:gpio_read drop call:time_now_ms return_top " \
        "local_get:3 call:gpio_close push_u16:65535 call:time_sleep_ms halt", "pins")

    bvm_program_new()
    bvm_repeat(2); bvm_loop_counter(); bvm_emit("drop"); bvm_repeat(3); bvm_end_repeat(); bvm_end_repeat()
    is(bvm_program_asm(), "push_u16:2 local_set:0 label:loop1 local_get:0 drop " \
        "push_u16:3 local_set:1 label:loop2 " \
        "local_get:1 push_u8:1 sub_u32 local_set:1 local_get:1 nez_u32 jump_if_true:loop2 " \
        "local_get:0 push_u8:1 sub_u32 local_set:0 local_get:0 nez_u32 jump_if_true:loop1 halt", "nested loops")

    bvm_program_new(); bvm_gpio_open(1, "outptu"); poisoned("misspelled mode")
    bvm_program_new(); bvm_gpio_open(70000, "output"); poisoned("pin range")
    bvm_program_new(); bvm_gpio_open("x", "output"); poisoned("pin not a number")
    bvm_program_new(); bvm_high(ledd); poisoned("misspelled pin variable")
    bvm_program_new(); bvm_read(9); poisoned("read a pin never opened")
    bvm_program_new(); bvm_pin_close(9); poisoned("close a pin never opened")
    bvm_program_new(); led = bvm_gpio_open(1, "output"); bvm_pin_close(led); bvm_high(led); poisoned("use after close")
    bvm_program_new(); led = bvm_gpio_open(1, "output"); bvm_write(led, "on"); poisoned("write level")
    bvm_program_new(); bvm_sleep_ms(65536); poisoned("sleep range")
    bvm_program_new(); bvm_repeat(0); poisoned("repeat zero")
    bvm_program_new(); bvm_repeat("many"); poisoned("repeat word")
    bvm_program_new(); bvm_repeat(2); poisoned("unclosed loop")
    bvm_program_new(); bvm_end_repeat(); poisoned("end without repeat")
    bvm_program_new(); bvm_loop_counter(); poisoned("counter outside")
    bvm_program_new(); bvm_repeat(2); bvm_gpio_open(1, "output"); bvm_end_repeat(); poisoned("open in loop")
    bvm_program_new(); led = bvm_gpio_open(1, "output"); bvm_repeat(2); bvm_pin_close(led); bvm_end_repeat(); poisoned("close in loop")
    bvm_program_new(); bvm_emit("halt halt"); poisoned("two words")
    bvm_program_new(); bvm_emit("halt\nreset"); poisoned("newline in word")
    bvm_program_new(); for (i = 0; i < 9; i++) bvm_gpio_open(i, "output"); poisoned("nine pins")

    # The first mistake is the one reported, also by the upload.
    bvm_program_new(); bvm_emit("A"); bvm_emit("B")
    check(!bvm_upload_asm(1, bvm_program_asm()), "upload of a poisoned program")
    check(BVM_ERROR ~ /'A'/, "first mistake kept")
    bvm_program_new()
    check(!bvm_upload_asm(1, ""), "upload nothing")
    is(BVM_ERROR, "nothing to upload", "nothing message")
    check(!bvm_request("pign"), "misspelled verb")
    is(BVM_ERROR_KIND, "usage", "misspelled verb kind")
    done()
}
