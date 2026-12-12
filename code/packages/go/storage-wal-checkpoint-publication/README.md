# storage-wal-checkpoint-publication

Initializes the first Ready checkpoint or the first Resetting checkpoint only when checkpoint slot one is vacant and the log and data reservations are entirely zero. `Initialize` keeps the original Ready bootstrap behavior; `InitializeResetting` publishes `Resetting, epoch 1, previous LSN 0` so initial frontier banks can be installed while restart authority is durable. Both publish slot zero through the same guarded three-step protocol used for checkpoint successors. A retry after reopening is safe: a vacant or staged initial slot is completed, while an already published exact initial record returns an idempotent receipt after reservation checks.

`Publish` writes a checkpoint successor to the inactive page by invalidating its guard, writing a staged zero-padded body, then publishing the guard. Each step ends with a durability barrier. The previous selected page remains intact, and the receipt distinguishes attempted progress from a confirmed final publication.

The caller must reopen after a write or barrier error before retrying. An exact currently selected record is an idempotent no-write result. Capture and publication form one sequential device interval; concurrent writers and unrelated pending device writes are outside the contract.

Run `sh BUILD` on Unix. `BUILD_windows` lists the direct Go commands for Windows.
