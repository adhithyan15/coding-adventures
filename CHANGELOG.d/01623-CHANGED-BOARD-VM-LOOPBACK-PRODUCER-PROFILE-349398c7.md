### Changed — Board VM loopback producer profile
- BVM03 now specifies loopback `RunReport` typed-return and stack-depth behavior, its ordered seven-entry CAPS list, fake GPIO and virtual-clock results, GPIO mode refusals, successful STOP status, and one-shot budget mapping.
- It specifies complete-response buffer handling: a correlated error is returned when it fits, otherwise the raw API reports `LoopbackError::Protocol(ProtocolError::OutputTooSmall)`; completed program side effects are not rolled back.
- The profile uses existing BVM01 values and `board-vm-device` serialization semantics. This spec entry does not claim that loopback implementation has been updated or qualified.
