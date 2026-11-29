# FTL checkpoint bank replacement

Prepares the opposite checkpoint bank and next generation from an admitted
mounted checkpoint and a stable raw NAND capture. It rejects unreadable live
owners, incomplete erases, and erase intents whose target generation is still
current. Older intents remain represented by the exact last mixed record,
with detached owner and stale-mask slices in the returned FTLC snapshot.

`PrepareCapturedSuccessor` mounts from one captured image and binds the
predecessor generation and actual leading-block erase count to that same image.

See [the specification](../../../specs/DB05e4c10c2-go-ftl-prepare-quiet-bank-replacement.md).
