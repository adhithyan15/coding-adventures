# Board VM CRC Warrant v2 fixture

This neutral corpus is generated from `code/specs/board-vm-crc.warrant` with
`warrant-corpus-gen@0.6.0`. Its `Bytes<1>` claim enumerates all 256 singleton
inputs. It is a Warrant-reference and corpus-consistency result; it contains no
language binding or observed subject calls.

The Python oracle verifies the committed source/profile hashes and chunk
commitment. `tests/test_board_vm_crc_reference.py` independently compares the
claim's actual reference expression with `binascii.crc_hqx` and runs stale
source, damaged chunk, and regenerated-wrong-model controls. It also rejects a
missing claim, wrong suite id/kind, malformed binder, altered reference
expression, or an incomplete one-byte domain.
Cargo regeneration runs through the shared process supervisor with a 600-second
limit; the checker also proves timeout cleanup and missing-command refusal.
