# PRN11 — `print-pool`: several printers, one set of jobs

| Field | Value |
|---|---|
| Crate | `print-pool` |
| Layer | L10, above [PRN09](PRN09-print-queue.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses PRN02, PRN09, EVT00, PLC01, PLC03 |
| Status | Build, wave I (milestone 3: priority ordering end to end across a pool) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

A deployment with several printers submits jobs to one shared lane. The pool
decides which device takes which job. Devices differ in media, capability, speed
and health, so hashing alone would not spread load evenly and would ignore all
four.

## Dependencies and capabilities

`print-queue`, `printer-model`, `event-hub`, `rendezvous-hash`,
`load-aware-choice`, `mono-clock`, `durable-queue` (`LaneId`). Dev: `fault-plan`, `test-bootstrap`.
`required_capabilities.json`: `"capabilities": []`; the hash function, random
source and clock are parameters.

## API

```rust
pub struct Member { pub key: DeviceKey, pub weight: u16 /* relative speed, >= 1 */ }
pub trait Eligibility {                 // injected: usually PRN08 `can_satisfy`
    fn eligible(&self, requirements: &[u8], ticket: &JobTicket, caps: &PrinterCapabilities) -> bool;
}
pub struct PoolConfig {
    pub shared_lane: LaneId,
    pub unhealthy_grace: Duration,      // default 30 s
    pub load_factor_per_mille: u32,     // default 1250, for bounded load
    pub max_members: u16,               // default 64
}
pub struct Pool<H: Fn(&[u8]) -> u64, E: Eligibility> { .. }
impl<..> Pool<H, E> {
    pub fn add(&mut self, m: Member) -> Result<(), PoolError<()>>;
    pub fn remove(&mut self, key: &DeviceKey) -> Result<(), PoolError<()>>;
    pub fn observe(&mut self, event: &PrintEvent, at: Ticks);             // health from the hub
    /// Moves at most one job from the shared lane to a device lane.
    pub fn assign<Q: PoolLane>(&mut self, queue: &mut Q, at: Ticks)
        -> Result<Option<Assignment>, PoolError<Q::Error>>;
}
pub struct Assignment { pub job: JobKey, pub device: DeviceKey, pub reason: Choice }
pub enum Choice { OnlyEligible, LeastLoaded, Affinity { rank: u8 } }
pub enum PoolError<E> { Duplicate, Unknown, Full, Queue(E) }
```

The pool reaches the queue only through PRN09's `PoolLane`: `lane_of`,
`lane_load`, `ready_in`, `claim_shared`, `assign_claimed`, `release_claimed`,
`return_to_shared` and `report_held`. `Eligibility` reads `requirements` and
`ticket` from the `JobView`.

Per-device `Worker`s (PRN09) do the printing; the pool only moves jobs.
`observe` takes hub events; after `Lagged` the caller re-feeds retained state.

## Filters, applied in order

1. **Capability and media**: `Eligibility` with the device's capabilities and
   loaded media.
2. **Health**: connected, state not `Stopped` and not `Unknown`, no error reason.
3. **Lane** (`lane_load`): not `blocked`, not `at_unconfirmed_limit`, and
   `ready + active == 0` (depth 1).

A job with no eligible device stays in the shared lane (found with `ready_in`)
and is reported once with `report_held`.

## Selection

- **Late binding.** Nothing is bound to a device until that device is free.
  Jobs are offered in the shared lane's own order (DQ03 policy); the pool takes
  the first one a free device can print: `claim_shared` with an `accept`
  predicate, then `assign_claimed` to the chosen member (or `release_claimed`).
  Nothing is sent while it is claimed, and a crash between the records leaves the job `Ready` in one
  lane. So an urgent job goes to the first free capable
  device. An urgent job that no free device can print does not block others.
- Several devices free: PLC03 `least_loaded` over outstanding work and weight;
  ties by PLC01 rendezvous rank of the job key. A member's `MemberId` is derived
  from its `DeviceKey` by the injected hash, so it does not depend on the order
  of registration; a collision is refused at `add`.
- **Affinity** (a keyed batch that should stay on one device): the
  `rendezvous-hash` `rank` of the affinity key, passed through `bounded_load`
  with `load_factor_per_mille`, so one busy key cannot swamp a
  member. Affinity is a preference; an ineligible first choice is skipped. Order
  within a batch is kept only while the batch stays on one member.

`consistent-hash-ring` and `jump-hash` are not used here: pools are small, and
the rendezvous ranking doubles as the failover order.

## Failover

| Job state on a member that becomes unhealthy | Action |
|---|---|
| assigned, `Ready` (also held, or released from `Claimed`) | `return_to_shared` after `unhealthy_grace` |
| `Started`, `InDoubt` | **pinned. Never moved automatically** |
| awaiting confirmation | stays; it is off the device and needs a person or a scan |
| `resolve(Retry)` or `NotPrinted{reprint}` | DQ02 returns it to `Ready` in the device lane; the pool calls `return_to_shared` |

A member that returns with an in-doubt job takes no new work until it is
resolved. The program makes membership changes with `add` and
`remove`. Explicit `Target::Device` jobs are never moved (`return_to_shared`
refuses them).

## Fake

`ScriptedDevice` members (PRN02) with scripted health changes, `MemoryMedium`,
a table-driven `Eligibility`, `SimClock`.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| PL-P1 | a job is only ever assigned to an eligible, healthy, unblocked member | filters on capability only |
| PL-P2 | no `Started` or `InDoubt` job changes lanes without a resolve | moves all jobs off a dead device |
| PL-P3 | every eligible job is assigned within a bounded number of `assign` calls while a capable member stays free | head job blocks the lane |
| PL-P4 | with equal members and equal jobs, assigned counts differ by at most one | always picks the first member |
| PL-P5 | the free device receives the first job, in lane order, that it can print | picks FIFO, ignoring order |
| PL-P6 | adding or removing a member changes only affinity choices whose top rank was that member | rehashes by member index |

E4: membership, health and job sequences from bytes (10,000 iterations, 4 KiB,
2 MiB). Hostile: zero members, 64 members all ineligible, flapping health,
weight 0 rejected. Proof candidate: the filter predicate and failover table
(exhaustive). Coverage 95%.
