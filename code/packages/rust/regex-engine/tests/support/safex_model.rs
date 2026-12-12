//! Independent, test-only denotation for a bounded SafeX boolean subset.
//!
//! This evaluator consumes its own small AST and scalar slices. It deliberately
//! does not import regex-engine's parser, AST, compiler, or Pike VM.

use std::collections::BTreeSet;

const MAX_AST_COST: usize = 3;
const MAX_INPUT_LEN: usize = 2;
pub const AST_COUNT: usize = 4_329;
pub const INPUT_COUNT: usize = 57;
pub const AST_INPUT_PAIR_COUNT: usize = AST_COUNT * INPUT_COUNT;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Ast {
    Empty,
    Literal(char),
    Class {
        start: char,
        end: char,
        negated: bool,
    },
    Dot,
    Start,
    End,
    Group(Box<Ast>, bool),
    Sequence(Box<Ast>, Box<Ast>),
    Alternate(Box<Ast>, Box<Ast>),
    Repeat(Box<Ast>, Repeat),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Repeat {
    Optional,
    Star,
    Plus,
    Exact(u8),
    Bounded(u8, u8),
    Open(u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    FullMatch,
    Search,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Invert,
    DropFinalScalar,
    AlternateIntersection,
    RepeatAtMostOnce,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Evaluation {
    pub matched: bool,
    pub work: u64,
}

impl Ast {
    pub fn constructor_cost(&self) -> usize {
        match self {
            Ast::Empty | Ast::Literal(_) | Ast::Class { .. } | Ast::Dot | Ast::Start | Ast::End => {
                1
            }
            Ast::Group(child, _) | Ast::Repeat(child, _) => 1 + child.constructor_cost(),
            Ast::Sequence(left, right) | Ast::Alternate(left, right) => {
                1 + left.constructor_cost() + right.constructor_cost()
            }
        }
    }

    pub fn source(&self) -> String {
        match self {
            Ast::Empty => String::new(),
            Ast::Literal(ch) => literal_source(*ch),
            Ast::Class {
                start,
                end,
                negated,
            } => {
                let prefix = if *negated { "[^" } else { "[" };
                format!(
                    "{prefix}{}-{}]",
                    class_endpoint_source(*start),
                    class_endpoint_source(*end)
                )
            }
            Ast::Dot => ".".to_owned(),
            Ast::Start => "^".to_owned(),
            Ast::End => "$".to_owned(),
            Ast::Group(child, non_capturing) => {
                let opener = if *non_capturing { "(?:" } else { "(" };
                format!("{opener}{})", child.source())
            }
            Ast::Sequence(left, right) => format!("(?:{}{})", left.source(), right.source()),
            Ast::Alternate(left, right) => {
                format!("(?:{}|{})", left.source(), right.source())
            }
            Ast::Repeat(child, kind) => {
                format!("(?:{}){}", child.source(), kind.source())
            }
        }
    }

    pub fn evaluate(&self, input: &[char], mode: Mode) -> Evaluation {
        self.evaluate_with_fault(input, mode, None)
    }

    pub fn evaluate_with_fault(
        &self,
        input: &[char],
        mode: Mode,
        fault: Option<Fault>,
    ) -> Evaluation {
        let mut work = 0_u64;
        let matched = match mode {
            Mode::FullMatch => endpoints(self, input, 0, &mut work, fault).contains(&input.len()),
            Mode::Search => (0..=input.len())
                .any(|start| !endpoints(self, input, start, &mut work, fault).is_empty()),
        };
        Evaluation {
            matched: if fault == Some(Fault::Invert) {
                !matched
            } else {
                matched
            },
            work,
        }
    }
}

impl Repeat {
    fn bounds(self) -> (u8, Option<u8>) {
        match self {
            Repeat::Optional => (0, Some(1)),
            Repeat::Star => (0, None),
            Repeat::Plus => (1, None),
            Repeat::Exact(n) => (n, Some(n)),
            Repeat::Bounded(min, max) => (min, Some(max)),
            Repeat::Open(min) => (min, None),
        }
    }

    fn source(self) -> String {
        match self {
            Repeat::Optional => "?".to_owned(),
            Repeat::Star => "*".to_owned(),
            Repeat::Plus => "+".to_owned(),
            Repeat::Exact(n) => format!("{{{n}}}"),
            Repeat::Bounded(min, max) => format!("{{{min},{max}}}"),
            Repeat::Open(min) => format!("{{{min},}}"),
        }
    }
}

fn literal_source(ch: char) -> String {
    match ch {
        '\\' | '.' | '^' | '$' | '|' | '?' | '*' | '+' | '(' | ')' | '[' | ']' | '{' | '}' => {
            format!("\\{ch}")
        }
        _ => ch.to_string(),
    }
}

fn class_endpoint_source(ch: char) -> String {
    match ch {
        '\\' => r"\\".to_owned(),
        ']' => r"\]".to_owned(),
        '-' => r"\-".to_owned(),
        '^' => r"\^".to_owned(),
        _ => ch.to_string(),
    }
}

fn tick(work: &mut u64) {
    *work = work
        .checked_add(1)
        .expect("reference-model work counter overflow");
}

fn endpoints(
    ast: &Ast,
    input: &[char],
    start: usize,
    work: &mut u64,
    fault: Option<Fault>,
) -> BTreeSet<usize> {
    tick(work);
    match ast {
        Ast::Empty => [start].into_iter().collect(),
        Ast::Literal(expected) => input
            .get(start)
            .filter(|actual| *actual == expected)
            .map(|_| [start + 1].into_iter().collect())
            .unwrap_or_default(),
        Ast::Class {
            start: lo,
            end: hi,
            negated,
        } => input
            .get(start)
            .filter(|ch| {
                let inside = **ch >= *lo && **ch <= *hi;
                inside != *negated
            })
            .map(|_| [start + 1].into_iter().collect())
            .unwrap_or_default(),
        Ast::Dot => input
            .get(start)
            .filter(|ch| **ch != '\n')
            .map(|_| [start + 1].into_iter().collect())
            .unwrap_or_default(),
        Ast::Start => {
            if start == 0 {
                [start].into_iter().collect()
            } else {
                BTreeSet::new()
            }
        }
        Ast::End => {
            if start == input.len() {
                [start].into_iter().collect()
            } else {
                BTreeSet::new()
            }
        }
        Ast::Group(child, _) => endpoints(child, input, start, work, fault),
        Ast::Sequence(left, right) => {
            let mut result = BTreeSet::new();
            for middle in endpoints(left, input, start, work, fault) {
                result.extend(endpoints(right, input, middle, work, fault));
            }
            result
        }
        Ast::Alternate(left, right) if fault == Some(Fault::AlternateIntersection) => {
            let lhs = endpoints(left, input, start, work, fault);
            let rhs = endpoints(right, input, start, work, fault);
            lhs.intersection(&rhs).copied().collect()
        }
        Ast::Alternate(left, right) => {
            let mut result = endpoints(left, input, start, work, fault);
            result.extend(endpoints(right, input, start, work, fault));
            result
        }
        Ast::Repeat(child, repetition) => {
            let (min, max) = repetition.bounds();
            let (min, max) = if fault == Some(Fault::RepeatAtMostOnce) {
                (min.min(1), Some(max.unwrap_or(1).min(1)))
            } else {
                (min, max)
            };

            let mut current = [start].into_iter().collect::<BTreeSet<_>>();
            for _ in 0..min {
                current = apply_to_positions(child, input, &current, work, fault);
                if current.is_empty() {
                    return current;
                }
            }
            let mut result = current.clone();

            if let Some(maximum) = max {
                for _ in min..maximum {
                    current = apply_to_positions(child, input, &current, work, fault);
                    result.extend(current.iter().copied());
                    if current.is_empty() {
                        break;
                    }
                }
                result
            } else {
                let mut seen = current.clone();
                loop {
                    let next = apply_to_positions(child, input, &current, work, fault);
                    let novel = next.difference(&seen).copied().collect::<BTreeSet<_>>();
                    if novel.is_empty() {
                        return result;
                    }
                    result.extend(novel.iter().copied());
                    seen.extend(novel.iter().copied());
                    current = novel;
                }
            }
        }
    }
}

fn apply_to_positions(
    child: &Ast,
    input: &[char],
    starts: &BTreeSet<usize>,
    work: &mut u64,
    fault: Option<Fault>,
) -> BTreeSet<usize> {
    starts
        .iter()
        .flat_map(|start| endpoints(child, input, *start, work, fault))
        .collect()
}

pub fn atoms() -> Vec<Ast> {
    let mut result = vec![Ast::Empty];
    result.extend(
        ['a', 'b', '\n', '0', '_', 'é', '😀']
            .into_iter()
            .map(Ast::Literal),
    );
    result.extend([
        Ast::Class {
            start: 'a',
            end: 'b',
            negated: false,
        },
        Ast::Class {
            start: 'a',
            end: 'b',
            negated: true,
        },
        Ast::Dot,
        Ast::Start,
        Ast::End,
    ]);
    result
}

pub fn repeat_kinds() -> Vec<Repeat> {
    let mut result = vec![Repeat::Optional, Repeat::Star, Repeat::Plus];
    result.extend((0..=2).map(Repeat::Exact));
    for min in 0..=2 {
        for max in min..=2 {
            result.push(Repeat::Bounded(min, max));
        }
        result.push(Repeat::Open(min));
    }
    result
}

pub fn ast_domain() -> Vec<Ast> {
    let mut by_cost = vec![Vec::new(); MAX_AST_COST + 1];
    by_cost[1] = atoms();
    let repeats = repeat_kinds();
    for cost in 2..=MAX_AST_COST {
        let children = by_cost[cost - 1].clone();
        let mut current = Vec::new();
        for child in &children {
            current.push(Ast::Group(Box::new(child.clone()), false));
            current.push(Ast::Group(Box::new(child.clone()), true));
            for kind in &repeats {
                current.push(Ast::Repeat(Box::new(child.clone()), *kind));
            }
        }
        for left_cost in 1..cost.saturating_sub(1) {
            let right_cost = cost - 1 - left_cost;
            if right_cost == 0 || right_cost >= by_cost.len() {
                continue;
            }
            for left in &by_cost[left_cost] {
                for right in &by_cost[right_cost] {
                    current.push(Ast::Sequence(
                        Box::new(left.clone()),
                        Box::new(right.clone()),
                    ));
                    current.push(Ast::Alternate(
                        Box::new(left.clone()),
                        Box::new(right.clone()),
                    ));
                }
            }
        }
        current.sort();
        current.dedup();
        by_cost[cost] = current;
    }
    let mut result = by_cost.into_iter().flatten().collect::<Vec<_>>();
    result.sort();
    result.dedup();
    result
}

pub fn input_domain() -> Vec<Vec<char>> {
    let alphabet = ['a', 'b', '\n', '0', '_', 'é', '😀'];
    let mut result = Vec::with_capacity(INPUT_COUNT);
    result.push(Vec::new());
    let mut layer = vec![Vec::new()];
    for _ in 0..MAX_INPUT_LEN {
        let next = layer
            .iter()
            .flat_map(|prefix| {
                alphabet.iter().map(move |ch| {
                    let mut value = prefix.clone();
                    value.push(*ch);
                    value
                })
            })
            .collect::<Vec<_>>();
        result.extend(next.iter().cloned());
        layer = next;
    }
    result
}

pub fn per_id_counts(asts: &[Ast]) -> Vec<(&'static str, usize)> {
    let mut counts = std::collections::BTreeMap::<&'static str, usize>::new();
    for ast in asts {
        let mut ids = BTreeSet::new();
        collect_ids(ast, &mut ids);
        for id in ids {
            *counts.entry(id).or_default() += 1;
        }
    }
    counts.into_iter().collect()
}

fn collect_ids(ast: &Ast, ids: &mut BTreeSet<&'static str>) {
    match ast {
        Ast::Empty => {}
        Ast::Literal(_) => {
            ids.insert("SFX-LIT-001");
        }
        Ast::Class { .. } => {
            ids.insert("SFX-CLS-001");
        }
        Ast::Dot => {
            ids.insert("SFX-DOT-001");
        }
        Ast::Start | Ast::End => {
            ids.insert("SFX-ANC-001");
        }
        Ast::Group(child, false) => {
            ids.insert("SFX-GRP-001");
            collect_ids(child, ids);
        }
        Ast::Group(child, true) => {
            ids.insert("SFX-GRP-002");
            collect_ids(child, ids);
        }
        Ast::Sequence(left, right) => {
            ids.insert("SFX-STR-001");
            collect_ids(left, ids);
            collect_ids(right, ids);
        }
        Ast::Alternate(left, right) => {
            ids.insert("SFX-ALT-001");
            collect_ids(left, ids);
            collect_ids(right, ids);
        }
        Ast::Repeat(child, kind) => {
            if matches!(kind, Repeat::Optional | Repeat::Star | Repeat::Plus) {
                ids.insert("SFX-REP-001");
            } else {
                ids.insert("SFX-REP-002");
            }
            collect_ids(child, ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(ast: &Ast, text: &str, mode: Mode) -> bool {
        ast.evaluate(&text.chars().collect::<Vec<_>>(), mode)
            .matched
    }

    #[test]
    fn denotation_covers_sequence_alternation_classes_anchors_and_dot() {
        let a_then_b = Ast::Sequence(Box::new(Ast::Literal('a')), Box::new(Ast::Literal('b')));
        assert!(matches(&a_then_b, "ab", Mode::FullMatch));
        assert!(!matches(&a_then_b, "aab", Mode::FullMatch));
        let either = Ast::Alternate(Box::new(Ast::Literal('a')), Box::new(Ast::Literal('b')));
        assert!(matches(&either, "xby", Mode::Search));
        let class = Ast::Class {
            start: 'a',
            end: 'b',
            negated: true,
        };
        assert!(matches(&class, "é", Mode::FullMatch));
        assert!(!matches(&class, "a", Mode::FullMatch));
        assert!(matches(&Ast::Start, "", Mode::FullMatch));
        assert!(!matches(&Ast::Start, "a", Mode::FullMatch));
        assert!(!matches(&Ast::Dot, "\n", Mode::FullMatch));
    }

    #[test]
    fn nullable_star_reaches_a_finite_fixed_point() {
        let nullable = Ast::Repeat(Box::new(Ast::Literal('a')), Repeat::Star);
        assert!(matches(&nullable, "", Mode::FullMatch));
        assert!(matches(&nullable, "aaa", Mode::FullMatch));
        let empty_star = Ast::Repeat(Box::new(Ast::Empty), Repeat::Star);
        let result = empty_star.evaluate(&[], Mode::FullMatch);
        assert!(result.matched);
        assert!(result.work < 20);
    }

    #[test]
    #[should_panic(expected = "reference-model work counter overflow")]
    fn reference_work_counter_rejects_overflow() {
        let mut work = u64::MAX;
        tick(&mut work);
    }

    #[test]
    fn source_rendering_escapes_the_finite_subset_without_losing_literals() {
        let pattern = Ast::Repeat(
            Box::new(Ast::Alternate(
                Box::new(Ast::Literal('a')),
                Box::new(Ast::Literal('b')),
            )),
            Repeat::Open(1),
        );
        assert_eq!(pattern.source(), "(?:(?:a|b)){1,}");
        assert_eq!(Ast::Literal('\n').source(), "\n");
        assert_eq!(Ast::Literal('.').source(), r"\.");
        assert_eq!(
            Ast::Class {
                start: '.',
                end: 'b',
                negated: false,
            }
            .source(),
            "[.-b]"
        );
    }

    #[test]
    fn finite_domain_is_pinned_and_includes_all_cost_three_ast_shapes() {
        let asts = ast_domain();
        let inputs = input_domain();
        assert_eq!(atoms().len(), 13);
        assert_eq!(repeat_kinds().len(), 15);
        assert_eq!(inputs.len(), INPUT_COUNT);
        assert!(asts.iter().all(|ast| ast.constructor_cost() <= 3));
        assert!(asts.contains(&Ast::Sequence(Box::new(Ast::Empty), Box::new(Ast::Empty))));
        assert!(asts.contains(&Ast::Alternate(Box::new(Ast::Empty), Box::new(Ast::Empty))));
        assert!(asts.contains(&Ast::Repeat(
            Box::new(Ast::Repeat(Box::new(Ast::Empty), Repeat::Star)),
            Repeat::Star,
        )));
        assert_eq!(asts.len(), AST_COUNT);
        assert_eq!(asts.len() * inputs.len(), AST_INPUT_PAIR_COUNT);
    }

    #[test]
    fn negative_controls_are_killed_by_required_model_cases() {
        let cases = [
            (Ast::Literal('a'), "a", Mode::FullMatch),
            (Ast::Literal('a'), "ba", Mode::Search),
            (
                Ast::Alternate(Box::new(Ast::Literal('a')), Box::new(Ast::Literal('b'))),
                "a",
                Mode::FullMatch,
            ),
            (
                Ast::Repeat(Box::new(Ast::Literal('a')), Repeat::Star),
                "aa",
                Mode::FullMatch,
            ),
        ];
        let faults = [
            Fault::Invert,
            Fault::DropFinalScalar,
            Fault::AlternateIntersection,
            Fault::RepeatAtMostOnce,
        ];
        for fault in faults {
            assert!(
                cases.iter().any(|(ast, input, mode)| {
                    let scalars = input.chars().collect::<Vec<_>>();
                    let expected = ast.evaluate(&scalars, *mode).matched;
                    let actual = if fault == Fault::DropFinalScalar {
                        let shorter = scalars[..scalars.len().saturating_sub(1)].to_vec();
                        ast.evaluate_with_fault(&shorter, *mode, None).matched
                    } else {
                        ast.evaluate_with_fault(&scalars, *mode, Some(fault))
                            .matched
                    };
                    actual != expected
                }),
                "mutant {fault:?} survived required cases"
            );
        }
    }
}
