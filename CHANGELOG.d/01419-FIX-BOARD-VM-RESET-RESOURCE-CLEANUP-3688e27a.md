### Board VM reset resource cleanup

- Make runtime reset attempt every owned GPIO and TCP/UDP close, retain failed
  close tokens for retry, and block execution until cleanup succeeds.
- Keep the DNS exchange's temporary UDP token in runtime custody through failed
  I/O or close paths, and stop retry/fallback while cleanup is pending.
- Preflight a representable free handle slot before each HAL open; cap usable
  handle capacity and advertised count at 255.
- Propagate reset failures through STOP, reset-before-run, direct RESET_VM,
  program replacement, reboot, loopback, and firmware run helpers.
- Add the host RESET_VM frame builder and protocol acknowledgement contract.
