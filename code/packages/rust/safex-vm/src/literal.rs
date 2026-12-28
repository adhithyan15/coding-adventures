//! # K1 scalar execution: keep the reference event order
//!
//! No thread lists are needed for one capture-free literal. The logical model
//! remains the reference model: workspace, start assertion, live-thread check,
//! decode/work pairs, end assertion and Match. Providers never run here.
use crate::cpu_blocks::{self, CpuBulkOptions};
use crate::error::{MatchError, MatchResource};
use crate::execution::ExecutionBackend;
use crate::limits::Limits;
use crate::plan::BulkPlan;
use crate::program::Program;
use crate::vm::{workspace_bytes, Found, Meters};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    Sound,
    #[cfg(test)]
    ReversedCharges,
    #[cfg(test)]
    MissingEnd,
    #[cfg(test)]
    MissingLiveCheck,
    #[cfg(test)]
    IgnoreBlockMismatch,
    #[cfg(test)]
    BlockWithoutBudget,
    #[cfg(test)]
    FoldHighBit,
}

pub(crate) fn run(
    plan: &BulkPlan,
    program: &Program,
    text: &str,
    limits: &Limits,
    meters: &mut Meters,
    options: CpuBulkOptions,
) -> Result<Option<Found>, MatchError> {
    run_rule(plan, program, text, limits, meters, Rule::Sound, options)
}

