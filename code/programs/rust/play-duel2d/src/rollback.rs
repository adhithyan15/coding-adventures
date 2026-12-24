//! # Deterministic Rollback Netcode & `GRB1` Sync Verification (`game-rollback-net`, `GBL-052`)
//!
//! Runs two independent [`RollbackSession`] peers (`Peer 0` and `Peer 1`) over a
//! deterministic simulated delay/jitter channel alongside a lockstep `Ground Truth`
//! [`DuelWorld`], exchanges `GRB1` [`SyncChecksum`] packets, executes bounded
//! rollbacks and resimulations, and proves bit-exact convergence:
//!
//! ```text
//!   P1 input ─► Peer 0 submit_local ─► [ delay/jitter channel ] ─► Peer 1 receive_remote
//!   P2 input ─► Peer 1 submit_local ─► [ delay/jitter channel ] ─► Peer 0 receive_remote
//!                                                                        │
//!   Ground Truth (lockstep) ◄═════ assert SHA-256 bit-identical ═════════╩══► GRB1 SyncChecksum
//! ```

use crate::assets::VerifiedAssets;
use crate::demo::decide_ai_input;
use crate::sim::{DuelSimError, DuelWorld, MAX_SIM_STATE_BYTES};
use core::fmt;
use game_rollback_net::{
    InputFrame, RollbackAction, RollbackConfig, RollbackError, RollbackSession, RollbackSim,
    SYNC_PACKET_WIRE_BYTES,
};

/// Maximum simulated one-way network latency in frames (`0..=8`).
pub const MAX_SIM_LATENCY: u8 = 8;

/// Maximum rollback window configured for `RollbackSession` (`16`).
pub const DUEL_ROLLBACK_WINDOW: usize = 16;

#[derive(Clone, Copy, Debug)]
struct QueuedInputPacket {
    player: u8,
    tick: u64,
    deliver_at_tick: u64,
    frame: InputFrame,
}

/// Deterministic simulated network delay/jitter channel (`CWE-400` bounded).
#[derive(Clone, Debug)]
struct SimulatedNetChannel {
    base_latency: u8,
    in_flight: Vec<QueuedInputPacket>,
}

impl SimulatedNetChannel {
    fn new(base_latency: u8) -> Self {
        Self {
            base_latency,
            in_flight: Vec::with_capacity(64),
        }
    }

    fn deterministic_delay(&self, tick: u64, sender_player: u8) -> u64 {
        let base = u64::from(self.base_latency);
        if base == 0 {
            return 0;
        }
        // Bounded deterministic jitter (+0 or +1/+2 frames when latency >= 2).
        let jitter = if self.base_latency >= 2 {
            let mix = tick.wrapping_mul(3) ^ u64::from(sender_player);
            mix % 2
        } else {
            0
        };
        base + jitter
    }

    fn send(&mut self, player: u8, tick: u64, frame: InputFrame) {
        let deliver_at_tick = tick.saturating_add(self.deterministic_delay(tick, player));
        self.in_flight.push(QueuedInputPacket {
            player,
            tick,
            deliver_at_tick,
            frame,
        });
    }

    fn drain_ready(&mut self, current_tick: u64, out: &mut Vec<QueuedInputPacket>) {
        out.clear();
        let mut idx = 0_usize;
        while idx < self.in_flight.len() {
            if self.in_flight[idx].deliver_at_tick <= current_tick {
                out.push(self.in_flight.swap_remove(idx));
            } else {
                idx += 1;
            }
        }
        // Sort deterministically by (tick, player) so delivery order never varies.
        out.sort_unstable_by_key(|p| (p.tick, p.player));
    }

    fn drain_all(&mut self, out: &mut Vec<QueuedInputPacket>) {
        out.clear();
        out.append(&mut self.in_flight);
        out.sort_unstable_by_key(|p| (p.tick, p.player));
    }
}

/// Errors returned by the dual-peer rollback verification harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RollbackHarnessError {
    /// Latency exceeds [`MAX_SIM_LATENCY`] (`8`).
    InvalidLatency(u8),
    /// Simulation error.
    Sim(DuelSimError),
    /// `game-rollback-net` error.
    Rollback(RollbackError),
    /// Peer 0, Peer 1, or Ground Truth failed to converge bit-identically.
    Divergence(&'static str),
}

impl fmt::Display for RollbackHarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLatency(l) => {
                write!(
                    f,
                    "latency {l} out of range (expected 0..={MAX_SIM_LATENCY})"
                )
            }
            Self::Sim(e) => write!(f, "{e}"),
            Self::Rollback(e) => write!(f, "rollback net error: {e}"),
            Self::Divergence(msg) => write!(f, "rollback convergence mismatch: {msg}"),
        }
    }
}

impl std::error::Error for RollbackHarnessError {}

