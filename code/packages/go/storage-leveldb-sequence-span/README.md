# storage-leveldb-sequence-span

This pure helper validates the inclusive sequence range for one decoded
LevelDB WriteBatch. It uses the 56-bit limit from the internal-key package and
performs checked subtraction before adding. An empty batch has no span and
advances no sequence, even when its first-sequence field is zero.

The helper does not hold operations or apply them. It is a narrow admission
step for later replay code.
