//! Shared logical memory domains layered on the placement analysis.

use crate::{ExecutorId, PlacementScore, PlacementScoreError};
use std::collections::BTreeMap;

/// A caller-assigned memory group. Its namespace is separate from executor IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryDomainId(pub u32);

/// The combined logical footprint of a domain in the serial schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryDomainFootprint {
    /// Bytes live before the first operation.
    pub ingress_bytes: u64,
    /// Maximum sum of live bytes at one point in the schedule.
    pub peak_live_bytes: u64,
    /// First operation reaching the peak, or None when already at ingress.
    pub peak_at_op: Option<usize>,
    /// Bytes still live after the schedule.
    pub end_live_bytes: u64,
}

/// Ordinary placement telemetry together with caller-selected domain peaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryDomainScore {
    pub placement: PlacementScore,
    pub domains: BTreeMap<MemoryDomainId, MemoryDomainFootprint>,
}

/// A placement, domain footprint, or capacity limit could not be accepted.
#[derive(Clone, Debug)]
pub enum MemoryDomainError {
    Placement(PlacementScoreError),
    LiveBytesOverflow {
        domain: MemoryDomainId,
        peak_at_op: Option<usize>,
    },
    UnknownDomain {
        domain: MemoryDomainId,
    },
    BudgetExceeded {
        domain: MemoryDomainId,
        required_peak_bytes: u64,
        available_bytes: u64,
    },
}

impl MemoryDomainScore {
    /// Check inclusive logical byte limits for the supplied domains.
    /// Omitted domains have no limit. Checks do not reserve memory.
    pub fn check_budgets(
        &self,
        available_bytes: &BTreeMap<MemoryDomainId, u64>,
    ) -> Result<(), MemoryDomainError> {
        if let Some(&domain) = available_bytes
            .keys()
            .find(|id| !self.domains.contains_key(id))
        {
            return Err(MemoryDomainError::UnknownDomain { domain });
        }
        for (&domain, &available_bytes) in available_bytes {
            let required_peak_bytes = self.domains[&domain].peak_live_bytes;
            if required_peak_bytes > available_bytes {
                return Err(MemoryDomainError::BudgetExceeded {
                    domain,
                    required_peak_bytes,
                    available_bytes,
                });
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Counters {
    ingress: u128,
    live: u128,
    peak: u128,
    peak_at_op: Option<usize>,
}

pub(crate) struct DomainLedger<'a> {
    membership: Option<&'a BTreeMap<ExecutorId, MemoryDomainId>>,
    domains: BTreeMap<MemoryDomainId, Counters>,
}

impl<'a> DomainLedger<'a> {
    pub(crate) fn new(membership: Option<&'a BTreeMap<ExecutorId, MemoryDomainId>>) -> Self {
        let mut domains = BTreeMap::new();
        if let Some(members) = membership {
            for &domain in members.values() {
                domains.entry(domain).or_default();
            }
        }
        Self {
            membership,
            domains,
        }
    }

    pub(crate) fn allocate(&mut self, executor: ExecutorId, bytes: u64, op_index: Option<usize>) {
        if let Some(counters) = self.counter(executor) {
            // One contribution for each distinct live allocation. On supported
            // targets the number of allocation records fits usize (at most 64
            // bits), and each extent fits u64, so the wide sum is exact.
            counters.live += u128::from(bytes);
            if op_index.is_none() {
                counters.ingress = counters.live;
            }
            if counters.live > counters.peak {
                counters.peak = counters.live;
                counters.peak_at_op = op_index;
            }
        }
    }

    pub(crate) fn free(&mut self, executor: ExecutorId, bytes: u64) {
        if let Some(counters) = self.counter(executor) {
            // The placement ledger has removed this exact prior allocation.
            counters.live -= u128::from(bytes);
        }
    }

    fn counter(&mut self, executor: ExecutorId) -> Option<&mut Counters> {
        let domain = self.membership?.get(&executor)?;
        self.domains.get_mut(domain)
    }

    pub(crate) fn finish(
        self,
    ) -> Result<BTreeMap<MemoryDomainId, MemoryDomainFootprint>, MemoryDomainError> {
        self.domains
            .into_iter()
            .map(|(domain, counters)| {
                let peak_live_bytes = u64::try_from(counters.peak).map_err(|_| {
                    MemoryDomainError::LiveBytesOverflow {
                        domain,
                        peak_at_op: counters.peak_at_op,
                    }
                })?;
                // Both end and ingress totals are at most the reported peak.
                Ok((
                    domain,
                    MemoryDomainFootprint {
                        ingress_bytes: counters.ingress as u64,
                        peak_live_bytes,
                        peak_at_op: counters.peak_at_op,
                        end_live_bytes: counters.live as u64,
                    },
                ))
            })
            .collect()
    }
}
