# game-rollback-net (`GBL-052` / `ITEM-34`)

Pure Tier 0 (`"capabilities": []`), 100% pure-integer, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero-allocation-hot-loop deterministic bounded rollback, input-prediction state machine, and `GRB1` desync checksum codec built strictly over `game-replay-checkpoint` (`GBL-051`), `game-input-frame` (`GBL-050`), and `coding_adventures_sha256`.

## Architectural Guarantees

- **`CAP001` / `CAP002`**: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero ambient OS capabilities (`"capabilities": []`), and zero third-party dependencies.
- **100% Pure Integer**: Zero floating-point types or `libm` calls anywhere in the crate.
- **Strictly Bounded Anti-Amplification (`CWE-400` / `CWE-835` / `CWE-190`)**:
  - `player_count`: `1..=MAX_PLAYERS` (`4`)
  - `max_rollback_frames`: `1..=MAX_ROLLBACK_WINDOW` (`16`)
  - `input_delay_frames`: `0..=MAX_INPUT_DELAY` (`8`)
  - `max_state_bytes`: `1..=MAX_STATE_BYTES` (`65_536`, 64 KiB)
  - `max_resim_steps_per_tick`: `1..=max_rollback_frames`
  - Rejects `FrameTooOld` (`< current_tick - max_rollback_frames`), `FrameTooFarAhead` (`> current_tick + max_rollback_frames + MAX_FUTURE_SLACK`), `InvalidPlayer`, `InvalidAxisValue` (`-32768`), and `ConflictingConfirmedInput` (equivocation).
- **Zero Hot-Loop Heap Allocation (`VER07`)**: Pre-allocates the `CheckpointStore`, per-player confirmed/simulated input ring buffers, scratch state buffer, and per-tick input slice in `RollbackSession::new`; `submit_local_input`, `receive_remote_input`, `predict_input`, `plan_resimulation`, `advance_frame`, `step_with_sim`, and `GRB1` codec operations perform **0 B** of heap allocation.
- **Canonical `GRB1` Desync Checksum Packet**: Fixed 79-byte little-endian packet (`magic="GRB1"`, `version=1`, `tick`, `player_mask`, `state_sha256`, `packet_sha256`) with constant-time SHA-256 verification and `verify_peer_checksum`.

## Usage Example

```rust
use game_rollback_net::{
    encode_sync_checksum, verify_peer_checksum, InputFrame, RollbackConfig, RollbackError,
    RollbackSession, RollbackSim, SYNC_PACKET_WIRE_BYTES,
};

struct DemoSim(u64);

impl RollbackSim for DemoSim {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        out[0..8].copy_from_slice(&self.0.to_le_bytes());
        Ok(8)
    }
    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        self.0 = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        Ok(())
    }
    fn step_tick(&mut self, _tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        for inp in inputs {
            self.0 = self.0.wrapping_add(inp.buttons_mask);
        }
        Ok(())
    }
}

let cfg = RollbackConfig::new(2, 16, 0, 128, 16).unwrap();
let mut session = RollbackSession::new(cfg).unwrap();
let mut sim = DemoSim(0);

session.submit_local_input(0, InputFrame::neutral()).unwrap();
session.step_with_sim(&mut sim).unwrap();

let pkt = session.build_sync_checksum().unwrap();
let mut wire = [0_u8; SYNC_PACKET_WIRE_BYTES];
encode_sync_checksum(&pkt, &mut wire).unwrap();
verify_peer_checksum(&pkt.state_sha256, &wire).unwrap();
```
