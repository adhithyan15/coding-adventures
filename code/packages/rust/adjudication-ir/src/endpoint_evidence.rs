//! Warrant-projection shims for the edge endpoint-constraint table.
//!
//! [`relation_endpoint_constraints`](crate::relation_endpoint_constraints)
//! is the closed relation matrix (33 closed relations plus the escape
//! hatch) that decides which node kinds an edge relation accepts at each
//! end. It takes rich enums, which the Warrant
//! type vocabulary cannot express, so this module projects it onto byte
//! discriminants: relations 0–33 in declaration order (closed set, then
//! `DomainSpecific`), kinds 0–17 in declaration order.
//!
//! The shims call the real table — they never re-implement it — so the
//! existing suite proves the projection is behavior-preserving. Twin
//! shape (see adj-lang `resolve_evidence`): the bare twin returns bits
//! with a sentinel for out-of-range discriminants, the `Result` twin
//! carries the error claims. Warrant `errors=` accepts only unit-like
//! variants, hence [`EndpointError`].
//!
//! Discriminant 33 (`DomainSpecific`) decodes with a placeholder name.
//! The table arm is name-agnostic (`DomainSpecific(_) => (any, any)`),
//! the placeholder never escapes (shims return bits), and a unit test
//! pins that any name yields the same bits.

use crate::{EdgeRelation, NodeKind};

/// Unit-like projection of discriminant errors for Warrant `errors=`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointError {
    /// Relation discriminant out of range (valid: 0–33).
    BadRelation,
    /// Kind discriminant out of range (valid: 0–17).
    BadKind,
}

/// Sentinel the bare twin returns for out-of-range discriminants.
/// Real results only ever set bits 0–1, so this cannot collide.
pub const ENDPOINT_SENTINEL: u8 = 0xFF;

/// Number of valid relation discriminants (0–33).
pub const RELATION_COUNT: u8 = 34;
/// Number of valid kind discriminants (0–17).
pub const KIND_COUNT: u8 = 18;

/// Decode a relation discriminant in declaration order.
fn decode_relation(discriminant: u8) -> Option<EdgeRelation> {
    Some(match discriminant {
        0 => EdgeRelation::Contains,
        1 => EdgeRelation::Precedes,
        2 => EdgeRelation::Heading,
        3 => EdgeRelation::Mentions,
        4 => EdgeRelation::SameAs,
        5 => EdgeRelation::Refers,
        6 => EdgeRelation::Excepts,
        7 => EdgeRelation::Refines,
        8 => EdgeRelation::Generalizes,
        9 => EdgeRelation::Supersedes,
        10 => EdgeRelation::Restricts,
        11 => EdgeRelation::AppliesTo,
        12 => EdgeRelation::AppliesWhen,
        13 => EdgeRelation::Concludes,
        14 => EdgeRelation::DerivedFrom,
        15 => EdgeRelation::JustifiedBy,
        16 => EdgeRelation::ElicitedFrom,
        17 => EdgeRelation::RowOf,
        18 => EdgeRelation::ColumnOf,
        19 => EdgeRelation::HeaderOf,
        20 => EdgeRelation::CellOf,
        21 => EdgeRelation::Before,
        22 => EdgeRelation::After,
        23 => EdgeRelation::During,
        24 => EdgeRelation::EffectiveAt,
        25 => EdgeRelation::SupersededAt,
        26 => EdgeRelation::ConflictsWith,
        27 => EdgeRelation::Confirms,
        28 => EdgeRelation::DependsOn,
        29 => EdgeRelation::Defines,
        30 => EdgeRelation::Restates,
        31 => EdgeRelation::Cites,
        32 => EdgeRelation::Clarifies,
        // Name-agnostic arm; the placeholder never escapes.
        33 => EdgeRelation::DomainSpecific(String::from("warrant-probe")),
        _ => return None,
    })
}

/// Decode a kind discriminant in declaration order.
fn decode_kind(discriminant: u8) -> Option<NodeKind> {
    Some(match discriminant {
        0 => NodeKind::Fact,
        1 => NodeKind::Query,
        2 => NodeKind::Uncertainty,
        3 => NodeKind::Rule,
        4 => NodeKind::Exception,
        5 => NodeKind::Discarded,
        6 => NodeKind::Section,
        7 => NodeKind::Entity,
        8 => NodeKind::Document,
        9 => NodeKind::Sentence,
        10 => NodeKind::Phrase,
        11 => NodeKind::Question,
        12 => NodeKind::Quantity,
        13 => NodeKind::Polarity,
        14 => NodeKind::Predicate,
        15 => NodeKind::Comparator,
        16 => NodeKind::TimeRef,
        17 => NodeKind::Modifier,
        _ => return None,
    })
}

