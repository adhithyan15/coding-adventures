## Unreleased — silent wrong results on branches, loops and shifts (#23340)

- The register allocator tracked where a value was in instruction text order.
  A variable assigned on two arms of a branch (`&&`, `||`, `if`/`else`) kept
  its first location, and spills made on one path were reloaded on another.
  Nib programs gave wrong results or never halted. It is gone: every variable
  has a frame slot, and each instruction loads, computes and stores.
- A `u4`/`u8`/`u16` shift by 32 or more gives 0; it used the count modulo 32.
- `ret_void` leaves 0 in `a0`, so a void `main` reads as 0.
- A linked module exits with status 2 when a frame would reach the image or
  the heap, or a runtime-sized buffer would reach the stack. Before, the
  store went through and overwrote code or data.
- A void call with a destination nothing reads is accepted. Frames past 2 KiB
  and conditional jumps past 4 KiB now work; a frame past 32 KiB is the new
  `BackendError::FrameTooLarge`.
- Code is larger and runs more instructions than before.