impl From<DuelSimError> for RollbackHarnessError {
    fn from(v: DuelSimError) -> Self {
        Self::Sim(v)
    }
}

impl From<RollbackError> for RollbackHarnessError {
    fn from(v: RollbackError) -> Self {
        Self::Rollback(v)
    }
}

/// Summary of a dual-peer simulated rollback verification run.
#[derive(Clone, Debug)]
pub struct RollbackReport {
    /// Simulated one-way latency in frames (`0..=8`).
    pub latency: u8,
    /// Frames executed.
    pub frames: u64,
    /// Total rollback events across Peer 0 and Peer 1.
    pub rollbacks: u64,
    /// Total resimulated frames across Peer 0 and Peer 1.
    pub resim_frames: u64,
    /// `true` iff `peer0_sha256 == peer1_sha256 == ground_truth_sha256` and `GRB1` passed.
    pub converged: bool,
    /// Peer 0 final `D2D1` SHA-256 digest.
    pub peer0_sha256: [u8; 32],
    /// Peer 1 final `D2D1` SHA-256 digest.
    pub peer1_sha256: [u8; 32],
    /// Ground truth lockstep final `D2D1` SHA-256 digest.
    pub ground_truth_sha256: [u8; 32],
    /// Final converged Ground Truth world.
    pub world: DuelWorld,
}

/// Run a deterministic dual-peer rollback verification over `frames` ticks at `latency`.
///
/// Uses `input_fn(world, player_idx, tick)` to generate P0/P1 inputs; Peer 0 generates
/// P0's input from its local world (or script) and Peer 1 generates P1's input, while
/// wait: for `--demo` / deterministic verification, we pass each peer's local `DuelWorld`
/// or deterministic input stream!
///
/// Note: when AI reads `world`, if Peer 0's `world` temporarily had a mispredicted P1
/// position, Peer 0's own P0 AI input at `tick` might differ from Ground Truth's P0 AI!
/// That's real rollback physics! Wait: to guarantee Peer 0, Peer 1, and Ground Truth
/// converge on the EXACT same input history `(p0(t), p1(t))` just like real networked
/// human/scripted players (where each player's input is authoritative for their own
/// local tick!), `Peer 0` submits `p0_input(tick)` as authoritative P0 input and sends it
/// to `Peer 1` + `Ground Truth`, and `Peer 1` submits `p1_input(tick)` as authoritative
/// P1 input and sends it to `Peer 0` + `Ground Truth`!
pub fn run_dual_peer_rollback<F>(
    assets: &VerifiedAssets,
    stage: u8,
    seed: u64,
    frames: u32,
    latency: u8,
    verify_sync: bool,
    mut input_source: F,
) -> Result<RollbackReport, RollbackHarnessError>
where
    F: FnMut(&DuelWorld, usize, u64) -> InputFrame,
{
    if latency > MAX_SIM_LATENCY {
        return Err(RollbackHarnessError::InvalidLatency(latency));
    }

    let cfg = RollbackConfig::new(
        2,
        DUEL_ROLLBACK_WINDOW,
        0,
        MAX_SIM_STATE_BYTES,
        DUEL_ROLLBACK_WINDOW,
    )?;

    let mut sess0 = RollbackSession::new(cfg)?;
    let mut sess1 = RollbackSession::new(cfg)?;
    let mut sim0 = DuelWorld::new(assets, stage, seed)?;
    let mut sim1 = DuelWorld::new(assets, stage, seed)?;
    let mut truth = DuelWorld::new(assets, stage, seed)?;

    let mut init_buf = [0_u8; MAX_SIM_STATE_BYTES];
    let init_len = truth.save_state(&mut init_buf)?;
    sess0.seed_initial_state(&init_buf[..init_len])?;
    sess1.seed_initial_state(&init_buf[..init_len])?;

    let mut ch_0_to_1 = SimulatedNetChannel::new(latency);
    let mut ch_1_to_0 = SimulatedNetChannel::new(latency);
    let mut delivered = Vec::with_capacity(32);

    for t in 0..u64::from(frames) {
        // Each peer authors its own local player's input for tick `t`.
        let p0_in = input_source(&sim0, 0, t);
        let p1_in = input_source(&sim1, 1, t);

        let _ = sess0.submit_local_input(0, p0_in)?;
        let _ = sess1.submit_local_input(1, p1_in)?;

        ch_0_to_1.send(0, t, p0_in);
        ch_1_to_0.send(1, t, p1_in);

        ch_1_to_0.drain_ready(t, &mut delivered);
        for pkt in &delivered {
            let _ = sess0.receive_remote_input(pkt.player, pkt.tick, pkt.frame)?;
        }

        ch_0_to_1.drain_ready(t, &mut delivered);
        for pkt in &delivered {
            let _ = sess1.receive_remote_input(pkt.player, pkt.tick, pkt.frame)?;
        }

        let _ = sess0.step_with_sim(&mut sim0)?;
        let _ = sess1.step_with_sim(&mut sim1)?;
        truth.step_duel_tick(&[p0_in, p1_in])?;

        // Periodically exchange GRB1 SyncChecksum packets at confirmed ticks?
        // Actually we verify full convergence once in-flight packets are flushed below,
        // and we also exercise GRB1 packet encoding/decoding every 32 ticks on confirmed ticks
        // when latency == 0.
        if verify_sync && latency == 0 && t.is_multiple_of(32) {
            let pkt0 = sess0.build_sync_checksum()?.encode_array()?;
            let _ = sess1.verify_session_peer_checksum(&pkt0)?;
        }
    }

    // Flush remaining in-flight packets from the last `latency` frames and catch up
    // any pending misprediction rollbacks up to `current_tick == frames` without
    // advancing past `frames`.
    ch_1_to_0.drain_all(&mut delivered);
    for pkt in &delivered {
        let _ = sess0.receive_remote_input(pkt.player, pkt.tick, pkt.frame)?;
    }
    ch_0_to_1.drain_all(&mut delivered);
    for pkt in &delivered {
        let _ = sess1.receive_remote_input(pkt.player, pkt.tick, pkt.frame)?;
    }

    flush_pending_rollback(&mut sess0, &mut sim0)?;
    flush_pending_rollback(&mut sess1, &mut sim1)?;

    // Exchange 79-byte GRB1 SyncChecksum packets between Peer 0 and Peer 1!
    let mut pkt0_wire = [0_u8; SYNC_PACKET_WIRE_BYTES];
    let mut pkt1_wire = [0_u8; SYNC_PACKET_WIRE_BYTES];
    let _ = sess0.build_sync_checksum()?.encode_into(&mut pkt0_wire)?;
    let _ = sess1.build_sync_checksum()?.encode_into(&mut pkt1_wire)?;

    if verify_sync {
        let _ = sess0.verify_session_peer_checksum(&pkt1_wire)?;
        let _ = sess1.verify_session_peer_checksum(&pkt0_wire)?;
    }

    let h0 = sim0.state_sha256()?;
    let h1 = sim1.state_sha256()?;
    let ht = truth.state_sha256()?;

    let converged = h0 == h1 && h1 == ht;
    if verify_sync && !converged {
        return Err(RollbackHarnessError::Divergence(
            "peer0, peer1, and ground_truth state hashes did not converge",
        ));
    }

    let tel0 = sess0.telemetry();
    let tel1 = sess1.telemetry();

    Ok(RollbackReport {
        latency,
        frames: u64::from(frames),
        rollbacks: tel0.rollback_count.saturating_add(tel1.rollback_count),
        resim_frames: tel0
            .resimulated_frames_total
            .saturating_add(tel1.resimulated_frames_total),
        converged,
        peer0_sha256: h0,
        peer1_sha256: h1,
        ground_truth_sha256: ht,
        world: truth,
    })
}

