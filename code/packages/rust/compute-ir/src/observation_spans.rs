//! Bind caller-supplied observation identities to the placed graph they describe.

use std::collections::{BTreeMap, BTreeSet};
use std::{ptr, slice};

use crate::{ComputeGraph, ComputeIrError, ExecutorId, PlacedOp};

/// Which placed Compute steps a report claims to cover.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationCoverage {
    /// Every Compute has one owner. Packets have a completed disposition.
    Complete,
    /// A subset may be present, including failed and discarded packets.
    Diagnostic,
}

/// The caller's reported outcome of a recorded packet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PacketDisposition {
    /// Execution completed. A usable timing sample may be absent.
    Completed,
    /// The packet failed to execute successfully.
    Failed,
    /// The packet was discarded before execution.
    Discarded,
}

/// A caller-declared owner of one or more placed Compute indices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlacedObservation<'a> {
    /// One packet, with its actual member indices in placement order.
    Packet {
        executor: ExecutorId,
        op_indices: &'a [usize],
        disposition: PacketDisposition,
    },
    /// One Compute step reported as host-only by its executor.
    HostOnly {
        executor: ExecutorId,
        op_index: usize,
    },
    /// One Compute step reported as skipped by its executor.
    Skipped {
        executor: ExecutorId,
        op_index: usize,
    },
}

/// The first structural problem found when binding an observation report.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationSpanError {
    ObservedPlanMismatch,
    InvalidPlan(ComputeIrError),
    EmptyPacket {
        record_index: usize,
    },
    RecordOrder {
        previous_first: usize,
        first: usize,
    },
    PacketOrder {
        previous: usize,
        op_index: usize,
    },
    IndexOutOfRange {
        op_index: usize,
    },
    NotCompute {
        op_index: usize,
    },
    WrongExecutor {
        op_index: usize,
        expected: ExecutorId,
        actual: ExecutorId,
    },
    DuplicateCompute {
        op_index: usize,
    },
    InterleavedPackets {
        executor: ExecutorId,
        previous_last: usize,
        first: usize,
    },
    NonCompletedPacket {
        record_index: usize,
        disposition: PacketDisposition,
    },
    MissingCompute {
        op_index: usize,
    },
}

impl ComputeGraph {
    /// Verify exact plan binding and structural coverage of placed Compute steps.
    ///
    /// Supply records in ascending order of their first placed index, regardless
    /// of when their observations arrived. Each packet lists only its members.
    /// Different executors may have interleaved packet envelopes. A host-only or
    /// skipped step may occur in a packet gap. The caller supplies execution and
    /// timing evidence separately from this structural check.
    pub fn validate_observation_spans(
        &self,
        observed_plan: &Self,
        coverage: ObservationCoverage,
        records: &[PlacedObservation<'_>],
    ) -> Result<(), ObservationSpanError> {
        use ObservationSpanError as Error;

        if !ptr::eq(self, observed_plan) && self != observed_plan {
            return Err(Error::ObservedPlanMismatch);
        }
        self.validate().map_err(Error::InvalidPlan)?;

        let mut owned = BTreeSet::new();
        let mut packet_ends = BTreeMap::new();
        let mut previous_first = None;
        for (record_index, record) in records.iter().enumerate() {
            let (executor, members, packet) = match record {
                PlacedObservation::Packet {
                    executor,
                    op_indices,
                    disposition,
                } => (*executor, *op_indices, Some(*disposition)),
                PlacedObservation::HostOnly { executor, op_index }
                | PlacedObservation::Skipped { executor, op_index } => {
                    (*executor, slice::from_ref(op_index), None)
                }
            };
            let Some((&first, &last)) = members.first().zip(members.last()) else {
                return Err(Error::EmptyPacket { record_index });
            };
            if let Some(previous_first) = previous_first.filter(|&previous| previous >= first) {
                return Err(Error::RecordOrder {
                    previous_first,
                    first,
                });
            }
            previous_first = Some(first);

            // A record owns explicit members, so gaps in its extent do not
            // claim transfers, unrelated Compute, or any resource operation.
            let mut previous = None;
            for &op_index in members {
                if let Some(previous) = previous.filter(|&previous| previous >= op_index) {
                    return Err(Error::PacketOrder { previous, op_index });
                }
                previous = Some(op_index);
                let placed = self
                    .ops
                    .get(op_index)
                    .ok_or(Error::IndexOutOfRange { op_index })?;
                let PlacedOp::Compute {
                    executor: expected, ..
                } = placed
                else {
                    return Err(Error::NotCompute { op_index });
                };
                if *expected != executor {
                    return Err(Error::WrongExecutor {
                        op_index,
                        expected: *expected,
                        actual: executor,
                    });
                }
                if !owned.insert(op_index) {
                    return Err(Error::DuplicateCompute { op_index });
                }
            }
            if let Some(disposition) = packet {
                // Packet order is local to each executor. Two distinct lanes
                // can own disjoint Compute indices inside overlapping extents.
                if let Some(previous_last) = packet_ends
                    .insert(executor, last)
                    .filter(|&end| end >= first)
                {
                    return Err(Error::InterleavedPackets {
                        executor,
                        previous_last,
                        first,
                    });
                }
                if coverage == ObservationCoverage::Complete
                    && disposition != PacketDisposition::Completed
                {
                    return Err(Error::NonCompletedPacket {
                        record_index,
                        disposition,
                    });
                }
            }
        }

        if coverage == ObservationCoverage::Complete {
            for (op_index, op) in self.ops.iter().enumerate() {
                if op.is_compute() && !owned.contains(&op_index) {
                    return Err(Error::MissingCompute { op_index });
                }
            }
        }
        Ok(())
    }
}
