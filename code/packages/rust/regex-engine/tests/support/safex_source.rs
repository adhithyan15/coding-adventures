//! Bounded independent recognizer for the SafeX v0 source grammar.
//!
//! This module consumes source scalars directly. It intentionally shares no
//! production scanner, AST, parser, compiler, or VM code.

use std::collections::{BTreeSet, HashSet};

pub const MAX_SOURCE_BYTES: usize = 24;
pub const MAX_PARSE_STEPS: usize = 256;
pub const MAX_AST_NODES: usize = 64;
pub const MAX_NESTING: usize = 8;
pub const MAX_REPEAT: u32 = 100_000;
pub const MAX_SEQUENCE_LENGTH: usize = 3;
pub const TOKEN_COUNT: usize = 40;
pub const SEQUENCE_ATTEMPT_COUNT: usize = 65_641;
pub const UNIQUE_SOURCE_COUNT: usize = 65_641;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ast {
    Empty,
    Literal(char),
    Dot,
    Start,
    End,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Group(Box<Ast>),
    Sequence(Vec<Ast>),
    Alternate(Vec<Ast>),
    Repeat {
        child: Box<Ast>,
        kind: Repeat,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClassItem {
    Scalar(char),
    Range(char, char),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Repeat {
    Optional,
    Star,
    Plus,
    Exact(u32),
    Bounded(u32, u32),
    Open(u32),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Reject {
    UnsupportedConstruct,
    InvalidSyntax,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resource {
    SourceBytes,
    ParseSteps,
    AstNodes,
    Nesting,
    RepeatBound,
    CounterOverflow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseError {
    Rejected(Reject),
    ResourceLimit(Resource),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Token {
    pub id: String,
    pub codepoints: Vec<u32>,
    pub chars: Vec<char>,
}

#[derive(serde::Deserialize)]
struct Fixture {
    fixture_id: String,
    profile: String,
    tokens: Vec<FixtureToken>,
    enumeration: Enumeration,
}

#[derive(serde::Deserialize)]
struct FixtureToken {
    id: String,
    codepoints: Vec<u32>,
}

#[derive(serde::Deserialize)]
struct Enumeration {
    max_sequence_length: usize,
    sequence_attempts: usize,
    distinct_source_strings: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCase {
    pub token_indices: Vec<usize>,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct SourceDomain {
    pub tokens: Vec<Token>,
    pub cases: Vec<SourceCase>,
    pub distinct_sources: usize,
}

pub fn load_domain(fixture_json: &str) -> SourceDomain {
    let fixture: Fixture = serde_json::from_str(fixture_json).expect("valid source token fixture");
    assert_eq!(fixture.fixture_id, "SAFEX10-T-v0");
    assert_eq!(fixture.profile, "SafeX first Rust boolean profile");
    assert_eq!(fixture.tokens.len(), TOKEN_COUNT);
    assert_eq!(fixture.enumeration.max_sequence_length, MAX_SEQUENCE_LENGTH);
    assert_eq!(
        fixture.enumeration.sequence_attempts,
        SEQUENCE_ATTEMPT_COUNT
    );
    assert_eq!(
        fixture.enumeration.distinct_source_strings,
        UNIQUE_SOURCE_COUNT
    );

    let mut tokens = Vec::with_capacity(TOKEN_COUNT);
    let mut ids = HashSet::with_capacity(TOKEN_COUNT);
    let mut values = HashSet::with_capacity(TOKEN_COUNT);
    for entry in fixture.tokens {
        assert!(
            ids.insert(entry.id.clone()),
            "duplicate token ID {}",
            entry.id
        );
        assert!(!entry.codepoints.is_empty(), "empty token {}", entry.id);
        assert!(entry.codepoints.len() <= MAX_SOURCE_BYTES);
        let chars = entry
            .codepoints
            .iter()
            .map(|point| char::from_u32(*point).expect("fixture contains Unicode scalars"))
            .collect::<Vec<_>>();
        assert!(
            values.insert(chars.clone()),
            "duplicate token value {}",
            entry.id
        );
        tokens.push(Token {
            id: entry.id,
            codepoints: entry.codepoints,
            chars,
        });
    }

    let mut cases = Vec::with_capacity(SEQUENCE_ATTEMPT_COUNT);
    let mut unique_sources = BTreeSet::new();
    for length in 0..=MAX_SEQUENCE_LENGTH {
        enumerate_sequences(
            &tokens,
            length,
            &mut Vec::new(),
            &mut cases,
            &mut unique_sources,
        );
    }
    assert_eq!(cases.len(), SEQUENCE_ATTEMPT_COUNT);
    assert_eq!(unique_sources.len(), UNIQUE_SOURCE_COUNT);
    SourceDomain {
        tokens,
        cases,
        distinct_sources: unique_sources.len(),
    }
}

fn enumerate_sequences(
    tokens: &[Token],
    remaining: usize,
    indices: &mut Vec<usize>,
    cases: &mut Vec<SourceCase>,
    unique_sources: &mut BTreeSet<Vec<u32>>,
) {
    if remaining == 0 {
        let mut source = String::new();
        let scalar_count = indices
            .iter()
            .map(|index| tokens[*index].chars.len())
            .sum::<usize>();
        assert!(scalar_count <= MAX_SOURCE_BYTES);
        source.reserve(MAX_SOURCE_BYTES.min(scalar_count * 4));
        let mut source_codepoints = Vec::with_capacity(scalar_count);
        for index in indices.iter().copied() {
            for (character, codepoint) in tokens[index]
                .chars
                .iter()
                .copied()
                .zip(tokens[index].codepoints.iter().copied())
            {
                source.push(character);
                source_codepoints.push(codepoint);
            }
        }
        assert!(source.len() <= MAX_SOURCE_BYTES);
        unique_sources.insert(source_codepoints);
        cases.push(SourceCase {
            token_indices: indices.clone(),
            source,
        });
        return;
    }
    for token_index in 0..tokens.len() {
        indices.push(token_index);
        enumerate_sequences(tokens, remaining - 1, indices, cases, unique_sources);
        indices.pop();
    }
}

pub fn recognize(source: &str) -> Result<Ast, ParseError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(ParseError::ResourceLimit(Resource::SourceBytes));
    }
    let scalars = source.chars().collect::<Vec<_>>();
    let mut parser = Parser {
        source: &scalars,
        index: 0,
        steps: 0,
        nodes: 0,
    };
    let result = parser.alternation(0)?;
    if parser.index != parser.source.len() {
        return Err(ParseError::Rejected(Reject::InvalidSyntax));
    }
    Ok(result)
}

struct Parser<'a> {
    source: &'a [char],
    index: usize,
    steps: usize,
    nodes: usize,
}

impl Parser<'_> {
    fn tick(&mut self) -> Result<(), ParseError> {
        self.steps = self
            .steps
            .checked_add(1)
            .ok_or(ParseError::ResourceLimit(Resource::CounterOverflow))?;
        if self.steps > MAX_PARSE_STEPS {
            return Err(ParseError::ResourceLimit(Resource::ParseSteps));
        }
        Ok(())
    }

    fn make(&mut self, ast: Ast) -> Result<Ast, ParseError> {
        self.nodes = self
            .nodes
            .checked_add(1)
            .ok_or(ParseError::ResourceLimit(Resource::CounterOverflow))?;
        if self.nodes > MAX_AST_NODES {
            return Err(ParseError::ResourceLimit(Resource::AstNodes));
        }
        Ok(ast)
    }

    fn peek(&mut self) -> Result<Option<char>, ParseError> {
        self.tick()?;
        Ok(self.source.get(self.index).copied())
    }

    fn take(&mut self) -> Result<Option<char>, ParseError> {
        let value = self.peek()?;
        if value.is_some() {
            self.index += 1;
        }
        Ok(value)
    }

    fn expect(&mut self, expected: char) -> Result<(), ParseError> {
        if self.take()? == Some(expected) {
            Ok(())
        } else {
            Err(ParseError::Rejected(Reject::InvalidSyntax))
        }
    }

    fn alternation(&mut self, depth: usize) -> Result<Ast, ParseError> {
        if depth > MAX_NESTING {
            return Err(ParseError::ResourceLimit(Resource::Nesting));
        }
        let mut branches = vec![self.concatenation(depth)?];
        while self.peek()? == Some('|') {
            self.take()?;
            branches.push(self.concatenation(depth)?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().expect("one branch"))
        } else {
            self.make(Ast::Alternate(branches))
        }
    }

    fn concatenation(&mut self, depth: usize) -> Result<Ast, ParseError> {
        let mut items = Vec::new();
        loop {
            match self.peek()? {
                None | Some('|' | ')') => break,
                _ => items.push(self.quantified(depth)?),
            }
        }
        match items.len() {
            0 => self.make(Ast::Empty),
            1 => Ok(items.pop().expect("one item")),
            _ => self.make(Ast::Sequence(items)),
        }
    }

    fn quantified(&mut self, depth: usize) -> Result<Ast, ParseError> {
        let atom = self.atom(depth)?;
        let Some(kind) = self.quantifier()? else {
            return Ok(atom);
        };
        match self.peek()? {
            Some('?' | '+') => return Err(ParseError::Rejected(Reject::UnsupportedConstruct)),
            Some('*' | '{') => return Err(ParseError::Rejected(Reject::InvalidSyntax)),
            _ => {}
        }
        self.make(Ast::Repeat {
            child: Box::new(atom),
            kind,
        })
    }

    fn atom(&mut self, depth: usize) -> Result<Ast, ParseError> {
        match self.take()? {
            Some('.') => self.make(Ast::Dot),
            Some('^') => self.make(Ast::Start),
            Some('$') => self.make(Ast::End),
            Some('[') => self.character_class(),
            Some('(') => {
                if self.peek()? == Some('?') {
                    self.take()?;
                    if self.take()? != Some(':') {
                        return Err(ParseError::Rejected(Reject::UnsupportedConstruct));
                    }
                }
                if depth + 1 > MAX_NESTING {
                    return Err(ParseError::ResourceLimit(Resource::Nesting));
                }
                let inner = self.alternation(depth + 1)?;
                self.expect(')')?;
                self.make(Ast::Group(Box::new(inner)))
            }
            Some('\\') => self.escaped_literal(),
            Some(']') | Some('}') => Err(ParseError::Rejected(Reject::InvalidSyntax)),
            Some('?' | '*' | '+') => Err(ParseError::Rejected(Reject::InvalidSyntax)),
            Some('{') => Err(ParseError::Rejected(Reject::InvalidSyntax)),
            Some(')') | None => Err(ParseError::Rejected(Reject::InvalidSyntax)),
            Some('|') => Err(ParseError::Rejected(Reject::InvalidSyntax)),
            Some(ch) if !".^$|?*+{}()[]\\".contains(ch) => self.make(Ast::Literal(ch)),
            Some(_) => Err(ParseError::Rejected(Reject::InvalidSyntax)),
        }
    }

    fn escaped_literal(&mut self) -> Result<Ast, ParseError> {
        let Some(escaped) = self.take()? else {
            return Err(ParseError::Rejected(Reject::InvalidSyntax));
        };
        if ".^$|?*+{}()[]\\-".contains(escaped) {
            self.make(Ast::Literal(escaped))
        } else {
            Err(ParseError::Rejected(Reject::UnsupportedConstruct))
        }
    }

    fn character_class(&mut self) -> Result<Ast, ParseError> {
        let negated = if self.peek()? == Some('^') {
            self.take()?;
            true
        } else {
            false
        };
        let mut items = Vec::new();
        loop {
            match self.peek()? {
                Some(']') => {
                    self.take()?;
                    if items.is_empty() {
                        return Err(ParseError::Rejected(Reject::InvalidSyntax));
                    }
                    return self.make(Ast::Class { negated, items });
                }
                None => return Err(ParseError::Rejected(Reject::InvalidSyntax)),
                Some('\\') => {
                    self.take()?;
                    let Some(escaped) = self.take()? else {
                        return Err(ParseError::Rejected(Reject::InvalidSyntax));
                    };
                    if !"]\\-^".contains(escaped) {
                        return Err(ParseError::Rejected(Reject::UnsupportedConstruct));
                    }
                    items.push(ClassItem::Scalar(escaped));
                }
                Some('-') => return Err(ParseError::Rejected(Reject::InvalidSyntax)),
                Some(start) => {
                    self.take()?;
                    if self.peek()? == Some('-') {
                        self.take()?;
                        let Some(end) = self.peek()? else {
                            return Err(ParseError::Rejected(Reject::InvalidSyntax));
                        };
                        if matches!(end, ']' | '\\' | '-') {
                            return Err(ParseError::Rejected(Reject::InvalidSyntax));
                        }
                        self.take()?;
                        if start > end {
                            return Err(ParseError::Rejected(Reject::InvalidSyntax));
                        }
                        items.push(ClassItem::Range(start, end));
                    } else {
                        items.push(ClassItem::Scalar(start));
                    }
                }
            }
            if items.len() > MAX_AST_NODES {
                return Err(ParseError::ResourceLimit(Resource::AstNodes));
            }
        }
    }

    fn quantifier(&mut self) -> Result<Option<Repeat>, ParseError> {
        match self.peek()? {
            Some('?') => {
                self.take()?;
                Ok(Some(Repeat::Optional))
            }
            Some('*') => {
                self.take()?;
                Ok(Some(Repeat::Star))
            }
            Some('+') => {
                self.take()?;
                Ok(Some(Repeat::Plus))
            }
            Some('{') => {
                self.take()?;
                let min = self.decimal()?;
                let result = if self.peek()? == Some('}') {
                    Repeat::Exact(min)
                } else {
                    self.expect(',')?;
                    if self.peek()? == Some('}') {
                        Repeat::Open(min)
                    } else {
                        let max = self.decimal()?;
                        if min > max {
                            return Err(ParseError::Rejected(Reject::InvalidSyntax));
                        }
                        Repeat::Bounded(min, max)
                    }
                };
                self.expect('}')?;
                let high = match result {
                    Repeat::Exact(value) | Repeat::Open(value) => value,
                    Repeat::Bounded(_, value) => value,
                    _ => unreachable!(),
                };
                if high > MAX_REPEAT {
                    return Err(ParseError::ResourceLimit(Resource::RepeatBound));
                }
                Ok(Some(result))
            }
            _ => Ok(None),
        }
    }

    fn decimal(&mut self) -> Result<u32, ParseError> {
        let mut value = 0_u32;
        let mut digits = 0;
        while let Some(ch) = self.peek()? {
            if !ch.is_ascii_digit() {
                break;
            }
            self.take()?;
            value = value
                .checked_mul(10)
                .and_then(|current| current.checked_add(ch as u32 - '0' as u32))
                .ok_or(ParseError::Rejected(Reject::InvalidSyntax))?;
            digits += 1;
        }
        if digits == 0 {
            Err(ParseError::Rejected(Reject::InvalidSyntax))
        } else {
            Ok(value)
        }
    }
}

impl Ast {
    pub fn matches(&self, input: &[char], search: bool) -> bool {
        if search {
            (0..=input.len()).any(|start| self.endpoints(input, start).iter().any(|_| true))
        } else {
            self.endpoints(input, 0).contains(&input.len())
        }
    }

    fn endpoints(&self, input: &[char], start: usize) -> BTreeSet<usize> {
        match self {
            Ast::Empty => [start].into_iter().collect(),
            Ast::Literal(ch) => input
                .get(start)
                .filter(|actual| *actual == ch)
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
            Ast::Class { negated, items } => input
                .get(start)
                .filter(|ch| {
                    let inside = items.iter().any(|item| match item {
                        ClassItem::Scalar(value) => **ch == *value,
                        ClassItem::Range(low, high) => **ch >= *low && **ch <= *high,
                    });
                    inside != *negated
                })
                .map(|_| [start + 1].into_iter().collect())
                .unwrap_or_default(),
            Ast::Group(child) => child.endpoints(input, start),
            Ast::Sequence(parts) => {
                let mut positions = [start].into_iter().collect::<BTreeSet<_>>();
                for part in parts {
                    let mut next = BTreeSet::new();
                    for position in positions {
                        next.extend(part.endpoints(input, position));
                    }
                    positions = next;
                }
                positions
            }
            Ast::Alternate(branches) => {
                let mut results = BTreeSet::new();
                for branch in branches {
                    results.extend(branch.endpoints(input, start));
                }
                results
            }
            Ast::Repeat { child, kind } => {
                let (min, max) = kind.bounds();
                let mut positions = [start].into_iter().collect::<BTreeSet<_>>();
                for _ in 0..min {
                    positions = advance(child, input, &positions);
                }
                let mut results = positions.clone();
                match max {
                    Some(maximum) => {
                        for _ in min..maximum {
                            positions = advance(child, input, &positions);
                            results.extend(positions.iter().copied());
                        }
                    }
                    None => {
                        let mut frontier = positions;
                        while !frontier.is_empty() {
                            let next = advance(child, input, &frontier)
                                .difference(&results)
                                .copied()
                                .collect::<BTreeSet<_>>();
                            if next.is_empty() {
                                break;
                            }
                            results.extend(next.iter().copied());
                            frontier = next;
                        }
                    }
                }
                results
            }
        }
    }
}

impl Repeat {
    fn bounds(self) -> (u32, Option<u32>) {
        match self {
            Repeat::Optional => (0, Some(1)),
            Repeat::Star => (0, None),
            Repeat::Plus => (1, None),
            Repeat::Exact(value) => (value, Some(value)),
            Repeat::Bounded(min, max) => (min, Some(max)),
            Repeat::Open(min) => (min, None),
        }
    }
}

fn advance(child: &Ast, input: &[char], starts: &BTreeSet<usize>) -> BTreeSet<usize> {
    let mut results = BTreeSet::new();
    for start in starts {
        results.extend(child.endpoints(input, *start));
    }
    results
}
