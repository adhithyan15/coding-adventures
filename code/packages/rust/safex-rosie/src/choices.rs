//! # R0d is an explicit syntax profile, not a new source parser
//!
//! Two generated table pairs share one bounded recognition boundary. The new
//! converter checks only the already recognized CST and delegates literal/class
//! data to the original converter. Its flat slash guard is admission only:
//! source acceptance still belongs exclusively to the shared grammar.
use crate::{
    core, diagnostic, has_kind, recognize, Category, Converter, Diagnostic, Expression,
    ExpressionKind, Phase, Recognized, Rule, SourceLimits, Syntax, SyntaxTables, MAX_NESTING,
    MAX_PIECES,
};
use lexer::token::{Token, TokenType};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};
use std::ops::Range;

pub const CHOICE_PROFILE: &str = "rosie-v1.4.1-r0d-choice-syntax";
pub const MAX_ARMS_PER_CHOICE: usize = 16;
pub const MAX_TOTAL_ARMS: usize = 256;
pub const MAX_CHOICE_NODES: usize = 64;

/// Independent global limits; raising a caller field never enlarges its cap.
#[derive(Clone, Copy, Debug)]
pub struct ChoiceLimits {
    pub max_arms_per_choice: usize,
    pub max_total_arms: usize,
    pub max_choice_nodes: usize,
}
impl Default for ChoiceLimits {
    fn default() -> Self {
        Self {
            max_arms_per_choice: MAX_ARMS_PER_CHOICE,
            max_total_arms: MAX_TOTAL_ARMS,
            max_choice_nodes: MAX_CHOICE_NODES,
        }
    }
}
impl ChoiceLimits {
    pub(crate) fn attenuated(self) -> Self {
        Self {
            max_arms_per_choice: self.max_arms_per_choice.min(MAX_ARMS_PER_CHOICE),
            max_total_arms: self.max_total_arms.min(MAX_TOTAL_ARMS),
            max_choice_nodes: self.max_choice_nodes.min(MAX_CHOICE_NODES),
        }
    }
}

fn budget_error(phase: Phase, span: Range<usize>) -> Diagnostic {
    diagnostic(
        "SFX-ROS-016",
        Category::AnalysisLimit,
        phase,
        span,
        "per-choice or aggregate arm/choice-node limit exceeded",
    )
}

#[derive(Default)]
pub(crate) struct BranchBudget {
    arms: usize,
    choices: usize,
}
impl BranchBudget {
    pub(crate) fn admit(
        &mut self,
        added_arms: usize,
        new_choice: bool,
        local_arms: usize,
        limits: ChoiceLimits,
        phase: Phase,
        span: Range<usize>,
    ) -> Result<(), Diagnostic> {
        let refuse = || budget_error(phase, span.clone());
        let arms = self.arms.checked_add(added_arms).ok_or_else(refuse)?;
        let choices = self
            .choices
            .checked_add(usize::from(new_choice))
            .ok_or_else(refuse)?;
        if local_arms > limits.max_arms_per_choice
            || arms > limits.max_total_arms
            || choices > limits.max_choice_nodes
        {
            return Err(refuse());
        }
        self.arms = arms;
        self.choices = choices;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChoiceRule {
    Sound,
    #[cfg(test)]
    SkipGuard,
    #[cfg(test)]
    SkipConversionBudget,
    #[cfg(test)]
    OmitBudgets,
    #[cfg(test)]
    ReverseArms,
    #[cfg(test)]
    DropArm,
    #[cfg(test)]
    RefuseArms,
    #[cfg(test)]
    BadTail,
}

/// Count only typed direct delimiters in each brace group. First slash charges
/// two arms, later slashes one. A malformed sequence still needs the grammar.
fn guard(
    tokens: &[Token],
    spans: &[Range<usize>],
    limits: ChoiceLimits,
    _rule: ChoiceRule,
) -> Result<(), Diagnostic> {
    #[cfg(test)]
    if matches!(_rule, ChoiceRule::SkipGuard | ChoiceRule::OmitBudgets) {
        return Ok(());
    }
    let mut depth = 0usize;
    let mut local = [0usize; MAX_NESTING + 1];
    let mut budget = BranchBudget::default();
    for (token, span) in tokens.iter().zip(spans) {
        if has_kind(token, "LBRACE") {
            depth = depth
                .checked_add(1)
                .ok_or_else(|| core(Phase::Admission, span.clone()))?;
            let slot = local
                .get_mut(depth)
                .ok_or_else(|| core(Phase::Admission, span.clone()))?;
            *slot = 0;
        } else if has_kind(token, "RBRACE") {
            depth = depth.saturating_sub(1);
        } else if has_kind(token, "SLASH") && depth != 0 {
            let first = local[depth] == 0;
            let added = if first { 2 } else { 1 };
            let arms = local[depth]
                .checked_add(added)
                .ok_or_else(|| budget_error(Phase::Admission, span.clone()))?;
            budget.admit(added, first, arms, limits, Phase::Admission, span.clone())?;
            local[depth] = arms;
        }
    }
    Ok(())
}

/// Recognize the opt-in grammar. This inert syntax result is not an eligibility
/// certificate; CPU translation separately proves equal positive byte widths.
pub fn parse_choices(
    source: &str,
    limits: &SourceLimits,
    choices: &ChoiceLimits,
) -> Result<Syntax, Diagnostic> {
    parse_under(source, limits, choices, ChoiceRule::Sound)
}
fn parse_under(
    source: &str,
    limits: &SourceLimits,
    choices: &ChoiceLimits,
    rule: ChoiceRule,
) -> Result<Syntax, Diagnostic> {
    parse_inner(source, limits, choices.attenuated(), rule).map_err(|mut error| {
        error.profile = CHOICE_PROFILE;
        error
    })
}
fn parse_inner(
    source: &str,
    limits: &SourceLimits,
    choices: ChoiceLimits,
    rule: ChoiceRule,
) -> Result<Syntax, Diagnostic> {
    let Recognized {
        tokens,
        spans,
        tree,
    } = recognize(
        source,
        limits,
        Rule::Sound,
        SyntaxTables {
            tokens: crate::_choice_tokens::token_grammar,
            parser: crate::_choice_grammar::parser_grammar,
        },
        &|tokens, spans| guard(tokens, spans, choices, rule),
    )?;
    let mut converter = ChoiceConverter {
        base: Converter {
            source,
            tokens: &tokens,
            spans: &spans,
            at: 0,
            total: 0,
            class_items: 0,
            nodes: 0,
            work: 0,
            limits,
            _rule: Rule::Sound,
        },
        choices,
        budget: BranchBudget::default(),
        _rule: rule,
    };
    let root = converter.convert(&tree)?;
    if converter.base.at + 1 != tokens.len() || tokens[converter.base.at].type_ != TokenType::Eof {
        return Err(core(Phase::Conversion, 0..0));
    }
    Ok(Syntax {
        profile: CHOICE_PROFILE,
        root,
    })
}

struct ChoiceConverter<'a> {
    base: Converter<'a>,
    choices: ChoiceLimits,
    budget: BranchBudget,
    _rule: ChoiceRule,
}
impl ChoiceConverter<'_> {
    fn convert(&mut self, tree: &GrammarASTNode) -> Result<Expression, Diagnostic> {
        match tree.rule_name.as_str() {
            "source" | "item" if tree.children.len() == 1 => {
                self.base.charge(0..0)?;
                let ASTNodeOrToken::Node(child) = &tree.children[0] else {
                    return Err(core(Phase::Conversion, 0..0));
                };
                self.convert(child)
            }
            "literal" | "ascii_class" => self.base.convert(tree),
            "raw_group" if tree.children.len() == 4 => self.group(tree),
            _ => Err(core(Phase::Conversion, 0..0)),
        }
    }