/// Convenience wrapper running [`run_dual_peer_rollback`] with the built-in `--demo`
/// AI-vs-AI autopilot for both P1 and P2.
pub fn run_demo_rollback(
    assets: &VerifiedAssets,
    stage: u8,
    seed: u64,
    frames: u32,
    latency: u8,
    verify_sync: bool,
) -> Result<RollbackReport, RollbackHarnessError> {
    run_dual_peer_rollback(
        assets,
        stage,
        seed,
        frames,
        latency,
        verify_sync,
        |world, player_idx, _tick| decide_ai_input(world, player_idx),
    )
}

fn flush_pending_rollback(
    sess: &mut RollbackSession,
    sim: &mut DuelWorld,
) -> Result<(), RollbackHarnessError> {
    let mut state_buf = [0_u8; MAX_SIM_STATE_BYTES];
    let mut input_buf = [InputFrame::neutral(); 2];
    for _ in 0..DUEL_ROLLBACK_WINDOW {
        match sess.plan_resimulation() {
            RollbackAction::Advance { .. } => break,
            RollbackAction::RollbackAndResimulate {
                restore_tick,
                resim_steps,
                ..
            } => {
                let (len, _) = sess.load_checkpoint_into(restore_tick, &mut state_buf)?;
                sim.load_state(&state_buf[..len])?;
                for offset in 0..resim_steps {
                    let t = restore_tick + (offset as u64);
                    sess.resolve_inputs_for_tick(t, &mut input_buf)?;
                    sim.step_tick(t, &input_buf)?;
                    let post_len = sim.save_state(&mut state_buf)?;
                    let _ = sess.commit_resim_step(t, &state_buf[..post_len])?;
                }
            }
        }
    }
    Ok(())
}