/// Endpoint-constraint bits for one (relation, kind) pair: bit 0 is
/// allow-source, bit 1 is allow-target. Returns [`ENDPOINT_SENTINEL`]
/// when either discriminant is out of range.
pub fn endpoint_bits(relation: u8, kind: u8) -> u8 {
    let (Some(rel), Some(k)) = (decode_relation(relation), decode_kind(kind)) else {
        return ENDPOINT_SENTINEL;
    };
    let (allow_source, allow_target) = crate::relation_endpoint_constraints(&rel);
    (u8::from(allow_source(k))) | (u8::from(allow_target(k)) << 1)
}

/// `Result` twin of [`endpoint_bits`]: same bits on success, a unit-like
/// [`EndpointError`] naming the bad discriminant on failure. The relation
/// is checked first.
pub fn try_endpoint_bits(relation: u8, kind: u8) -> Result<u8, EndpointError> {
    let rel = decode_relation(relation).ok_or(EndpointError::BadRelation)?;
    let k = decode_kind(kind).ok_or(EndpointError::BadKind)?;
    let (allow_source, allow_target) = crate::relation_endpoint_constraints(&rel);
    Ok((u8::from(allow_source(k))) | (u8::from(allow_target(k)) << 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_has_no_sentinels_and_twins_agree() {
        for relation in 0..RELATION_COUNT {
            for kind in 0..KIND_COUNT {
                let bare = endpoint_bits(relation, kind);
                assert_ne!(bare, ENDPOINT_SENTINEL, "sentinel at ({relation}, {kind})");
                assert_eq!(try_endpoint_bits(relation, kind), Ok(bare));
            }
        }
    }

    #[test]
    fn spot_intents_match_the_table() {
        // Contains: Section source, anything target.
        assert_eq!(endpoint_bits(0, 6), 0b11);
        assert_eq!(endpoint_bits(0, 0), 0b10);
        // SameAs: Entity both ends.
        assert_eq!(endpoint_bits(4, 7), 0b11);
        assert_eq!(endpoint_bits(4, 0), 0b00);
        // Excepts: Exception source, Rule target.
        assert_eq!(endpoint_bits(6, 4), 0b01);
        assert_eq!(endpoint_bits(6, 3), 0b10);
        // Refers / Clarifies / DomainSpecific: anything both ends.
        assert_eq!(endpoint_bits(5, 17), 0b11);
        assert_eq!(endpoint_bits(32, 0), 0b11);
        assert_eq!(endpoint_bits(33, 11), 0b11);
        // DerivedFrom: Fact both ends.
        assert_eq!(endpoint_bits(14, 0), 0b11);
        assert_eq!(endpoint_bits(14, 3), 0b00);
    }

    #[test]
    fn domain_specific_name_does_not_matter() {
        for kind in 0..KIND_COUNT {
            let via_shim = endpoint_bits(33, kind);
            let (allow_source, allow_target) = crate::relation_endpoint_constraints(
                &EdgeRelation::DomainSpecific(String::from("any-other-name")),
            );
            let k = decode_kind(kind).unwrap();
            let direct = (u8::from(allow_source(k))) | (u8::from(allow_target(k)) << 1);
            assert_eq!(via_shim, direct);
        }
    }

    #[test]
    fn out_of_range_yields_sentinel_and_errors() {
        // Exhaustive over both axes (65,536 pairs, milliseconds): no
        // sampling left in the Result twin's error path. Relation is
        // checked first when both are bad.
        for relation in 0..=u8::MAX {
            for kind in 0..=u8::MAX {
                let bad_relation = relation >= RELATION_COUNT;
                let bad_kind = kind >= KIND_COUNT;
                if !bad_relation && !bad_kind {
                    continue;
                }
                assert_eq!(
                    endpoint_bits(relation, kind),
                    ENDPOINT_SENTINEL,
                    "missing sentinel at ({relation}, {kind})"
                );
                let expected = if bad_relation {
                    Err(EndpointError::BadRelation)
                } else {
                    Err(EndpointError::BadKind)
                };
                assert_eq!(try_endpoint_bits(relation, kind), expected);
            }
        }
    }
}
