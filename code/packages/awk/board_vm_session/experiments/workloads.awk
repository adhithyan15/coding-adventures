# workloads.awk -- the bench's `edit<e>` program, built with bvm.awk.
#
# It mirrors `toggle_n` in code/fixtures/board-vm/esp32-bench/host/src/
# workloads.rs: open GPIO2 as an output, write it `count` times (HIGH when the
# down-counter is even), close it. experiments/check_workloads.sh proves the
# bytes the board receives are the same as the Rust host's.

function edit_count(edit) {
    return 10 + 2 * edit
}

function toggle_asm(count,    led) {
    bvm_program_new()
    led = bvm_gpio_open(2, "output")
    bvm_repeat(count)
    bvm_pin_push(led)
    bvm_loop_counter()
    bvm_emit("push_u8:1")
    bvm_emit("and_u32")
    bvm_emit("push_u8:0")
    bvm_emit("eq_u32")
    bvm_emit("call:gpio_write")
    bvm_end_repeat()
    bvm_pin_close(led)
    return bvm_program_asm()
}

# Instructions a halted run executes: 6 to set up, 14 per write, 3 to finish.
function toggle_instructions(count) {
    return 9 + 14 * count
}