    fn group(&mut self, tree: &GrammarASTNode) -> Result<Expression, Diagnostic> {
        self.base.charge(0..0)?;
        let open = self.base.take(&tree.children[0], "LBRACE")?;
        self.base.node(open.clone())?;
        let (ASTNodeOrToken::Node(first), ASTNodeOrToken::Node(tail)) =
            (&tree.children[1], &tree.children[2])
        else {
            return Err(core(Phase::Conversion, open));
        };
        #[cfg(test)]
        let tail = {
            let mut copy = (*tail).clone();
            if self._rule == ChoiceRule::BadTail {
                copy.rule_name = "wrong_tail".into();
            }
            copy
        };
        #[cfg(test)]
        let tail = &tail;
        if first.rule_name != "item" || tail.rule_name != "raw_tail" {
            return Err(core(Phase::Conversion, open));
        }
        self.base.charge(open.clone())?;
        let choice = matches!(tail.children.first(), Some(ASTNodeOrToken::Token(token)) if has_kind(token,"SLASH"));
        if choice && tail.children.len() % 2 != 0 {
            return Err(core(Phase::Conversion, open));
        }
        let count = 1 + if choice {
            tail.children.len() / 2
        } else {
            tail.children.len()
        };
        #[cfg(test)]
        let charge_budget = !matches!(
            self._rule,
            ChoiceRule::SkipConversionBudget | ChoiceRule::OmitBudgets
        );
        #[cfg(not(test))]
        let charge_budget = true;
        if choice && charge_budget {
            self.budget.admit(
                count,
                true,
                count,
                self.choices,
                Phase::Conversion,
                open.clone(),
            )?;
        }
        // Direct children each need at least one AST node. Admit their vector
        // before allocating it; descendants retain independent node checks.
        let available = self
            .base
            .limits
            .max_ast_nodes
            .min(MAX_PIECES)
            .saturating_sub(self.base.nodes);
        if count > available {
            return Err(crate::conversion_limit(open));
        }
        for _ in 0..count {
            self.base.charge(open.clone())?;
        }
        let reserve = count;
        #[cfg(test)]
        let reserve = if choice && self._rule == ChoiceRule::RefuseArms {
            usize::MAX
        } else {
            reserve
        };
        let mut children = Vec::new();
        children
            .try_reserve_exact(reserve)
            .map_err(|_| core(Phase::Conversion, open.clone()))?;
        children.push(self.convert(first)?);
        if choice {
            for pair in tail.children.as_chunks::<2>().0 {
                self.base.take(&pair[0], "SLASH")?;
                let ASTNodeOrToken::Node(child) = &pair[1] else {
                    return Err(core(Phase::Conversion, open));
                };
                if child.rule_name != "item" {
                    return Err(core(Phase::Conversion, open));
                }
                children.push(self.convert(child)?);
            }
        } else {
            for item in &tail.children {
                let ASTNodeOrToken::Node(child) = item else {
                    return Err(core(Phase::Conversion, open));
                };
                if child.rule_name != "item" {
                    return Err(core(Phase::Conversion, open));
                }
                children.push(self.convert(child)?);
            }
        }
        let close = self.base.take(&tree.children[3], "RBRACE")?;
        #[cfg(test)]
        if choice && self._rule == ChoiceRule::ReverseArms {
            children.reverse();
        }
        #[cfg(test)]
        if choice && self._rule == ChoiceRule::DropArm {
            children.pop();
        }
        Ok(Expression {
            kind: if choice {
                ExpressionKind::Choice(children)
            } else {
                ExpressionKind::RawGroup(children)
            },
            span: open.start..close.end,
        })
    }
}

#[cfg(test)]
mod tests;