fn run_rule(
    plan: &BulkPlan,
    program: &Program,
    text: &str,
    limits: &Limits,
    meters: &mut Meters,
    _rule: Rule,
    options: CpuBulkOptions,
) -> Result<Option<Found>, MatchError> {
    meters.execution.enter(ExecutionBackend::Bulk);
    let needed = workspace_bytes(program)
        .filter(|&n| n <= limits.max_vm_workspace_bytes)
        .ok_or(MatchError::LimitExceeded {
            resource: MatchResource::WorkspaceBytes,
            limit: limits.max_vm_workspace_bytes,
        })?;
    meters.usage.workspace_bytes = needed;
    meters.charge(1)?;
    #[cfg(test)]
    let check_live = _rule != Rule::MissingLiveCheck;
    #[cfg(not(test))]
    let check_live = true;
    if check_live && limits.max_live_threads == 0 {
        return Err(MatchError::LimitExceeded {
            resource: MatchResource::LiveThreads,
            limit: 0,
        });
    }
    meters.usage.peak_threads = 1;
    let literal = plan.literal();
    if !meters.requires_usage() && literal.len() != text.len() {
        // Workspace, start and live admission have already run in their
        // reference order. N reads plus end/Match are the remaining complete
        // upper bound. This uses the actual call-wide meter, including a
        // narrower caller budget, without a second plan/backend inspection.
        let room = u64::try_from(literal.len())
            .ok()
            .is_some_and(|positions| meters.can_pass_with_tail(positions, 1, 2));
        #[cfg(test)]
        let room = room || meters.length_rule == crate::checked::LengthRule::IgnoreFuel;
        if room {
            meters.execution.reject_length();
            #[cfg(test)]
            if meters.length_rule == crate::checked::LengthRule::MisreportKernel {
                // Metadata-only fault; the native kernel is not invoked.
                meters.execution.cpu_block(cpu_blocks::KERNEL_ID);
            }
            return Ok(None);
        }
    }
    let mut at = 0;
    if options.allow_blocks {
        while literal.len() - at >= 16 && text.len() - at >= 16 {
            let room = meters.can_pass(16, 1);
            #[cfg(test)]
            let room = room || _rule == Rule::BlockWithoutBudget;
            if !room {
                break;
            }
            // Both loads are bounded byte slices, even across a multibyte
            // input scalar. Only an all-ASCII equal block advances `at`.
            let input = text.as_bytes()[at..at + 16]
                .try_into()
                .map_err(|_| MatchError::Invariant)?;
            let expected = literal[at..at + 16]
                .try_into()
                .map_err(|_| MatchError::Invariant)?;
            let mask = cpu_blocks::mismatch_mask16(input, expected);
            meters.execution.cpu_block(cpu_blocks::KERNEL_ID);
            #[cfg(test)]
            let mask = if _rule == Rule::IgnoreBlockMismatch {
                0
            } else {
                mask
            };
            let consumed = if mask == 0 {
                16
            } else {
                u64::from(mask.trailing_zeros()) + 1
            };
            // The complete 16-scalar upper bound was admitted. The first
            // mismatch is preceded only by matching ASCII bytes, hence costs
            // one scalar even if its UTF-8 encoding spans the block boundary.
            if !meters.pass(consumed, 1) {
                return Err(MatchError::Invariant);
            }
            if mask != 0 {
                return Ok(None);
            }
            at += 16;
        }
    }
    for &expected in &literal[at..] {
        if at == text.len() {
            return Ok(None);
        }
        #[cfg(test)]
        if _rule == Rule::ReversedCharges {
            meters.charge(1)?;
            meters.decode()?;
        } else {
            meters.decode()?;
            meters.charge(1)?;
        }
        #[cfg(not(test))]
        {
            meters.decode()?;
            meters.charge(1)?;
        }
        // Every previous equal byte is ASCII, so `at` is a scalar boundary.
        // A multibyte leading byte cannot equal an ASCII expected byte. There
        // is no need to decode its continuation bytes or advance into them.
        // Read input only after both logical fuel events have been admitted.
        let byte = *text.as_bytes().get(at).ok_or(MatchError::Invariant)?;
        #[cfg(test)]
        let byte = if _rule == Rule::FoldHighBit {
            byte & 0x7f
        } else {
            byte
        };
        meters.execution.scalar_test();
        if byte != expected {
            return Ok(None);
        }
        // A matching scalar is ASCII, so the next byte is a UTF-8 boundary.
        at += 1;
    }
    #[cfg(test)]
    if _rule == Rule::MissingEnd {
        meters.charge(1)?;
        return Ok(Some(Found::uncaptured(0, at)));
    }
    meters.charge(1)?;
    if at != text.len() {
        return Ok(None);
    }
    meters.charge(1)?;
    Ok(Some(Found::uncaptured(0, at)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CheckedPattern, ExecutionMode, Extent, Ir, Match, PlanLimits, Usage};

    fn pair(text: &str) -> (CheckedPattern, CheckedPattern) {
        let mut ir = Ir::new();
        let root = ir.literal(text);
        let reference =
            CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default())
                .unwrap();
        let mut bulk = reference.with_limits(reference.limits());
        bulk.prepare_bulk_plan(PlanLimits::default()).unwrap();
        bulk.set_execution_mode(ExecutionMode::BulkRequired)
            .unwrap();
        (reference, bulk)
    }

    #[test]
    fn ascii_comparisons_cover_every_valid_utf8_leading_region() {
        let mut texts: Vec<String> = (0..=127).map(|b| char::from(b).to_string()).collect();
        // One valid representative for each possible multibyte leading byte:
        // C2..DF, E0..EF and F0..F4. No surrogate is constructed.
        let codes = (0x80..0x800)
            .step_by(64)
            .chain(std::iter::once(0x800))
            .chain((1..16).map(|n| n << 12))
            .chain([0x10000, 0x40000, 0x80000, 0xc0000, 0x100000]);
        let mut leading = [false; 256];
        for code in codes {
            let text = char::from_u32(code).unwrap().to_string();
            leading[usize::from(text.as_bytes()[0])] = true;
            texts.push(text);
        }
        assert!(leading[0xc2..=0xf4].iter().all(|&seen| seen));
        assert_eq!(leading.iter().filter(|&&seen| seen).count(), 51);
        assert_eq!(texts.len(), 179);
        for byte in 0..=127 {
            let literal = char::from(byte).to_string();
            let (reference, bulk) = pair(&literal);
            let workspace = reference.find_reported("").usage.workspace_bytes;
            for text in &texts {
                for limits in [
                    Limits::default(),
                    Limits {
                        max_match_steps: 1,
                        ..Limits::default()
                    },
                    Limits {
                        max_match_steps: 2,
                        ..Limits::default()
                    },
                    Limits {
                        max_decode_steps: 0,
                        ..Limits::default()
                    },
                ] {
                    check(&literal, text, limits, &reference, &bulk, workspace);
                }
            }
        }
    }

    #[test]
    fn negative_control_high_bit_folding_changes_results_and_error_prefixes() {
        let text = "\u{1000}"; // E1 80 80: masking would falsely read a, NUL, NUL.
        let run = |literal: &str, limits: Limits, rule: Rule| {
            let (reference, _) = pair(literal);
            let plan = crate::plan::prepare(
                reference.program(),
                PlanLimits::default(),
                &crate::DefaultPlanBuilder,
                &mut crate::VecPlanStorage,
            )
            .unwrap();
            let mut meters = Meters::new(&limits, false);
            let answer = run_rule(
                &plan,
                reference.program(),
                text,
                &limits,
                &mut meters,
                rule,
                CpuBulkOptions::default(),
            )
            .map(|found| found.map(|one| one.start..one.end));
            (answer, meters.usage)
        };
        let sound = run("a\0\0", Limits::default(), Rule::Sound);
        let bad = run("a\0\0", Limits::default(), Rule::FoldHighBit);
        assert_eq!(sound.0, Ok(None));
        assert_eq!(bad.0, Ok(Some(0..3)));
        let tight = Limits {
            max_match_steps: 2,
            ..Limits::default()
        };
        let sound = run("a", tight, Rule::Sound);
        let bad = run("a", tight, Rule::FoldHighBit);
        assert_eq!(sound.0, Ok(None));
        assert!(matches!(
            bad.0,
            Err(MatchError::LimitExceeded {
                resource: MatchResource::MatchSteps,
                limit: 2
            })
        ));
    }

    /// Finite event model: derive how many scalars are tested independently of
    /// billing, then interpret a fixed event list with ordinary integer bounds.
    /// Workspace is supplied from the separately qualified reference size model.
    fn model(
        literal: &str,
        text: &str,
        limits: Limits,
        workspace: u64,
    ) -> (Result<Option<Match>, MatchError>, Usage) {
        fn limit(resource: MatchResource, bound: u64) -> MatchError {
            MatchError::LimitExceeded {
                resource,
                limit: bound,
            }
        }
        fn one(used: &mut u64, bound: u64, resource: MatchResource) -> Result<(), MatchError> {
            if *used >= bound {
                return Err(limit(resource, bound));
            }
            *used += 1;
            Ok(())
        }
        let mut usage = Usage::default();
        let result = (|| {
            if text.len() > limits.max_input_bytes {
                return Err(limit(
                    MatchResource::InputBytes,
                    limits.max_input_bytes as u64,
                ));
            }
            if workspace > limits.max_vm_workspace_bytes {
                return Err(limit(
                    MatchResource::WorkspaceBytes,
                    limits.max_vm_workspace_bytes,
                ));
            }
            usage.workspace_bytes = workspace;
            one(
                &mut usage.steps,
                limits.max_match_steps,
                MatchResource::MatchSteps,
            )?;
            if limits.max_live_threads == 0 {
                return Err(limit(MatchResource::LiveThreads, 0));
            }
            usage.peak_threads = 1;
            let prefix = literal
                .chars()
                .zip(text.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let tested = if prefix == literal.len() || prefix == text.chars().count() {
                prefix
            } else {
                prefix + 1
            };
            for _ in 0..tested {
                one(
                    &mut usage.decode_steps,
                    limits.max_decode_steps,
                    MatchResource::DecodeSteps,
                )?;
                one(
                    &mut usage.steps,
                    limits.max_match_steps,
                    MatchResource::MatchSteps,
                )?;
            }
            if text.starts_with(literal) {
                one(
                    &mut usage.steps,
                    limits.max_match_steps,
                    MatchResource::MatchSteps,
                )?;
                if text == literal {
                    one(
                        &mut usage.steps,
                        limits.max_match_steps,
                        MatchResource::MatchSteps,
                    )?;
                    if std::mem::size_of::<Match>() > limits.max_result_bytes {
                        return Err(limit(
                            MatchResource::ResultBytes,
                            limits.max_result_bytes as u64,
                        ));
                    }
                    return Ok(Some(Match {
                        span: 0..text.len(),
                        captures: Vec::new(),
                    }));
                }
            }
            Ok(None)
        })();
        (result, usage)
    }

    fn words(alphabet: &[char], max: usize) -> Vec<String> {
        let mut out = vec![String::new()];
        let mut frontier = out.clone();
        for _ in 0..max {
            let mut next = Vec::new();
            for word in &frontier {
                for &c in alphabet {
                    let mut value = word.clone();
                    value.push(c);
                    next.push(value);
                }
            }
            out.extend(next.iter().cloned());
            frontier = next;
        }
        out
    }

    fn check(
        literal: &str,
        text: &str,
        limits: Limits,
        reference: &CheckedPattern,
        bulk: &CheckedPattern,
        workspace: u64,
    ) {
        let expected = reference.with_limits(limits).find_reported(text);
        let got = bulk.with_limits(limits).find_reported(text);
        let modelled = model(literal, text, limits, workspace);
        assert_eq!(
            (&got.result, got.usage),
            (&expected.result, expected.usage),
            "{literal:?}/{text:?} {limits:?}"
        );
        assert_eq!(
            (&got.result, got.usage),
            (&modelled.0, modelled.1),
            "event model {literal:?}/{text:?} {limits:?}"
        );
        let mut blocked = bulk.with_limits(limits);
        blocked.set_cpu_bulk_options(CpuBulkOptions { allow_blocks: true });
        let blocked = blocked.with_limits(limits);
        assert!(blocked.cpu_bulk_options().allow_blocks);
        let block_run = blocked.find_reported(text);
        assert_eq!(
            (&block_run.result, block_run.usage),
            (&modelled.0, modelled.1),
            "blocked event model {literal:?}/{text:?} {limits:?}"
        );
        let cannot_enter = text.len() > limits.max_input_bytes
            || workspace > limits.max_vm_workspace_bytes
            || limits.max_live_threads == 0
            || limits.max_match_steps < 17
            || limits.max_decode_steps < 16
            || literal.len() < 16
            || text.len() < 16;
        if cannot_enter {
            assert_eq!(block_run.execution.cpu_block_calls(), 0);
        } else {
            assert!(block_run.execution.cpu_block_calls() > 0);
        }
        let reference_yes = reference.with_limits(limits).is_match_reported(text);
        let bulk_yes = bulk.with_limits(limits).is_match_reported(text);
        assert_eq!(
            (&bulk_yes.result, bulk_yes.usage),
            (&reference_yes.result, reference_yes.usage)
        );
        let blocked_yes = blocked.is_match_reported(text);
        assert_eq!(
            (&blocked_yes.result, blocked_yes.usage),
            (&reference_yes.result, reference_yes.usage)
        );
        // Outcome-only queries may skip a proved negative prefix walk, but
        // must keep the independent event model's result and first error.
        for pattern in [
            reference.with_limits(limits),
            bulk.with_limits(limits),
            blocked,
        ] {
            // Each statically selected legacy receipt must keep the same
            // successful counters. Errors expose no Usage through these APIs,
            // but their exact type and first failing resource still matter.
            let expected_find = modelled.0.clone().map(|found| (found, modelled.1));
            assert_eq!(pattern.find_with_usage(text), expected_find);
            let expected_yes = reference_yes
                .result
                .clone()
                .map(|yes| (yes, reference_yes.usage));
            assert_eq!(pattern.is_match_with_usage(text), expected_yes);
            // The internal operation wrappers attenuate a caller's work budget.
            // Derive their independent model from min(caller, wrapper), keeping
            // the original pattern limits unchanged for the remaining calls.
            for steps in [0, 1, limits.max_match_steps.saturating_sub(1), u64::MAX] {
                let narrowed = Limits {
                    max_match_steps: limits.max_match_steps.min(steps),
                    ..limits
                };
                let (found, usage) = model(literal, text, narrowed, workspace);
                assert_eq!(
                    pattern.find_within(text, steps),
                    found.map(|one| (one, usage))
                );
                // Boolean matching has no result-materialization allocation.
                let boolean_limits = Limits {
                    max_result_bytes: usize::MAX,
                    ..narrowed
                };
                let (found, usage) = model(literal, text, boolean_limits, workspace);
                assert_eq!(
                    pattern.is_match_within(text, steps),
                    found.map(|one| (one.is_some(), usage))
                );
            }
            let observed = pattern.find_observed(text);
            assert_eq!(
                observed.result, modelled.0,
                "outcome-only {literal:?}/{text:?} {limits:?}"
            );
            assert_eq!(pattern.find(text), modelled.0);
            let boolean = pattern.is_match_observed(text);
            assert_eq!(boolean.result, reference_yes.result);
            assert_eq!(pattern.is_match(text), reference_yes.result);
            if observed.execution.bulk_length_rejected() {
                assert_eq!(observed.result, Ok(None));
                assert_eq!(observed.execution.backend(), Some(ExecutionBackend::Bulk));
                assert_eq!(observed.execution.cpu_block_calls(), 0);
                assert_eq!(observed.execution.cpu_block_kernel_id(), None);
                assert_eq!(observed.execution.bulk_scalar_tests(), 0);
            } else {
                assert_eq!(observed.execution, pattern.find_reported(text).execution);
            }
        }
    }

    #[test]
    fn exhaustive_small_literals_inputs_and_resource_boundaries_match_the_event_model() {
        let texts = words(&['a', 'b', 'é'], 4);
        for literal in words(&['a', 'b'], 3).into_iter().filter(|s| !s.is_empty()) {
            let (reference, bulk) = pair(&literal);
            let workspace = reference.find_reported("").usage.workspace_bytes;
            for text in &texts {
                check(
                    &literal,
                    text,
                    Limits::default(),
                    &reference,
                    &bulk,
                    workspace,
                );
            }
        }
        for literal in ["a", "ab", "aba"] {
            let (reference, bulk) = pair(literal);
            let workspace = reference.find_reported("").usage.workspace_bytes;
            for text in ["", "a", "ab", "aba", "abab", "é", "aé", "abé"] {
                for work in 0..=8 {
                    for decode in 0..=5 {
                        for live in 0..=1 {
                            check(
                                literal,
                                text,
                                Limits {
                                    max_match_steps: work,
                                    max_decode_steps: decode,
                                    max_live_threads: live,
                                    ..Limits::default()
                                },
                                &reference,
                                &bulk,
                                workspace,
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn workspace_input_and_result_limits_keep_their_priority() {
        let (reference, bulk) = pair("ab");
        let workspace = reference.find_reported("").usage.workspace_bytes;
        let output = std::mem::size_of::<Match>();
        for text in ["", "a", "ab", "abc", "é"] {
            for space in [0, workspace - 1, workspace, workspace + 1] {
                for input in [0, 1, 2, 8] {
                    for result in [0, output - 1, output, output + 1] {
                        check(
                            "ab",
                            text,
                            Limits {
                                max_vm_workspace_bytes: space,
                                max_input_bytes: input,
                                max_result_bytes: result,
                                ..Limits::default()
                            },
                            &reference,
                            &bulk,
                            workspace,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn longer_literals_preserve_event_prefixes_around_every_block_boundary() {
        for length in [15, 16, 17, 31, 32, 33] {
            let literal = "a".repeat(length);
            let (reference, bulk) = pair(&literal);
            let workspace = reference.find_reported("").usage.workspace_bytes;
            let mut texts = vec![
                String::new(),
                literal.clone(),
                "a".repeat(length - 1),
                format!("{literal}a"),
            ];
            for at in [0, 15, 16, 31, 32].into_iter().filter(|&i| i < length) {
                for mismatch in ["b", "é", "🙂"] {
                    texts.push(format!(
                        "{}{mismatch}{}",
                        "a".repeat(at),
                        "a".repeat(length - at - 1)
                    ));
                }
            }
            for text in texts {
                for work in 0..=length as u64 + 4 {
                    for decode in 0..=length as u64 + 1 {
                        check(
                            &literal,
                            &text,
                            Limits {
                                max_match_steps: work,
                                max_decode_steps: decode,
                                ..Limits::default()
                            },
                            &reference,
                            &bulk,
                            workspace,
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn negative_controls_detect_wrong_masks_and_budget_bypass() {
        let literal = "a".repeat(32);
        let (reference, _) = pair(&literal);
        let plan = crate::plan::prepare(
            reference.program(),
            PlanLimits::default(),
            &crate::DefaultPlanBuilder,
            &mut crate::VecPlanStorage,
        )
        .unwrap();
        let run = |text: &str, limits: Limits, rule: Rule| {
            let mut meters = Meters::new(&limits, false);
            let result = run_rule(
                &plan,
                reference.program(),
                text,
                &limits,
                &mut meters,
                rule,
                CpuBulkOptions { allow_blocks: true },
            )
            .map(|found| found.map(|one| one.start..one.end));
            (result, meters.usage, meters.execution)
        };
        let mismatch = format!("b{}", "a".repeat(31));
        assert_ne!(
            run(&mismatch, Limits::default(), Rule::Sound).0,
            run(&mismatch, Limits::default(), Rule::IgnoreBlockMismatch).0
        );
        let tight = Limits {
            max_match_steps: 1,
            max_decode_steps: 0,
            ..Limits::default()
        };
        let sound = run(&literal, tight, Rule::Sound);
        let broken = run(&literal, tight, Rule::BlockWithoutBudget);
        assert_ne!(sound.0, broken.0);
        assert_eq!(sound.2.cpu_block_calls(), 0);
        assert!(broken.2.cpu_block_calls() > 0);
    }

    #[test]
    fn seeded_varied_literals_inputs_and_limits_match_the_event_model() {
        // Owned deterministic input generation; not ambient randomness or a
        // cryptographic generator. Each case is reproducible from this seed.
        fn next(state: &mut u64) -> u64 {
            *state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *state
        }
        let mut state = 0x5afe_2603_0000_0001;
        for case in 0..2048 {
            let length = (next(&mut state) % 257 + 1) as usize;
            let literal: String = (0..length)
                .map(|_| char::from((next(&mut state) & 127) as u8))
                .collect();
            let text = match case % 5 {
                0 => literal.clone(),
                1 => literal[..(next(&mut state) % (length as u64 + 1)) as usize].to_owned(),
                2 => format!("{literal}z"),
                3 => {
                    let at = (next(&mut state) % length as u64) as usize;
                    let scalar = if next(&mut state) & 1 == 0 {
                        "é"
                    } else {
                        "🙂"
                    };
                    format!("{}{scalar}{}", &literal[..at], &literal[at + 1..])
                }
                _ => (0..next(&mut state) % (length as u64 + 17))
                    .map(|_| char::from((next(&mut state) & 127) as u8))
                    .collect(),
            };
            let (reference, bulk) = pair(&literal);
            let full = reference.find_reported(&text).usage;
            let workspace = full.workspace_bytes;
            let work = [
                0,
                1,
                full.steps.saturating_sub(1),
                full.steps,
                full.steps + 1,
                u64::MAX,
            ];
            let decode = [
                0,
                full.decode_steps.saturating_sub(1),
                full.decode_steps,
                full.decode_steps + 1,
                u64::MAX,
            ];
            let limits = Limits {
                max_match_steps: work[(next(&mut state) % work.len() as u64) as usize],
                max_decode_steps: decode[(next(&mut state) % decode.len() as u64) as usize],
                max_live_threads: usize::from(next(&mut state) & 7 != 0),
                max_vm_workspace_bytes: if next(&mut state) & 15 == 0 {
                    workspace - 1
                } else {
                    Limits::default().max_vm_workspace_bytes
                },
                max_input_bytes: if next(&mut state) & 15 == 0 {
                    text.len().saturating_sub(1)
                } else {
                    Limits::default().max_input_bytes
                },
                max_result_bytes: if next(&mut state) & 7 == 0 {
                    0
                } else {
                    Limits::default().max_result_bytes
                },
                ..Limits::default()
            };
            check(&literal, &text, limits, &reference, &bulk, workspace);
        }
    }

    fn faulty(
        reference: &CheckedPattern,
        text: &str,
        limits: Limits,
        rule: Rule,
    ) -> (Result<Option<std::ops::Range<usize>>, MatchError>, Usage) {
        let plan = crate::plan::prepare(
            reference.program(),
            PlanLimits::default(),
            &crate::DefaultPlanBuilder,
            &mut crate::VecPlanStorage,
        )
        .unwrap();
        let mut meters = Meters::new(&limits, false);
        let result = run_rule(
            &plan,
            reference.program(),
            text,
            &limits,
            &mut meters,
            rule,
            CpuBulkOptions::default(),
        )
        .map(|found| found.map(|one| one.start..one.end));
        (result, meters.usage)
    }

    #[test]
    fn negative_controls_catch_event_reordering_and_omitted_checks() {
        let (reference, _) = pair("ab");
        let full = Limits::default();
        assert_eq!(
            faulty(&reference, "ab", full, Rule::Sound),
            faulty(&reference, "ab", full, Rule::ReversedCharges),
            "reordering preserves completed totals"
        );
        let tight = Limits {
            max_match_steps: 1,
            max_decode_steps: 0,
            ..full
        };
        assert_ne!(
            faulty(&reference, "ab", tight, Rule::Sound),
            faulty(&reference, "ab", tight, Rule::ReversedCharges)
        );
        assert_ne!(
            faulty(&reference, "abc", full, Rule::Sound),
            faulty(&reference, "abc", full, Rule::MissingEnd)
        );
        let no_live = Limits {
            max_live_threads: 0,
            ..full
        };
        assert_ne!(
            faulty(&reference, "ab", no_live, Rule::Sound),
            faulty(&reference, "ab", no_live, Rule::MissingLiveCheck)
        );
    }
}
