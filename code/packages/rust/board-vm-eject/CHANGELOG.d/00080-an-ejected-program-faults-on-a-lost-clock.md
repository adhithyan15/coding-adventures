- **Breaking C hook ABI** (#24264): `uint32_t bvm_hook_now_ms(void)` is now
  `int32_t bvm_hook_now_ms(uint32_t *now_ms)`. A negative return means the
  clock is lost and faults the ejected program, as `time.now_ms` faults on the
  VM; before, a program waiting on the time alone looped for ever. Every hook
  call can now fault.
