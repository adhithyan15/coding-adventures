/*
 * The constructor tables, kept in flash (#24278).
 *
 * cortex-m-rt's link.x does not name them, so the linker placed them on its
 * own: after .data in RAM with a load address in RAM, which made
 * `objcopy -O binary` write half a gigabyte, and nothing ran them. They are
 * read-only function pointers, so they belong in flash after .rodata, and
 * `constructors::board_vm_run_constructors` walks them at the start of main.
 * .preinit_array comes first, then the prioritised .init_array sections in
 * order, then the rest: the order __libc_init_array would give.
 */
SECTIONS
{
  .init_array : ALIGN(4)
  {
    __board_vm_ctors_start = .;
    KEEP(*(.preinit_array));
    KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)));
    KEEP(*(.init_array));
    __board_vm_ctors_end = .;
  } > FLASH
} INSERT AFTER .rodata;
