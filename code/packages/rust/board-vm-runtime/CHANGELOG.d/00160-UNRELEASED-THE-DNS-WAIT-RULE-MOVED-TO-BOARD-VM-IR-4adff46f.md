## Unreleased — the DNS wait rule moved to board-vm-ir

- No behaviour change. `MAX_CALL_SLEEP_MS` and `MAX_DNS_EXCHANGES_PER_CALL`
  are now defined in `board-vm-ir` and re-exported from here, and the
  runtime's check calls `board_vm_ir::dns_call_wait_is_bounded`, so that
  `board-vm-host` refuses at write time exactly what the runtime refuses at
  run time.
