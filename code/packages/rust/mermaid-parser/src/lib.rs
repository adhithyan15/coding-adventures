//! Grammar-driven parser and compatibility dispatcher for Mermaid diagrams.

// This file hand-parses many `starts_with(...)` / slice-index prefix strips
// where the prefix and the stripped remainder need slightly different handling;
// rewriting every one as `strip_prefix` hurts readability here, so we opt out
// of the lint file-wide.
#![allow(clippy::manual_strip)]

pub const VERSION: &str = "0.172.0";
pub const MERMAID_COMPATIBILITY_BASELINE: &str = "11.16.1";

use std::collections::{BTreeMap, HashMap, HashSet};

use diagram_ir::{
    BlockArrowDirections, BoardCard, BoardColumn, BoardConfig, BoardDiagram, DiagramDirection, DiagramLabel,
    DiagramShape, DiagramTextSpan, EdgeMarker,
    DiagramStyle, EdgeKind, GraphCallback, GraphDiagram, GraphEdge, GraphGroup, GraphLink, GraphNode, GridCell, GridColumns,
    GridConnection, GridDiagram, GridEdgeStyle, GridGroup, InfoDiagram, PacketConfig, PacketDiagram, PacketField,
    PacketTheme, RailroadConfig, RailroadDiagram, RailroadExpression, RailroadRule, SwimlaneDiagram, SwimlaneEdge,
    SwimlaneEdgeAnimation, SwimlaneEdgeCurve, SwimlaneEdgeKind, SwimlaneGroup, SwimlaneIconForm,
    SwimlaneIconNode, SwimlaneImageNode, SwimlaneLabelPosition, SwimlaneLane, SwimlaneLineHops, SwimlaneNode,
    C4DiagramType, StructuralRenderConfig,
};
use grammar_tools::parser_grammar::parse_parser_grammar;
use lexer::token::{Token, TokenType};
use mermaid_lexer::{
    tokenize_mermaid, tokenize_mermaid_c4, tokenize_mermaid_gitgraph,
    tokenize_mermaid_pie, tokenize_mermaid_sankey, tokenize_mermaid_sequence,
    tokenize_mermaid_state, try_tokenize_mermaid_gantt, try_tokenize_mermaid_journey,
    try_tokenize_mermaid_quadrant, try_tokenize_mermaid_requirement,
    try_tokenize_mermaid_architecture, try_tokenize_mermaid_block, try_tokenize_mermaid_kanban,
    try_tokenize_mermaid_mindmap, try_tokenize_mermaid_packet, try_tokenize_mermaid_timeline,
    try_tokenize_mermaid_eventmodeling, try_tokenize_mermaid_radar, try_tokenize_mermaid_xychart,
    try_tokenize_mermaid_treemap, try_tokenize_mermaid_venn, try_tokenize_mermaid_ishikawa,
    try_tokenize_mermaid_wardley, try_tokenize_mermaid_cynefin, try_tokenize_mermaid_treeview,
    try_tokenize_mermaid_swimlane, try_tokenize_mermaid_railroad,
    try_tokenize_mermaid_railroad_ebnf, try_tokenize_mermaid_railroad_abnf,
    try_tokenize_mermaid_railroad_peg,
    try_tokenize_mermaid_info,
    try_tokenize_mermaid_er,
    try_tokenize_mermaid_zenuml,
};
use parser::grammar_parser::{GrammarASTNode, GrammarParser, DEFAULT_MAX_RULE_DEPTH};

const PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/mermaid.grammar");
const PIE_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/pie.grammar");
const SANKEY_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/sankey.grammar");
const GITGRAPH_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/gitgraph.grammar");
const ER_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/er.grammar");
const C4_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/c4.grammar");
const SEQUENCE_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/sequence.grammar");
const STATE_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/state.grammar");
const QUADRANT_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/quadrant.grammar");
const JOURNEY_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/journey.grammar");
const TIMELINE_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/timeline.grammar");
const MINDMAP_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/mindmap.grammar");
const BLOCK_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/block.grammar");
const PACKET_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/packet.grammar");
const KANBAN_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/kanban.grammar");
const ARCHITECTURE_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/architecture.grammar");
const RADAR_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/radar.grammar");
const EVENTMODELING_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/eventmodeling.grammar");
const TREEMAP_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/treemap.grammar");
const VENN_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/venn.grammar");
const ISHIKAWA_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/ishikawa.grammar");
const WARDLEY_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/wardley.grammar");
const CYNEFIN_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/cynefin.grammar");
const TREEVIEW_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/treeview.grammar");
const SWIMLANE_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/swimlane.grammar");
const RAILROAD_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/railroad.grammar");
const RAILROAD_EBNF_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-ebnf.grammar");
const RAILROAD_ABNF_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-abnf.grammar");
const RAILROAD_PEG_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-peg.grammar");
const INFO_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/info.grammar");
const ZENUML_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/zenuml.grammar");
const REQUIREMENT_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/requirement.grammar");
const XYCHART_PARSER_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/xychart.grammar");
const GANTT_PARSER_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/gantt.grammar");

/// Recursion-depth cap for the Mermaid [`GrammarParser`] — see
/// [`GrammarParser::with_max_depth`] for why this guard exists at all (deep
/// recursion through `parse_rule` can overflow the *native* thread stack —
/// an uncatchable process abort — before this crate's own callers get a
/// chance to report anything). Before this constant was applied,
/// `create_mermaid_parser` never called `with_max_depth` at all.
///
/// Unlike every other crate in this hardening pass, `mermaid.grammar`
/// (read in full: 39 lines) has **no self-referential production at all**
/// — `document -> statement -> (edge_stmt | node_stmt)`, `edge_stmt ->
/// edge_segment { edge_segment }`, `node_ref -> node_shape`: every
/// production either bottoms out in tokens or repeats flatly via EBNF
/// `{ x }`, which costs zero native stack regardless of width (confirmed
/// in `reduce-parser`'s own `MAX_RULE_DEPTH` doc comment via a throwaway
/// probe grammar). There is no adversarial input shape that can drive this
/// specific grammar's own recursion arbitrarily deep. `DEFAULT_MAX_RULE_DEPTH`
/// (128) is used here as pure defense-in-depth — a cheap, harmless backstop
/// consistent with every other `GrammarParser` construction site in this
/// repo now calling `with_max_depth`, not a response to a measured risk.
const MAX_RULE_DEPTH: usize = DEFAULT_MAX_RULE_DEPTH;

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.col, self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Clone, Debug, PartialEq)]
struct MermaidNodeRef {
    id: String,
    label: Option<String>,
    shape: Option<DiagramShape>,
}

struct TokenCursor {
    tokens: Vec<Token>,
    index: usize,
}

#[derive(Default)]
struct DiagramBuilder {
    nodes: Vec<GraphNode>,
    edges: Vec<GraphEdge>,
    node_indices: HashMap<String, usize>,
}

impl DiagramBuilder {
    fn upsert_node(&mut self, node_ref: MermaidNodeRef) {
        if let Some(index) = self.node_indices.get(&node_ref.id).copied() {
            if let Some(label) = node_ref.label {
                self.nodes[index].label = DiagramLabel::new(label);
            }
            if let Some(shape) = node_ref.shape {
                self.nodes[index].shape = Some(shape);
            }
            return;
        }

        let label = node_ref.label.unwrap_or_else(|| node_ref.id.clone());
        let index = self.nodes.len();
        self.node_indices.insert(node_ref.id.clone(), index);
        self.nodes.push(GraphNode {
            id: node_ref.id,
            label: DiagramLabel::new(label),
            shape: node_ref.shape,
            style: None,
            classes: Vec::new(),
            icon: None,
        });
    }
}

impl TokenCursor {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, index: 0 }
    }

    fn current(&self) -> &Token {
        &self.tokens[self.index]
    }

    fn advance(&mut self) -> &Token {
        let token = &self.tokens[self.index];
        if token.type_ != TokenType::Eof {
            self.index += 1;
        }
        token
    }

    fn consume_if(&mut self, name: &str) -> Option<Token> {
        if token_name(self.current()) == name {
            Some(self.advance().clone())
        } else {
            None
        }
    }

    fn skip_terminators(&mut self) {
        while matches!(token_name(self.current()), "NEWLINE" | "SEMICOLON") {
            self.advance();
        }
    }

    fn at_eof(&self) -> bool {
        self.current().type_ == TokenType::Eof
    }

    fn expect_keyword(&mut self, value: &str) -> Result<Token, ParseError> {
        let token = self.current();
        if token.type_ == TokenType::Keyword && token.value == value {
            Ok(self.advance().clone())
        } else {
            Err(token_error(
                token,
                format!("expected Mermaid keyword {value:?}, got {:?}", token.value),
            ))
        }
    }

    fn expect_name_or_node_ref(&self) -> Result<(), ParseError> {
        let token = self.current();
        if token_name(token) == "NAME" {
            Ok(())
        } else {
            Err(token_error(
                token,
                format!("expected NAME or node_ref, got {:?}", token.value),
            ))
        }
    }
}

pub fn create_mermaid_parser(source: &str) -> GrammarParser {
    let tokens = tokenize_mermaid(source);
    let grammar = parse_parser_grammar(PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse mermaid.grammar: {e}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH)
}

pub fn parse_mermaid_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let mut parser = create_mermaid_parser(source);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_pie_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = tokenize_mermaid_pie(source);
    let grammar = parse_parser_grammar(PIE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse pie.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_sankey_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = tokenize_mermaid_sankey(source);
    let grammar = parse_parser_grammar(SANKEY_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse sankey.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_gitgraph_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = tokenize_mermaid_gitgraph(source);
    let grammar = parse_parser_grammar(GITGRAPH_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse gitgraph.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_er_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = try_tokenize_mermaid_er(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(ER_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse er.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_c4_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = tokenize_mermaid_c4(source);
    let grammar = parse_parser_grammar(C4_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse c4.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_sequence_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens = tokenize_mermaid_sequence(&preprocessed.source);
    let grammar = parse_parser_grammar(SEQUENCE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse sequence.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_state_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens = tokenize_mermaid_state(&preprocessed.source);
    let grammar = parse_parser_grammar(STATE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse state.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_quadrant_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = try_tokenize_mermaid_quadrant(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(QUADRANT_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse quadrant.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_xychart_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let tokens = try_tokenize_mermaid_xychart(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(XYCHART_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|e| panic!("Failed to parse xychart.grammar: {e}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|e| ParseError {
        message: e.message,
        line: e.token.line,
        col: e.token.column,
    })
}

pub fn parse_mermaid_gantt_ast(source: &str) -> Result<GrammarASTNode, ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens = try_tokenize_mermaid_gantt(&preprocessed.source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(GANTT_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse gantt.grammar: {error}"));
    let mut parser = GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })
}

pub fn parse_to_diagram(source: &str) -> Result<GraphDiagram, ParseError> {
    let mut cursor = TokenCursor::new(tokenize_mermaid(source));
    cursor.skip_terminators();

    let direction = parse_header(&mut cursor)?;
    let mut builder = DiagramBuilder::default();

    cursor.skip_terminators();

    let mut accessibility_title = None;
    let mut accessibility_description = None;
    while !cursor.at_eof() {
        match token_name(cursor.current()) {
            "ACCESSIBILITY_TITLE" => {
                let token = cursor.advance();
                if accessibility_title.is_some() {
                    return Err(token_error(token, "accTitle may appear only once"));
                }
                accessibility_title = Some(metadata_value(token, "accTitle")?);
            }
            "ACCESSIBILITY_DESCRIPTION" => {
                let token = cursor.advance();
                if accessibility_description.is_some() {
                    return Err(token_error(token, "accDescr may appear only once"));
                }
                accessibility_description = Some(metadata_value(token, "accDescr")?);
            }
            _ => lower_statement(&mut cursor, &mut builder)?,
        }
        cursor.skip_terminators();
    }

    Ok(GraphDiagram {
        direction,
        requested_width: None,
        hide_empty_descriptions: false,
        title: None,
        accessibility_title,
        accessibility_description,
        links: Vec::new(),
        groups: Vec::new(),
        nodes: builder.nodes,
        edges: builder.edges,
    })
}

fn metadata_value(token: &Token, keyword: &str) -> Result<String, ParseError> {
    token
        .value
        .split_once(':')
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| token_error(token, format!("{keyword} requires non-empty text")))
}

fn parse_header(cursor: &mut TokenCursor) -> Result<DiagramDirection, ParseError> {
    let token = cursor.current();
    if token.type_ == TokenType::Keyword && token.value == "flowchart" {
        cursor.expect_keyword("flowchart")?;
    } else {
        cursor.expect_keyword("graph")?;
    }

    cursor
        .consume_if("DIRECTION")
        .map(|token| direction_from_token(&token))
        .transpose()?
        .map_or(Ok(DiagramDirection::Tb), Ok)
}

fn lower_statement(
    cursor: &mut TokenCursor,
    builder: &mut DiagramBuilder,
) -> Result<(), ParseError> {
    cursor.expect_name_or_node_ref()?;
    let mut previous = parse_node_ref(cursor)?;
    builder.upsert_node(previous.clone());

    while is_edge_operator(cursor.current()) {
        let (kind, label) = parse_edge_op(cursor)?;
        let target = parse_node_ref(cursor)?;
        builder.upsert_node(target.clone());
        builder.edges.push(GraphEdge {
            id: None,
            from: previous.id.clone(),
            to: target.id.clone(),
            label: label.map(DiagramLabel::new),
            kind,
            style: None,
        });
        previous = target;
    }

    Ok(())
}

fn parse_edge_op(cursor: &mut TokenCursor) -> Result<(EdgeKind, Option<String>), ParseError> {
    let token = cursor.advance().clone();
    let kind = match token_name(&token) {
        "ARROW" => EdgeKind::Directed,
        "LINE" => EdgeKind::Undirected,
        other => {
            return Err(token_error(
                &token,
                format!("unsupported Mermaid edge operator: {other}"),
            ));
        }
    };

    let label = cursor
        .consume_if("EDGE_LABEL")
        .map(|token| strip_edge_label(&token.value));

    Ok((kind, label))
}

fn parse_node_ref(cursor: &mut TokenCursor) -> Result<MermaidNodeRef, ParseError> {
    let token = cursor.current();
    if token_name(token) != "NAME" {
        return Err(token_error(token, "missing node id"));
    }

    let id = cursor.advance().value.clone();
    let mut result = MermaidNodeRef {
        id,
        label: None,
        shape: None,
    };

    if let Some(token) = cursor
        .consume_if("CIRCLE")
        .or_else(|| cursor.consume_if("ROUND"))
        .or_else(|| cursor.consume_if("RECT"))
        .or_else(|| cursor.consume_if("DIAMOND"))
    {
        let (label, shape) = parse_node_shape_token(&token)?;
        result.label = Some(label);
        result.shape = Some(shape);
    }

    Ok(result)
}

fn parse_node_shape_token(token: &Token) -> Result<(String, DiagramShape), ParseError> {
    match token_name(token) {
        "RECT" => Ok((strip_wrapped(&token.value, 1, 1), DiagramShape::Rect)),
        "ROUND" => Ok((strip_wrapped(&token.value, 1, 1), DiagramShape::RoundedRect)),
        "CIRCLE" => Ok((strip_wrapped(&token.value, 2, 2), DiagramShape::Ellipse)),
        "DIAMOND" => Ok((strip_wrapped(&token.value, 1, 1), DiagramShape::Diamond)),
        other => Err(token_error(
            token,
            format!("unsupported Mermaid node shape: {other}"),
        )),
    }
}

fn direction_from_token(token: &Token) -> Result<DiagramDirection, ParseError> {
    match token.value.to_ascii_uppercase().as_str() {
        "TB" | "TD" => Ok(DiagramDirection::Tb),
        "BT" => Ok(DiagramDirection::Bt),
        "LR" => Ok(DiagramDirection::Lr),
        "RL" => Ok(DiagramDirection::Rl),
        other => Err(token_error(
            token,
            format!("unsupported Mermaid direction: {other}"),
        )),
    }
}

fn strip_wrapped(raw: &str, prefix: usize, suffix: usize) -> String {
    raw[prefix..raw.len() - suffix].trim().to_string()
}

fn strip_edge_label(raw: &str) -> String {
    strip_wrapped(raw, 1, 1)
}

fn token_error(token: &Token, message: impl Into<String>) -> ParseError {
    ParseError {
        message: message.into(),
        line: token.line,
        col: token.column,
    }
}

fn is_edge_operator(token: &Token) -> bool {
    matches!(token_name(token), "ARROW" | "LINE")
}

fn token_name(token: &Token) -> &str {
    token.type_name.as_deref().unwrap_or(match token.type_ {
        TokenType::Name => "NAME",
        TokenType::Number => "NUMBER",
        TokenType::String => "STRING",
        TokenType::Keyword => "KEYWORD",
        TokenType::Plus => "PLUS",
        TokenType::Minus => "MINUS",
        TokenType::Star => "STAR",
        TokenType::Slash => "SLASH",
        TokenType::Colon => "COLON",
        TokenType::Comma => "COMMA",
        TokenType::Equals => "EQUALS",
        TokenType::LParen => "LPAREN",
        TokenType::RParen => "RPAREN",
        TokenType::LBrace => "LBRACE",
        TokenType::RBrace => "RBRACE",
        TokenType::LBracket => "LBRACKET",
        TokenType::RBracket => "RBRACKET",
        TokenType::Dot => "DOT",
        TokenType::Newline => "NEWLINE",
        TokenType::Semicolon => "SEMICOLON",
        TokenType::Eof => "EOF",
        _ => "TOKEN",
    })
}

// ============================================================================
// DG04 — Extended Mermaid parsers for Chart, Structural, and Temporal families
// ============================================================================

use diagram_ir::{
    ArchitectureConfig, ArchitectureServiceMetadata, Axis, AxisKind, C4NodeMetadata,
    C4RelationshipMetadata, ChartDataPoint, ChartDiagram,
    ChartKind,
    ChartOrientation, ChartSeries,
    Compartment, CompartmentKind, GanttConfig, GanttDateFormat, GanttDateFormatPart, GanttDiagram, GanttDisplayMode, GanttDuration, GanttDurationUnit, GanttSection, GanttTask, GitBranch, GitCommitType,
    EventModelConfig, EventModelDataBlock, EventModelDiagram, EventModelEntity, EventModelEntityKind, EventModelFrame, EventModelGwt, EventModelGwtStatement, EventModelNote, EventModelStyles, GitDiagram, GitEvent, JourneyConfig,
    JourneyDiagram, JourneySection, JourneyTask, PieSlice,
    QuadrantConfig, QuadrantPoint, RadarConfig, RadarGraticule, RelKind,
    RequirementElementMetadata, RequirementKind,
    RequirementMetadata, RequirementRisk, RequirementVerifyMethod, SankeyFlow, SankeyNode,
    SequenceArrowhead, SequenceBlockKind, SequenceCentralConnection, SequenceDiagram,
    SequenceEvent, SequenceLineStyle, SequenceLink, SequenceNotePlacement, SequenceParticipant,
    SequenceParticipantGroup, SequenceParticipantKind, SequenceProperty, SequenceTextWrap,
    SeriesKind, StructuralAlignment, StructuralAlignmentAxis, StructuralDiagram, StructuralGroup,
    StructuralGroupMetadata, StructuralKind, StructuralNode,
    GanttTaskTags, StructuralNodeKind, StructuralNodeMetadata, StructuralPort,
    StructuralRelationship, StructuralRelationshipMetadata, StructuralRouting, TaskEnd, TaskStart,
    TemporalBody, TemporalDiagram,
    TemporalKind, TimelineConfig, TimelineDiagram, TimelineDirection,
    TimelinePeriod, TimelineSection, TreemapDiagram, TreemapNode, VennConfig, VennDiagram, VennRegion,
    VennStyle, VennText, XyAxisConfig, XyChartConfig,
    CynefinConfig, CynefinDiagram, CynefinDomain, CynefinStyle, CynefinTransition, IshikawaCause, IshikawaConfig, IshikawaDiagram, IshikawaLook,
    WardleyAnnotation, WardleyConfig, WardleyDiagram, WardleyEvolution, WardleyForce, WardleyForceKind, WardleyLink, WardleyLinkFlow, WardleyNode, WardleyNote, WardleyPipeline, WardleySourceStrategy, WardleyTheme, TreeViewConfig, TreeViewDiagram, TreeViewNode,
    TreeViewNodeKind, TreeViewTheme,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MermaidDiagramType {
    Flowchart,
    Sequence,
    Class,
    State,
    Er,
    Journey,
    Gantt,
    Pie,
    Quadrant,
    Requirement,
    GitGraph,
    C4,
    Mindmap,
    Timeline,
    Sankey,
    XyChart,
    Block,
    Packet,
    Kanban,
    Architecture,
    Radar,
    EventModeling,
    Treemap,
    Venn,
    Ishikawa,
    Wardley,
    Cynefin,
    TreeView,
    Swimlane,
    Railroad,
    Info,
    ZenUml,
}

impl MermaidDiagramType {
    pub fn canonical_id(self) -> &'static str {
        match self {
            Self::Flowchart => "flowchart",
            Self::Sequence => "sequence",
            Self::Class => "class",
            Self::State => "state",
            Self::Er => "er",
            Self::Journey => "journey",
            Self::Gantt => "gantt",
            Self::Pie => "pie",
            Self::Quadrant => "quadrant",
            Self::Requirement => "requirement",
            Self::GitGraph => "gitgraph",
            Self::C4 => "c4",
            Self::Mindmap => "mindmap",
            Self::Timeline => "timeline",
            Self::Sankey => "sankey",
            Self::XyChart => "xychart",
            Self::Block => "block",
            Self::Packet => "packet",
            Self::Kanban => "kanban",
            Self::Architecture => "architecture",
            Self::Radar => "radar",
            Self::EventModeling => "eventmodeling",
            Self::Treemap => "treemap",
            Self::Venn => "venn",
            Self::Ishikawa => "ishikawa",
            Self::Wardley => "wardley",
            Self::Cynefin => "cynefin",
            Self::TreeView => "treeview",
            Self::Swimlane => "swimlane",
            Self::Railroad => "railroad",
            Self::Info => "info",
            Self::ZenUml => "zenuml",
        }
    }

    pub fn has_native_pipeline(self) -> bool {
        matches!(
            self,
            Self::Flowchart
                | Self::Class
                | Self::C4
                | Self::Er
                | Self::Gantt
                | Self::GitGraph
                | Self::Journey
                | Self::Mindmap
                | Self::Block
                | Self::Packet
                | Self::Kanban
                | Self::Architecture
                | Self::Radar
                | Self::EventModeling
                | Self::Treemap
                | Self::Venn
                | Self::Ishikawa
                | Self::Wardley
                | Self::Cynefin
                | Self::TreeView
                | Self::Swimlane
                | Self::Railroad
                | Self::Info
                | Self::ZenUml
                | Self::Timeline
                | Self::Requirement
                | Self::Pie
                | Self::Quadrant
                | Self::Sequence
                | Self::State
                | Self::Sankey
                | Self::XyChart
        )
    }
}

/// Union of all Mermaid diagram variants that `parse_any_mermaid` can return.
#[allow(clippy::large_enum_variant)]
pub enum MermaidDiagram {
    Graph(GraphDiagram),
    Chart(ChartDiagram),
    Sequence(SequenceDiagram),
    Structural(StructuralDiagram),
    Temporal(TemporalDiagram),
    Grid(GridDiagram),
    Packet(PacketDiagram),
    Board(BoardDiagram),
    EventModel(EventModelDiagram),
    Treemap(TreemapDiagram),
    Venn(VennDiagram),
    Ishikawa(IshikawaDiagram),
    Wardley(WardleyDiagram),
    Cynefin(CynefinDiagram),
    TreeView(TreeViewDiagram),
    Swimlane(SwimlaneDiagram),
    Railroad(RailroadDiagram),
    Info(InfoDiagram),
}

/// Detect a Mermaid 11.16.1 diagram family from its header.
///
/// Detection also skips leading YAML front matter, Mermaid directives,
/// comments, and blank lines. A recognized family may still be reported as
/// unsupported by [`parse_any_mermaid`] while its semantic IR is implemented.
pub fn detect_mermaid_type(source: &str) -> Result<MermaidDiagramType, ParseError> {
    let first = first_keyword(source);
    if first.eq_ignore_ascii_case("sequenceDiagram") {
        return Ok(MermaidDiagramType::Sequence);
    }
    if first.eq_ignore_ascii_case("quadrantChart") {
        return Ok(MermaidDiagramType::Quadrant);
    }
    if first.eq_ignore_ascii_case("journey") {
        return Ok(MermaidDiagramType::Journey);
    }
    if first.eq_ignore_ascii_case("requirement") || first.eq_ignore_ascii_case("requirementDiagram")
    {
        return Ok(MermaidDiagramType::Requirement);
    }
    if first.eq_ignore_ascii_case("erDiagram") {
        return Ok(MermaidDiagramType::Er);
    }
    let diagram_type = match first.as_str() {
        "flowchart" | "graph" | "flowchart-elk" => MermaidDiagramType::Flowchart,
        "classDiagram" | "classDiagram-v2" => MermaidDiagramType::Class,
        "stateDiagram" | "stateDiagram-v2" => MermaidDiagramType::State,
        "erDiagram" => MermaidDiagramType::Er,
        "journey" => MermaidDiagramType::Journey,
        "gantt" => MermaidDiagramType::Gantt,
        "pie" => MermaidDiagramType::Pie,
        "quadrantChart" => MermaidDiagramType::Quadrant,
        "requirement" | "requirementDiagram" => MermaidDiagramType::Requirement,
        "gitGraph" => MermaidDiagramType::GitGraph,
        "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
            MermaidDiagramType::C4
        }
        "mindmap" => MermaidDiagramType::Mindmap,
        "timeline" => MermaidDiagramType::Timeline,
        "sankey" | "sankey-beta" => MermaidDiagramType::Sankey,
        "xychart" | "xychart-beta" => MermaidDiagramType::XyChart,
        "block" | "block-beta" => MermaidDiagramType::Block,
        "packet" | "packet-beta" => MermaidDiagramType::Packet,
        "kanban" => MermaidDiagramType::Kanban,
        "architecture" | "architecture-beta" => MermaidDiagramType::Architecture,
        "radar-beta" => MermaidDiagramType::Radar,
        "eventmodeling" => MermaidDiagramType::EventModeling,
        "treemap" | "treemap-beta" => MermaidDiagramType::Treemap,
        "venn-beta" => MermaidDiagramType::Venn,
        "ishikawa" | "ishikawa-beta" => MermaidDiagramType::Ishikawa,
        "wardley-beta" => MermaidDiagramType::Wardley,
        "cynefin-beta" => MermaidDiagramType::Cynefin,
        "treeView-beta" => MermaidDiagramType::TreeView,
        "swimlane-beta" => MermaidDiagramType::Swimlane,
        "railroad-beta" | "railroad-ebnf-beta" | "railroad-abnf-beta" | "railroad-peg-beta" => {
            MermaidDiagramType::Railroad
        }
        "info" => MermaidDiagramType::Info,
        "zenuml" => MermaidDiagramType::ZenUml,
        other => {
            return Err(ParseError {
                message: format!("Unknown Mermaid diagram type: {other:?}"),
                line: 1,
                col: 1,
            });
        }
    };

    Ok(diagram_type)
}

/// Dispatch a recognized Mermaid family to its semantic parser.
pub fn parse_any_mermaid(source: &str) -> Result<MermaidDiagram, ParseError> {
    let diagram_type = detect_mermaid_type(source)?;
    match diagram_type {
        MermaidDiagramType::Flowchart => parse_to_diagram(source).map(MermaidDiagram::Graph),
        MermaidDiagramType::Class => parse_class_diagram(source).map(MermaidDiagram::Structural),
        MermaidDiagramType::C4 => parse_c4_diagram(source).map(MermaidDiagram::Structural),
        MermaidDiagramType::Er => parse_er_diagram(source).map(MermaidDiagram::Structural),
        MermaidDiagramType::Requirement => {
            parse_requirement_diagram(source).map(MermaidDiagram::Structural)
        }
        MermaidDiagramType::XyChart => parse_xychart(source).map(MermaidDiagram::Chart),
        MermaidDiagramType::Pie => parse_pie(source).map(MermaidDiagram::Chart),
        MermaidDiagramType::Quadrant => parse_quadrant_chart(source).map(MermaidDiagram::Chart),
        MermaidDiagramType::Sequence => {
            parse_sequence_diagram(source).map(MermaidDiagram::Sequence)
        }
        MermaidDiagramType::State => parse_state_diagram(source).map(MermaidDiagram::Graph),
        MermaidDiagramType::Sankey => parse_sankey(source).map(MermaidDiagram::Chart),
        MermaidDiagramType::GitGraph => parse_gitgraph(source).map(|git| {
            let title = git.title.clone();
            MermaidDiagram::Temporal(TemporalDiagram {
                kind: TemporalKind::Git,
                title,
                body: TemporalBody::Git(git),
            })
        }),
        MermaidDiagramType::Gantt => parse_gantt(source).map(|g| {
            let title = g.title.clone();
            MermaidDiagram::Temporal(TemporalDiagram {
                kind: TemporalKind::Gantt,
                title,
                body: TemporalBody::Gantt(g),
            })
        }),
        MermaidDiagramType::Journey => parse_journey(source).map(|(title, journey)| {
            MermaidDiagram::Temporal(TemporalDiagram {
                kind: TemporalKind::Journey,
                title,
                body: TemporalBody::Journey(Box::new(journey)),
            })
        }),
        MermaidDiagramType::Timeline => parse_timeline(source).map(|(title, timeline)| {
            MermaidDiagram::Temporal(TemporalDiagram {
                kind: TemporalKind::Timeline,
                title,
                body: TemporalBody::Timeline(timeline),
            })
        }),
        MermaidDiagramType::Mindmap => parse_mindmap(source).map(MermaidDiagram::Graph),
        MermaidDiagramType::Block => parse_block(source).map(MermaidDiagram::Grid),
        MermaidDiagramType::Packet => parse_packet(source).map(MermaidDiagram::Packet),
        MermaidDiagramType::Kanban => parse_kanban(source).map(MermaidDiagram::Board),
        MermaidDiagramType::Architecture => {
            parse_architecture(source).map(MermaidDiagram::Structural)
        }
        MermaidDiagramType::Radar => parse_radar(source).map(MermaidDiagram::Chart),
        MermaidDiagramType::EventModeling => {
            parse_event_modeling(source).map(MermaidDiagram::EventModel)
        }
        MermaidDiagramType::Treemap => parse_treemap(source).map(MermaidDiagram::Treemap),
        MermaidDiagramType::Venn => parse_venn(source).map(MermaidDiagram::Venn),
        MermaidDiagramType::Ishikawa => parse_ishikawa(source).map(MermaidDiagram::Ishikawa),
        MermaidDiagramType::Wardley => parse_wardley(source).map(MermaidDiagram::Wardley),
        MermaidDiagramType::Cynefin => parse_cynefin(source).map(MermaidDiagram::Cynefin),
        MermaidDiagramType::TreeView => parse_treeview(source).map(MermaidDiagram::TreeView),
        MermaidDiagramType::Swimlane => parse_swimlane(source).map(MermaidDiagram::Swimlane),
        MermaidDiagramType::Railroad => parse_railroad(source).map(MermaidDiagram::Railroad),
        MermaidDiagramType::Info => parse_info(source).map(MermaidDiagram::Info),
        MermaidDiagramType::ZenUml => parse_zenuml(source).map(MermaidDiagram::Sequence),
    }
}

#[derive(Clone)]
enum ZenumlScope {
    Activation { participant: String, caller: String },
    Block(SequenceBlockKind),
}

/// Parse ZenUML messages and nested synchronous/control scopes into shared sequence IR.
pub fn parse_zenuml(source: &str) -> Result<SequenceDiagram, ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_zenuml(&prepared)
        .map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(ZENUML_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse zenuml.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;

    let mut diagram = SequenceDiagram {
        title: None, accessibility_title: None, accessibility_description: None,
        auto_number: false, auto_number_start: 1.0, auto_number_step: 1.0,
        participants: Vec::new(), participant_groups: Vec::new(), events: Vec::new(),
    };
    let mut participant_indices = HashMap::new();
    let mut header_seen = false;
    let mut scopes = Vec::<ZenumlScope>::new();
    let mut pending_comments = Vec::<String>::new();
    let mut pending_reply = false;
    for raw_line in prepared.lines() {
        let line = raw_line.trim();
        if line.is_empty() { continue; }
        if let Some(comment) = line.strip_prefix("//") {
            pending_comments.push(comment.trim().to_string());
            continue;
        }
        let (line, inline_comment) = split_zenuml_inline_comment(line);
        if let Some(comment) = inline_comment {
            pending_comments.push(comment.to_string());
        }
        let line = line.trim();
        if line.is_empty() { continue; }
        let line = line.strip_suffix(';').map(str::trim).unwrap_or(line);
        if !header_seen {
            header_seen = line == "zenuml";
            continue;
        }
        if let Some(title) = line.strip_prefix("title ") {
            diagram.title = Some(title.trim().to_string());
            pending_comments.clear();
            continue;
        }
        if line.starts_with('}') {
            let suffix = line.strip_prefix('}').map(str::trim).unwrap_or("");
            if suffix.starts_with("else") || suffix.starts_with("catch") || suffix.starts_with("finally") {
                if !matches!(scopes.last(), Some(ZenumlScope::Block(_))) {
                    return Err(ParseError { message: "ZenUML branch outside a control fragment".into(), line: 1, col: 1 });
                }
                diagram.events.push(SequenceEvent::BlockBranch {
                    label: suffix.trim_end_matches('{').trim().to_string(),
                    wrap: SequenceTextWrap::Default,
                });
            } else {
                let scope = scopes.pop().ok_or_else(|| ParseError {
                    message: "unexpected ZenUML scope terminator".into(), line: 1, col: 1,
                })?;
                match scope {
                    ZenumlScope::Activation { participant, .. } => diagram.events.push(
                        SequenceEvent::Activation { participant, active: false }),
                    ZenumlScope::Block(kind) => diagram.events.push(SequenceEvent::BlockEnd { kind }),
                }
            }
            pending_comments.clear();
            continue;
        }
        if let Some((kind, label)) = parse_zenuml_control(line) {
            push_zenuml_comments(&mut diagram, &scopes, &mut pending_comments, &[]);
            diagram.events.push(SequenceEvent::BlockStart {
                kind: kind.clone(), label, wrap: SequenceTextWrap::Default, fill: None,
            });
            scopes.push(ZenumlScope::Block(kind));
            continue;
        }
        if let Some((binding, class_name)) = parse_zenuml_creation(line) {
            let active_parent = scopes.iter().rev().find_map(|scope| match scope {
                ZenumlScope::Activation { participant, .. } => Some(participant.clone()),
                ZenumlScope::Block(_) => None,
            }).unwrap_or_else(|| binding.clone());
            push_zenuml_comments(&mut diagram, &scopes, &mut pending_comments, &[&binding]);
            upsert_sequence_participant(
                &mut diagram,
                &mut participant_indices,
                binding.clone(),
                class_name,
                SequenceTextWrap::Default,
                SequenceParticipantKind::Participant,
            );
            diagram.events.push(SequenceEvent::ParticipantCreated { participant: binding.clone() });
            if line.contains('{') {
                diagram.events.push(SequenceEvent::Activation { participant: binding.clone(), active: true });
                scopes.push(ZenumlScope::Activation { participant: binding, caller: active_parent });
            }
            continue;
        }
        let return_line = line.strip_prefix("@return").map(str::trim).unwrap_or(line);
        if return_line.starts_with("return") {
            let active = scopes.iter().rev().find_map(|scope| match scope {
                ZenumlScope::Activation { participant, caller } => Some((participant.clone(), caller.clone())),
                ZenumlScope::Block(_) => None,
            });
            if let Some((from, to)) = active {
                push_zenuml_comments(&mut diagram, &scopes, &mut pending_comments, &[&from, &to]);
                diagram.events.push(zenuml_reply(&from, &to, return_line));
            }
            continue;
        }
        if matches!(line.to_ascii_lowercase().as_str(), "@return" | "@reply") {
            pending_reply = true;
            continue;
        }
        if let Some(declaration) = line.strip_prefix('@') {
            let (annotation, id) = declaration.split_once(char::is_whitespace)
                .ok_or_else(|| ParseError { message: "invalid ZenUML participant annotator".into(), line: 1, col: 1 })?;
            let kind = match annotation {
                "Actor" => SequenceParticipantKind::Actor,
                "Boundary" => SequenceParticipantKind::Boundary,
                "Control" => SequenceParticipantKind::Control,
                "Entity" => SequenceParticipantKind::Entity,
                "Database" => SequenceParticipantKind::Database,
                "Collections" => SequenceParticipantKind::Collections,
                "Queue" => SequenceParticipantKind::Queue,
                "Starter" => SequenceParticipantKind::Participant,
                _ => SequenceParticipantKind::Participant,
            };
            upsert_sequence_participant(&mut diagram, &mut participant_indices, id.trim().into(), id.trim().into(), SequenceTextWrap::Default, kind);
            pending_comments.clear();
            continue;
        }
        if let Some((message_head, label)) = line.split_once(':') {
            if let Some((from, to)) = message_head.split_once("->") {
                let from = from.trim(); let to = to.trim();
                push_zenuml_comments(&mut diagram, &scopes, &mut pending_comments, &[from, to]);
                ensure_sequence_participant(&mut diagram, &mut participant_indices, from);
                ensure_sequence_participant(&mut diagram, &mut participant_indices, to);
                diagram.events.push(SequenceEvent::Message { from: from.into(), to: to.into(), label: label.trim().into(),
                    wrap: SequenceTextWrap::Default, line_style: if pending_reply { SequenceLineStyle::Dotted } else { SequenceLineStyle::Solid },
                    arrowhead: SequenceArrowhead::Open, bidirectional: false,
                    central_connection: SequenceCentralConnection::None, activate: false, deactivate: false });
                pending_reply = false;
                continue;
            }
        }
        let authored_call = line.split_once('{').map_or(line, |(call, _)| call).trim();
        let (assignment, call) = authored_call.split_once('=').map_or((None, authored_call), |(lhs, rhs)| (Some(lhs.trim()), rhs.trim()));
        if call.contains('.') || call.contains('(') {
            let (explicit_from, call) = call.split_once("->").map_or((None, call), |(from, call)| (Some(from.trim()), call.trim()));
            let open = call.find('(').unwrap_or(call.len());
            let head = call[..open].trim();
            let target = head.split('.').next().unwrap_or(head);
            let active_parent = scopes.iter().rev().find_map(|scope| match scope {
                ZenumlScope::Activation { participant, .. } => Some(participant.clone()),
                ZenumlScope::Block(_) => None,
            }).unwrap_or_else(|| target.to_string());
            let parent = explicit_from.unwrap_or(&active_parent);
            push_zenuml_comments(&mut diagram, &scopes, &mut pending_comments, &[parent, target]);
            ensure_sequence_participant(&mut diagram, &mut participant_indices, parent);
            ensure_sequence_participant(&mut diagram, &mut participant_indices, target);
            diagram.events.push(zenuml_message(parent, target, call));
            if let Some(reply_label) = assignment {
                diagram.events.push(zenuml_reply(target, parent, reply_label));
            }
            if line.contains('{') {
                diagram.events.push(SequenceEvent::Activation { participant: target.into(), active: true });
                scopes.push(ZenumlScope::Activation { participant: target.into(), caller: parent.into() });
                if let Some(return_text) = line.split_once('{').and_then(|(_, rest)| rest.split_once('}').map(|(body, _)| body.trim()))
                    .filter(|body| body.starts_with("return")) {
                    diagram.events.push(zenuml_reply(target, parent, return_text));
                    diagram.events.push(SequenceEvent::Activation { participant: target.into(), active: false });
                    scopes.pop();
                }
            }
            continue;
        }
        if let Some((id, label)) = line.split_once(" as ") {
            upsert_sequence_participant(&mut diagram, &mut participant_indices, id.trim().into(), label.trim().into(), SequenceTextWrap::Default, SequenceParticipantKind::Participant);
        } else {
            ensure_sequence_participant(&mut diagram, &mut participant_indices, line);
        }
        pending_comments.clear();
    }
    if !scopes.is_empty() {
        return Err(ParseError { message: "unterminated ZenUML scope".into(), line: 1, col: 1 });
    }
    Ok(diagram)
}

fn zenuml_message(from: &str, to: &str, label: &str) -> SequenceEvent {
    SequenceEvent::Message { from: from.into(), to: to.into(), label: label.into(),
        wrap: SequenceTextWrap::Default, line_style: SequenceLineStyle::Solid,
        arrowhead: SequenceArrowhead::Open, bidirectional: false,
        central_connection: SequenceCentralConnection::None, activate: false, deactivate: false }
}

fn zenuml_reply(from: &str, to: &str, label: &str) -> SequenceEvent {
    SequenceEvent::Message { from: from.into(), to: to.into(), label: label.into(),
        wrap: SequenceTextWrap::Default, line_style: SequenceLineStyle::Dotted,
        arrowhead: SequenceArrowhead::Open, bidirectional: false,
        central_connection: SequenceCentralConnection::None, activate: false, deactivate: false }
}

fn parse_zenuml_creation(line: &str) -> Option<(String, String)> {
    let (prefix, created) = line.split_once("new ")?;
    let class_name = created.split(['(', ' ', '{']).next()?.trim();
    if class_name.is_empty() { return None; }
    let binding = if prefix.trim().is_empty() {
        class_name
    } else {
        prefix.trim().strip_suffix('=')?.split_whitespace().last()?
    };
    Some((binding.to_string(), class_name.to_string()))
}

fn split_zenuml_inline_comment(line: &str) -> (&str, Option<&str>) {
    let bytes = line.as_bytes();
    let mut quote = None;
    let mut escaped = false;
    for index in 0..bytes.len().saturating_sub(1) {
        let byte = bytes[index];
        if escaped {
            escaped = false;
            continue;
        }
        if byte == b'\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if matches!(byte, b'\'' | b'"') {
            if quote == Some(byte) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(byte);
            }
            continue;
        }
        if quote.is_none() && byte == b'/' && bytes[index + 1] == b'/'
            && (index == 0 || bytes[index - 1].is_ascii_whitespace())
        {
            return (&line[..index], Some(line[index + 2..].trim()));
        }
    }
    (line, None)
}

fn push_zenuml_comments(
    diagram: &mut SequenceDiagram,
    scopes: &[ZenumlScope],
    comments: &mut Vec<String>,
    message_participants: &[&str],
) {
    if comments.is_empty() { return; }
    let participants = if message_participants.is_empty() {
        scopes.iter().rev().find_map(|scope| match scope {
            ZenumlScope::Activation { participant, .. } => Some(vec![participant.clone()]),
            ZenumlScope::Block(_) => None,
        }).unwrap_or_else(|| diagram.participants.iter().map(|participant| participant.id.clone()).collect())
    } else {
        message_participants.iter().map(|participant| (*participant).to_string()).collect()
    };
    if participants.is_empty() { return; }
    diagram.events.push(SequenceEvent::Note {
        participants, placement: SequenceNotePlacement::Over,
        text: comments.join("\n"), wrap: SequenceTextWrap::Default,
    });
    comments.clear();
}

fn parse_zenuml_control(line: &str) -> Option<(SequenceBlockKind, String)> {
    let authored = line.trim_end_matches('{').trim();
    let keyword = authored.split(['(', ' ']).next()?;
    let kind = match keyword {
        "if" => SequenceBlockKind::Alt,
        "while" | "for" | "forEach" | "foreach" | "loop" => SequenceBlockKind::Loop,
        "opt" => SequenceBlockKind::Opt,
        "par" => SequenceBlockKind::Par,
        "try" | "catch" | "finally" => SequenceBlockKind::Break,
        _ => return None,
    };
    Some((kind, authored.to_string()))
}

/// Parse Mermaid's complete 11.16.1 Info grammar and pin its injected version.
pub fn parse_info(source: &str) -> Result<InfoDiagram, ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_info(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(INFO_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse info.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;
    Ok(InfoDiagram { version: MERMAID_COMPATIBILITY_BASELINE.into() })
}

/// Parse the core Mermaid Architecture service/group/edge subset.
pub fn parse_architecture(source: &str) -> Result<StructuralDiagram, ParseError> {
    let architecture_config = parse_architecture_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_architecture(&prepared).map_err(|message| ParseError {
        message, line: 1, col: 1,
    })?;
    let grammar = parse_parser_grammar(ARCHITECTURE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse architecture.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message, line: error.token.line, col: error.token.column,
        })?;

    let mut diagram = StructuralDiagram {
        kind: StructuralKind::Architecture,
        architecture_config: Some(architecture_config),
        render_config: Default::default(),
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        direction: None,
        alignments: Vec::new(),
        nodes: Vec::new(),
        groups: Vec::new(),
        relationships: Vec::new(),
    };
    let mut ids = HashSet::new();
    let mut endpoint_ids = HashSet::new();
    for token in &tokens {
        match token.type_name.as_deref() {
            Some("TITLE_STATEMENT") => {
                diagram.title = Some(normalize_mermaid_line_breaks(
                    token.value["title".len()..].trim(),
                ));
            }
            Some("ACC_TITLE_STATEMENT") => {
                diagram.accessibility_title = token
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_STATEMENT") => {
                diagram.accessibility_description = token
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_BLOCK") => {
                let open = token
                    .value
                    .find('{')
                    .expect("architecture accessibility token requires '{'");
                let close = token
                    .value
                    .rfind('}')
                    .expect("architecture accessibility token requires '}'");
                diagram.accessibility_description = Some(
                    token.value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            _ => {}
        }
    }
    for token in tokens.iter().filter(|token| {
        matches!(
            token.type_name.as_deref(),
            Some(
                "JUNCTION_STATEMENT"
                    | "ALIGN_STATEMENT"
                    | "SERVICE_ICON_TEXT_STATEMENT"
                    | "EDGE_STATEMENT"
                    | "STATEMENT_LINE"
            )
        )
    }) {
        let statement = token.value.trim();
        if let Some(value) = statement.strip_prefix("group ") {
            let declaration = parse_architecture_declaration(token, value)?;
            if declaration.icon_text.is_some() {
                return Err(token_error(token, "architecture groups require named icons"));
            }
            validate_architecture_parent(token, declaration.parent.as_deref(), &diagram.groups)?;
            if !ids.insert(declaration.id.clone()) {
                return Err(token_error(token, "duplicate architecture identifier"));
            }
            diagram.groups.push(StructuralGroup {
                id: declaration.id,
                label: declaration.label,
                stereotype: None,
                metadata: declaration.icon.map(|icon_name| {
                    StructuralGroupMetadata::Architecture { icon_name }
                }),
                style: None,
                parent_group: declaration.parent,
            });
        } else if let Some(value) = statement.strip_prefix("service ") {
            let declaration = parse_architecture_declaration(token, value)?;
            validate_architecture_parent(token, declaration.parent.as_deref(), &diagram.groups)?;
            if !ids.insert(declaration.id.clone()) {
                return Err(token_error(token, "duplicate architecture identifier"));
            }
            endpoint_ids.insert(declaration.id.clone());
            let metadata = (declaration.icon.is_some() || declaration.icon_text.is_some()).then(|| {
                StructuralNodeMetadata::ArchitectureService(ArchitectureServiceMetadata {
                    icon_name: declaration.icon.clone(),
                    icon_text: declaration.icon_text.clone(),
                })
            });
            diagram.nodes.push(StructuralNode {
                id: declaration.id,
                label: declaration.label,
                stereotype: None,
                node_kind: StructuralNodeKind::Element,
                metadata,
                style: None,
                compartments: Vec::new(),
                parent_group: declaration.parent,
            });
        } else if let Some(value) = statement.strip_prefix("junction ") {
            let (id, parent) = parse_architecture_junction(token, value)?;
            validate_architecture_parent(token, parent.as_deref(), &diagram.groups)?;
            if !ids.insert(id.clone()) {
                return Err(token_error(token, "duplicate architecture identifier"));
            }
            endpoint_ids.insert(id.clone());
            diagram.nodes.push(StructuralNode {
                id,
                label: String::new(),
                stereotype: None,
                node_kind: StructuralNodeKind::Junction,
                metadata: None,
                style: None,
                compartments: Vec::new(),
                parent_group: parent,
            });
        } else if let Some(value) = statement.strip_prefix("align ") {
            diagram
                .alignments
                .push(parse_architecture_alignment(token, value, &endpoint_ids)?);
        } else {
            diagram.relationships.push(parse_architecture_edge(
                token,
                statement,
                &endpoint_ids,
                &diagram.nodes,
            )?);
        }
    }
    Ok(diagram)
}

fn parse_architecture_config(source: &str) -> ArchitectureConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "architecture"]);
    let architecture_source = mermaid_directive_object(source, "architecture")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key| {
        quadrant_directive_value(architecture_source, key).or_else(|| {
            architecture_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let positive_number = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let bounded_number = |key, minimum: f64, maximum: f64| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= minimum && *value <= maximum)
    };
    let boolean = |key| {
        value(key).and_then(|value| match value.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
    };
    let integer = |key| value(key).and_then(|value| value.parse::<i64>().ok());
    let defaults = ArchitectureConfig::default();
    ArchitectureConfig {
        icon_size: positive_number("iconSize").unwrap_or(defaults.icon_size),
        font_size: positive_number("fontSize").unwrap_or(defaults.font_size),
        node_separation: positive_number("nodeSeparation")
            .unwrap_or(defaults.node_separation),
        padding: positive_number("padding").unwrap_or(defaults.padding),
        ideal_edge_length_multiplier: positive_number("idealEdgeLengthMultiplier")
            .unwrap_or(defaults.ideal_edge_length_multiplier),
        edge_elasticity: bounded_number("edgeElasticity", 0.0, 1.0)
            .unwrap_or(defaults.edge_elasticity),
        num_iter: integer("numIter").filter(|value| *value > 0).unwrap_or(defaults.num_iter),
        randomize: boolean("randomize").unwrap_or(defaults.randomize),
        seed: integer("seed").unwrap_or(defaults.seed),
    }
}

fn parse_architecture_alignment(
    token: &Token,
    source: &str,
    endpoint_ids: &HashSet<String>,
) -> Result<StructuralAlignment, ParseError> {
    let mut words = source.split_whitespace();
    let axis = match words.next() {
        Some("row") => StructuralAlignmentAxis::Row,
        Some("column") => StructuralAlignmentAxis::Column,
        _ => return Err(token_error(token, "invalid architecture alignment axis")),
    };
    let members = words.map(str::to_string).collect::<Vec<_>>();
    if members.len() < 2 {
        return Err(token_error(token, "architecture alignment requires at least two members"));
    }
    let mut unique = HashSet::new();
    for member in &members {
        if !endpoint_ids.contains(member) {
            return Err(token_error(token, "architecture alignment members must be declared first"));
        }
        if !unique.insert(member) {
            return Err(token_error(token, "duplicate architecture alignment member"));
        }
    }
    Ok(StructuralAlignment { axis, members })
}

fn parse_architecture_junction(
    token: &Token,
    source: &str,
) -> Result<(String, Option<String>), ParseError> {
    let (id, parent) = match source.trim().split_once(" in ") {
        Some((id, parent)) => (id.trim(), Some(parent.trim())),
        None => (source.trim(), None),
    };
    if id.is_empty() || id.contains(char::is_whitespace) {
        return Err(token_error(token, "invalid architecture junction identifier"));
    }
    if matches!(id, "align" | "row" | "column") {
        return Err(token_error(token, "reserved architecture identifier"));
    }
    if parent.is_some_and(|parent| parent.is_empty() || parent.contains(char::is_whitespace)) {
        return Err(token_error(token, "invalid architecture parent group"));
    }
    Ok((id.to_string(), parent.map(str::to_string)))
}

struct ArchitectureDeclaration {
    id: String,
    icon: Option<String>,
    icon_text: Option<String>,
    label: String,
    parent: Option<String>,
}

fn parse_architecture_declaration(
    token: &Token,
    source: &str,
) -> Result<ArchitectureDeclaration, ParseError> {
    let id_end = source.find(|character: char| character == '(' || character == '[' || character.is_whitespace())
        .unwrap_or(source.len());
    let id = source[..id_end].trim().to_string();
    if id.is_empty() {
        return Err(token_error(token, "architecture declaration requires an identifier"));
    }
    if matches!(id.as_str(), "align" | "row" | "column") {
        return Err(token_error(token, "reserved architecture identifier"));
    }
    let mut rest = source[id_end..].trim_start();
    let mut icon_text = None;
    let icon = if rest.starts_with('(') {
        let end = rest.find(')').ok_or_else(|| token_error(token, "unterminated architecture icon"))?;
        let icon = rest[1..end].trim().to_string();
        rest = rest[end + 1..].trim_start();
        Some(icon)
    } else if rest.starts_with('"') || rest.starts_with('\'') {
        let (value, remainder) = parse_architecture_icon_text(token, rest)?;
        icon_text = Some(value);
        rest = remainder.trim_start();
        None
    } else {
        None
    };
    let label = if rest.starts_with('[') {
        let end = rest.find(']').ok_or_else(|| token_error(token, "unterminated architecture title"))?;
        let label = rest[1..end]
            .trim()
            .trim_matches(['"', '\''])
            .replace("\\\"", "\"")
            .replace("\\'", "'");
        rest = rest[end + 1..].trim_start();
        label
    } else {
        id.clone()
    };
    let parent = if let Some(value) = rest.strip_prefix("in ") {
        let parent = value.trim();
        if parent.is_empty() || parent.contains(char::is_whitespace) {
            return Err(token_error(token, "invalid architecture parent group"));
        }
        Some(parent.to_string())
    } else if rest.is_empty() {
        None
    } else {
        return Err(token_error(token, "unsupported architecture declaration suffix"));
    };
    Ok(ArchitectureDeclaration { id, icon, icon_text, label, parent })
}

fn parse_architecture_icon_text<'a>(
    token: &Token,
    source: &'a str,
) -> Result<(String, &'a str), ParseError> {
    let quote = source
        .chars()
        .next()
        .expect("architecture icon text starts with a quote");
    let mut escaped = false;
    let mut close = None;
    for (index, character) in source.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == quote {
            close = Some(index);
            break;
        }
    }
    let close = close.ok_or_else(|| token_error(token, "unterminated architecture icon text"))?;
    let mut value = String::new();
    let mut characters = source[1..close].chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            value.push(character);
            continue;
        }
        match characters.next() {
            Some('n') => value.push('\n'),
            Some('r') => value.push('\r'),
            Some('t') => value.push('\t'),
            Some(character) => value.push(character),
            None => value.push('\\'),
        }
    }
    Ok((value, &source[close + quote.len_utf8()..]))
}

fn validate_architecture_parent(
    token: &Token,
    parent: Option<&str>,
    groups: &[StructuralGroup],
) -> Result<(), ParseError> {
    if let Some(parent) = parent {
        if !groups.iter().any(|group| group.id == parent) {
            return Err(token_error(token, "architecture parent group must be declared first"));
        }
    }
    Ok(())
}

fn parse_architecture_edge(
    token: &Token,
    source: &str,
    ids: &HashSet<String>,
    nodes: &[StructuralNode],
) -> Result<StructuralRelationship, ParseError> {
    let source_end = source
        .find(char::is_whitespace)
        .ok_or_else(|| token_error(token, "invalid architecture edge"))?;
    let source_endpoint = &source[..source_end];
    let remainder = source[source_end..].trim();
    let target_start = remainder
        .rfind(char::is_whitespace)
        .ok_or_else(|| token_error(token, "invalid architecture edge"))?;
    let operator = remainder[..target_start].trim();
    let target_endpoint = remainder[target_start..].trim();

    let (from_endpoint, from_direction) = source_endpoint.rsplit_once(':')
        .ok_or_else(|| token_error(token, "invalid architecture edge source"))?;
    let (to_direction, to_endpoint) = target_endpoint.split_once(':')
        .ok_or_else(|| token_error(token, "invalid architecture edge target"))?;
    let (from, from_group) = parse_architecture_edge_endpoint(from_endpoint);
    let (to, to_group) = parse_architecture_edge_endpoint(to_endpoint);
    for direction in [from_direction, to_direction] {
        if !matches!(direction, "L" | "R" | "T" | "B") {
            return Err(token_error(token, "invalid architecture edge direction"));
        }
    }
    if from_direction == to_direction {
        return Err(token_error(token, "architecture edge ports must use different directions"));
    }
    if !ids.contains(from) || !ids.contains(to) {
        return Err(token_error(token, "architecture edge services must be declared first"));
    }
    for (id, uses_group) in [(from, from_group), (to, to_group)] {
        if uses_group
            && !nodes.iter().any(|node| {
                node.id == id
                    && node.node_kind == StructuralNodeKind::Element
                    && node.parent_group.is_some()
            })
        {
            return Err(token_error(
                token,
                "architecture group-edge endpoints require a grouped service",
            ));
        }
    }
    let start_arrow = operator.starts_with('<');
    let end_arrow = operator.ends_with('>');
    let core_operator = operator.strip_prefix('<').unwrap_or(operator);
    let core_operator = core_operator.strip_suffix('>').unwrap_or(core_operator);
    let label = match core_operator {
        "--" => None,
        _ => parse_architecture_labeled_edge_operator(token, core_operator)?,
    };
    let kind = if start_arrow || end_arrow {
        RelKind::Dependency
    } else {
        RelKind::Link
    };
    Ok(StructuralRelationship {
        from: from.into(), to: to.into(), kind,
        start_arrow, end_arrow,
        from_group, to_group,
        from_port: Some(parse_architecture_port(from_direction)),
        to_port: Some(parse_architecture_port(to_direction)),
        routing: StructuralRouting::Orthogonal,
        from_mult: None, to_mult: None, label,
        label_offset_x: 0.0, label_offset_y: 0.0,
        metadata: None,
        style: None,
    })
}

fn parse_architecture_port(direction: &str) -> StructuralPort {
    match direction {
        "L" => StructuralPort::Left,
        "R" => StructuralPort::Right,
        "T" => StructuralPort::Top,
        "B" => StructuralPort::Bottom,
        _ => unreachable!("architecture port was validated before lowering"),
    }
}

fn parse_architecture_edge_endpoint(source: &str) -> (&str, bool) {
    source
        .strip_suffix("{group}")
        .map_or((source, false), |id| (id, true))
}

fn parse_architecture_labeled_edge_operator(
    token: &Token,
    operator: &str,
) -> Result<Option<String>, ParseError> {
    let Some(label_source) = operator.strip_prefix("-[") else {
        return Err(token_error(token, "unsupported architecture edge operator"));
    };
    let Some(label_end) = label_source.rfind("]-") else {
        return Err(token_error(token, "unterminated architecture edge label"));
    };
    let label = label_source[..label_end].trim().trim_matches(['"', '\'']);
    if label.is_empty() {
        return Err(token_error(token, "architecture edge label cannot be empty"));
    }
    if !label_source[label_end + 2..].is_empty() {
        return Err(token_error(token, "unsupported architecture edge operator"));
    }
    Ok(Some(label.replace("\\\"", "\"").replace("\\'", "'")))
}

/// Parse a core indentation-defined Mermaid Kanban board.
pub fn parse_kanban(source: &str) -> Result<BoardDiagram, ParseError> {
    let ticket_base_url = parse_kanban_ticket_base_url(source);
    let config = parse_kanban_layout_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_kanban(&prepared).map_err(|message| ParseError {
        message, line: 1, col: 1,
    })?;
    let grammar = parse_parser_grammar(KANBAN_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse kanban.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message, line: error.token.line, col: error.token.column,
        })?;

    let lines = tokens.iter()
        .filter(|token| matches!(token.type_name.as_deref(), Some("STATEMENT_LINE" | "NODE_WITH_DATA" | "ICON_LINE" | "CLASS_LINE")))
        .collect::<Vec<_>>();
    let column_indent = lines.iter()
        .filter(|token| !matches!(token.type_name.as_deref(), Some("ICON_LINE" | "CLASS_LINE")))
        .map(|token| token.value.len() - token.value.trim_start().len())
        .min()
        .ok_or_else(|| ParseError {
            message: "kanban diagram requires a column".into(), line: 1, col: 1,
        })?;
    let mut diagram = BoardDiagram { ticket_base_url, config, ..BoardDiagram::default() };
    let mut ids = HashSet::new();
    let mut last_card: Option<(usize, usize)> = None;
    for token in lines {
        if token.type_name.as_deref() == Some("ICON_LINE") {
            let value = token.value.trim();
            let icon = value
                .strip_prefix("::icon(")
                .and_then(|value| value.strip_suffix(')'))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| token_error(token, "kanban icon name cannot be empty"))?;
            if let Some((column_index, card_index)) = last_card {
                diagram.columns[column_index].cards[card_index].icon = Some(icon.to_string());
            } else if diagram.columns.is_empty() {
                return Err(token_error(token, "kanban icon must follow a column or card"));
            }
            // Mermaid accepts section icons but drops them when producing renderer data.
            continue;
        }
        if token.type_name.as_deref() == Some("CLASS_LINE") {
            let classes = token.value.trim().strip_prefix(":::")
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| token_error(token, "kanban class name cannot be empty"))?
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>();
            if let Some((column_index, card_index)) = last_card {
                diagram.columns[column_index].cards[card_index].classes.extend(classes);
            } else if let Some(column) = diagram.columns.last_mut() {
                column.classes.extend(classes);
            } else {
                return Err(token_error(token, "kanban class must follow a column or card"));
            }
            continue;
        }
        let indent = token.value.len() - token.value.trim_start().len();
        let value = token.value.trim();
        if value.starts_with("::") || value.starts_with("style ") {
            return Err(token_error(token, "kanban decorations are outside the supported subset"));
        }
        let (node_source, metadata) = parse_kanban_node_metadata(value, token)?;
        let (explicit_id, mut label) = parse_board_node(node_source);
        if let Some(metadata_label) = &metadata.label {
            label = parse_kanban_label(metadata_label);
        }
        let id = unique_mindmap_id(
            explicit_id.unwrap_or_else(|| mindmap_slug(&label.text)),
            &mut ids,
        );
        if indent == column_indent {
            diagram.columns.push(BoardColumn {
                id,
                label,
                ticket: metadata.ticket,
                cards: Vec::new(),
                classes: Vec::new(),
            });
            last_card = None;
        } else if indent > column_indent {
            let column_index = diagram.columns.len().checked_sub(1)
                .ok_or_else(|| token_error(token, "kanban card must follow a column"))?;
            let column = diagram.columns.get_mut(column_index)
                .ok_or_else(|| token_error(token, "kanban card must follow a column"))?;
            column.cards.push(BoardCard {
                id,
                label,
                ticket: metadata.ticket,
                assigned: metadata.assigned,
                priority: metadata.priority,
                icon: metadata.icon,
                classes: Vec::new(),
            });
            last_card = Some((column_index, column.cards.len() - 1));
        } else {
            return Err(token_error(token, "invalid kanban indentation"));
        }
    }
    Ok(diagram)
}

#[derive(Default)]
struct KanbanNodeMetadata {
    label: Option<String>,
    ticket: Option<String>,
    assigned: Option<String>,
    priority: Option<String>,
    icon: Option<String>,
}

fn parse_kanban_node_metadata<'a>(
    source: &'a str,
    token: &Token,
) -> Result<(&'a str, KanbanNodeMetadata), ParseError> {
    let Some(open) = source.find("@{") else {
        return Ok((source, KanbanNodeMetadata::default()));
    };
    let body = source[open + 2..]
        .strip_suffix('}')
        .ok_or_else(|| token_error(token, "unterminated kanban metadata"))?;
    let mut metadata = KanbanNodeMetadata::default();
    for field in split_mermaid_metadata_fields(body) {
        let (key, value) = field
            .split_once(':')
            .ok_or_else(|| token_error(token, "kanban metadata fields require key: value"))?;
        let value = parse_mermaid_metadata_scalar(value.trim());
        match key.trim() {
            "label" => metadata.label = Some(value),
            "ticket" => metadata.ticket = Some(value),
            "assigned" => metadata.assigned = Some(value),
            "priority" => metadata.priority = Some(value),
            "icon" => metadata.icon = Some(value),
            _ => {}
        }
    }
    Ok((source[..open].trim_end(), metadata))
}

fn split_mermaid_metadata_fields(source: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in source.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            }
            continue;
        }
        if quote.is_none() && matches!(character, ',' | '\n' | '\r') {
            let field = source[start..index].trim();
            if !field.is_empty() {
                fields.push(field);
            }
            start = index + character.len_utf8();
        }
    }
    let field = source[start..].trim();
    if !field.is_empty() {
        fields.push(field);
    }
    fields
}

fn parse_mermaid_metadata_scalar(source: &str) -> String {
    source
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .map_or_else(|| unquote_mermaid_string(source), |value| value.replace("''", "'"))
}

fn parse_kanban_ticket_base_url(source: &str) -> Option<String> {
    let front_matter = mermaid_front_matter_section(source, &["config", "kanban"]);
    let kanban_source = mermaid_directive_object(source, "kanban")
        .or(front_matter.as_deref())?;
    quadrant_directive_value(kanban_source, "ticketBaseUrl").or_else(|| {
        kanban_source.lines().find_map(|line| {
            let (name, value) = line.trim().split_once(':')?;
            (name.trim() == "ticketBaseUrl").then(|| {
                value.trim().trim_matches(['"', '\'']).to_string()
            })
        })
    }).filter(|value| !value.is_empty())
}

fn parse_kanban_layout_config(source: &str) -> BoardConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "kanban"]);
    let kanban_source = mermaid_directive_object(source, "kanban")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key| {
        quadrant_directive_value(kanban_source, key).or_else(|| {
            kanban_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let positive_number = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let defaults = BoardConfig::default();
    BoardConfig {
        section_width: positive_number("sectionWidth").unwrap_or(defaults.section_width),
        padding: positive_number("padding").unwrap_or(defaults.padding),
    }
}

fn parse_board_node(source: &str) -> (Option<String>, DiagramLabel) {
    let source = source.trim();
    for (open, close) in [
        ("-)", "(-"),
        ("(-", "-)"),
        ("))", "(("),
        (")", "("),
        ("((", "))"),
        ("{{", "}}"),
        ("[", "]"),
        ("(", ")"),
    ] {
        if let Some(open_index) = source.find(open) {
            if !source.ends_with(close) {
                continue;
            }
            let id = source[..open_index].trim();
            let label_end = source.len() - close.len();
            if open_index + open.len() > label_end {
                continue;
            }
            return (
                (!id.is_empty()).then(|| id.to_string()),
                parse_kanban_label(source[open_index + open.len()..label_end].trim()),
            );
        }
    }
    (None, parse_kanban_label(source))
}

fn parse_kanban_label(source: &str) -> DiagramLabel {
    let label = parse_mermaid_label(source);
    if label.markdown.is_some() {
        return label;
    }
    let markdown = label.text.replace("\\n", "\n");
    let marker_count = markdown.chars().filter(|character| *character == '*').count();
    let has_emphasis = marker_count >= 2 && marker_count.is_multiple_of(2);
    if !has_emphasis && !markdown.contains('\n') {
        return label;
    }
    let (text, spans) = parse_mindmap_markdown_spans(&markdown);
    if markdown.contains('\n') || spans.iter().any(|span| span.bold || span.italic) {
        DiagramLabel::markdown(text, markdown, spans)
    } else {
        label
    }
}

/// Parse absolute and relative bit ranges from the Mermaid packet family.
pub fn parse_packet(source: &str) -> Result<PacketDiagram, ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_packet(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(PACKET_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse packet.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;

    let mut diagram = PacketDiagram {
        config: parse_packet_config(source),
        theme: parse_packet_theme(source),
        ..PacketDiagram::default()
    };
    let mut next_bit = 0u32;
    for token in tokens
        .iter()
        .filter(|token| token.type_name.as_deref() == Some("STATEMENT_LINE"))
    {
        let line = token.value.trim();
        if let Some(value) = line.strip_prefix("title ") {
            diagram.title = Some(normalize_mermaid_line_breaks(value.trim()));
            continue;
        }
        if let Some((_, value)) = line
            .strip_prefix("accTitle")
            .and_then(|line| line.split_once(':'))
        {
            diagram.accessibility_title = Some(value.trim().to_string());
            continue;
        }
        if let Some((_, value)) = line
            .strip_prefix("accDescr")
            .and_then(|line| line.split_once(':'))
        {
            diagram.accessibility_description = Some(value.trim().to_string());
            continue;
        }

        let (range, label) = line
            .split_once(':')
            .ok_or_else(|| token_error(token, "packet field requires a bit range and label"))?;
        let (start_bit, end_bit) = if let Some(bits) = range.trim().strip_prefix('+') {
            let bits = parse_packet_bit(token, bits)?;
            if bits == 0 { return Err(token_error(token, "packet field bit count must be positive")); }
            let end = next_bit.checked_add(bits - 1)
                .ok_or_else(|| token_error(token, "packet bit range is too large"))?;
            (next_bit, end)
        } else if let Some((start, end)) = range.split_once('-') {
            let start = parse_packet_bit(token, start)?;
            let end = parse_packet_bit(token, end)?;
            (start, end)
        } else {
            let bit = parse_packet_bit(token, range)?;
            (bit, bit)
        };
        if start_bit > end_bit {
            return Err(token_error(token, "packet field range must be ascending"));
        }
        if start_bit != next_bit {
            return Err(token_error(
                token,
                format!("packet fields must be contiguous; expected bit {next_bit}"),
            ));
        }
        let label = label.trim();
        if label.len() < 2 || !label.starts_with('"') || !label.ends_with('"') {
            return Err(token_error(token, "packet field label must be quoted"));
        }
        diagram.fields.push(PacketField {
            start_bit,
            end_bit,
            label: DiagramLabel::new(unquote_mermaid_string(label)),
        });
        next_bit = end_bit
            .checked_add(1)
            .ok_or_else(|| token_error(token, "packet bit range is too large"))?;
    }
    Ok(diagram)
}

fn parse_packet_theme(source: &str) -> PacketTheme {
    let front_matter = mermaid_front_matter_section(source, &["themeVariables", "packet"]);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .and_then(|theme| mermaid_directive_object(theme, "packet"))
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key: &str| -> Option<String> {
        quadrant_directive_value(theme_source, key).or_else(|| {
            theme_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let color = |key: &str, default: &str| {
        value(key)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| default.to_string())
    };
    let font_size = |key: &str, default| {
        value(key)
            .and_then(parse_mermaid_font_size)
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(default)
    };
    let defaults = PacketTheme::default();
    let block_stroke_width = value("blockStrokeWidth")
        .and_then(parse_mermaid_font_size)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(defaults.block_stroke_width);
    PacketTheme {
        byte_font_size: font_size("byteFontSize", defaults.byte_font_size),
        start_byte_color: color("startByteColor", &defaults.start_byte_color),
        end_byte_color: color("endByteColor", &defaults.end_byte_color),
        label_color: color("labelColor", &defaults.label_color),
        label_font_size: font_size("labelFontSize", defaults.label_font_size),
        title_color: color("titleColor", &defaults.title_color),
        title_font_size: font_size("titleFontSize", defaults.title_font_size),
        block_stroke_color: color("blockStrokeColor", &defaults.block_stroke_color),
        block_stroke_width,
        block_fill_color: color("blockFillColor", &defaults.block_fill_color),
    }
}

fn parse_packet_config(source: &str) -> PacketConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "packet"]);
    let packet_source = mermaid_directive_object(source, "packet")
        .or(front_matter.as_deref())
        .unwrap_or(source);
    let value = |key| {
        quadrant_directive_value(packet_source, key).or_else(|| {
            packet_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let positive_number = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 1.0)
    };
    let non_negative_number = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    let boolean = |key| {
        value(key).and_then(|value| {
            match value.to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }
        })
    };
    let defaults = PacketConfig::default();
    let bits_per_row = positive_number("bitsPerRow")
        .filter(|value| value.fract() == 0.0 && *value <= u32::MAX as f64)
        .map(|value| value as u32)
        .unwrap_or(defaults.bits_per_row);
    PacketConfig {
        row_height: positive_number("rowHeight").unwrap_or(defaults.row_height),
        bit_width: positive_number("bitWidth").unwrap_or(defaults.bit_width),
        bits_per_row,
        show_bits: boolean("showBits").unwrap_or(defaults.show_bits),
        padding_x: non_negative_number("paddingX").unwrap_or(defaults.padding_x),
        padding_y: non_negative_number("paddingY").unwrap_or(defaults.padding_y),
    }
}

fn mermaid_front_matter_section(source: &str, path: &[&str]) -> Option<String> {
    let mut lines = source.lines().skip_while(|line| line.trim().is_empty());
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut matched = Vec::<usize>::new();
    let mut output = String::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        while matched.last().is_some_and(|parent_indent| indent <= *parent_indent) {
            matched.pop();
        }
        if matched.len() < path.len() {
            let Some((key, value)) = trimmed.split_once(':') else { continue };
            if key.trim() == path[matched.len()] && value.trim().is_empty() {
                matched.push(indent);
            }
            continue;
        }
        output.push_str(trimmed);
        output.push('\n');
    }
    (!output.is_empty()).then_some(output)
}

fn parse_packet_bit(token: &Token, raw: &str) -> Result<u32, ParseError> {
    raw.trim()
        .parse::<u32>()
        .map_err(|_| token_error(token, format!("invalid packet bit index {raw:?}")))
}

/// Parse the grammar-backed flat Mermaid block subset into grid semantic IR.
pub fn parse_block(source: &str) -> Result<GridDiagram, ParseError> {
    let prepared = prepare_block_source(source)?;
    let tokens = try_tokenize_mermaid_block(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(BLOCK_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse block.grammar: {error}"));
    let mut grammar_parser =
        GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH);
    grammar_parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })?;

    let mut columns = GridColumns::Auto;
    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut cells = Vec::new();
    let mut groups = Vec::new();
    let mut connections = Vec::new();
    let mut ids = HashSet::new();
    let mut space_count = 0usize;
    let mut group_count = 0usize;
    let mut seen_header = false;
    let mut group_stack: Vec<String> = Vec::new();
    let mut next_order: HashMap<Option<String>, usize> = HashMap::new();
    let mut class_styles = HashMap::new();
    let mut class_assignments: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    let mut direct_styles: Vec<(Vec<String>, DiagramStyle)> = Vec::new();

    for token in &tokens {
        let token_type = token.type_name.as_deref();
        if token_type == Some("HEADER") || token_type == Some("GROUP_START") {
            if token_type == Some("HEADER") && !seen_header {
                seen_header = true;
                continue;
            }
            let parent_id = group_stack.last().cloned();
            let order = take_grid_order(&mut next_order, &parent_id);
            let (id, column_span, label) = if token_type == Some("GROUP_START") {
                let value = token.value.trim().strip_prefix("block:").unwrap_or_default();
                let (node, column_span) = parse_block_span(token, value)?;
                let (id, label, _) = parse_block_node(node);
                let mut id_characters = id.chars();
                let valid_id = id_characters
                    .next()
                    .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
                    && id_characters.all(|character| {
                        character.is_ascii_alphanumeric() || character == '_' || character == '-'
                    });
                if !valid_id {
                    return Err(token_error(token, "invalid named block group declaration"));
                }
                let label = if label == id {
                    id.clone()
                } else {
                    normalize_block_text(&unquote_block_label(&label))
                };
                (id, column_span, label)
            } else {
                group_count += 1;
                (format!("__group{group_count}"), 1, String::new())
            };
            if id.is_empty() || !ids.insert(id.clone()) {
                return Err(token_error(token, format!("duplicate or empty block group id {id:?}")));
            }
            groups.push(GridGroup {
                id: id.clone(),
                label: DiagramLabel::new(label),
                parent_id,
                columns: GridColumns::Auto,
                column_span,
                order,
                style: None,
            });
            group_stack.push(id);
            continue;
        }
        if token_type == Some("GROUP_END") {
            group_stack.pop().ok_or_else(|| token_error(token, "unexpected block group end"))?;
            continue;
        }
        if !matches!(
            token_type,
            Some("STATEMENT_LINE")
                | Some("ARROW_NODE_LINE")
                | Some("DEFAULT_CLASSDEF_LINE")
                | Some("INLINE_LABELED_NODE_CONNECTION_LINE")
                | Some("TILDE_NODE_CONNECTION_LINE")
                | Some("INLINE_NODE_CONNECTION_LINE")
                | Some("COMPACT_MARKED_CONNECTION_LINE")
                | Some("MARKED_CONNECTION_LINE")
                | Some("BIDIRECTIONAL_CONNECTION_LINE")
                | Some("DOTTED_CONNECTION_LINE")
                | Some("THICK_CONNECTION_LINE")
        ) {
            continue;
        }
        let line = token.value.trim();
        if line.starts_with("block:") {
            return Err(token_error(token, "invalid named block group declaration"));
        }
        if let Some(value) = line.strip_prefix("columns ") {
            let parsed_columns = if value.trim().eq_ignore_ascii_case("auto") {
                GridColumns::Auto
            } else {
                GridColumns::Fixed(value.trim()
                .parse::<usize>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| token_error(token, "block columns must be auto or a positive integer"))?)
            };
            if let Some(group_id) = group_stack.last() {
                groups.iter_mut().find(|group| &group.id == group_id).expect("open group exists").columns = parsed_columns;
            } else {
                columns = parsed_columns;
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("title ") {
            title = Some(normalize_block_text(value.trim()));
            continue;
        }
        if let Some((_, value)) = line.strip_prefix("accTitle").and_then(|line| line.split_once(':')) {
            accessibility_title = Some(normalize_block_text(value.trim()));
            continue;
        }
        if let Some((_, value)) = line.strip_prefix("accDescr").and_then(|line| line.split_once(':')) {
            accessibility_description = Some(normalize_block_text(value.trim()));
            continue;
        }
        if let Some(value) = line.strip_prefix("classDef ") {
            let (names, declarations) = value.split_once(char::is_whitespace)
                .ok_or_else(|| token_error(token, "block classDef requires a name and style"))?;
            let style = parse_block_style(token, declarations)?;
            for name in names.split(',').map(str::trim).filter(|name| !name.is_empty()) {
                class_styles.insert(name.to_string(), style.clone());
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("class ") {
            let (ids, classes) = value.split_once(char::is_whitespace)
                .ok_or_else(|| token_error(token, "block class requires targets and class names"))?;
            class_assignments.push((split_block_names(ids), split_block_names(classes)));
            continue;
        }
        if let Some(value) = line.strip_prefix("style ") {
            let (ids, declarations) = value.split_once(char::is_whitespace)
                .ok_or_else(|| token_error(token, "block style requires targets and properties"))?;
            direct_styles.push((split_block_names(ids), parse_block_style(token, declarations)?));
            continue;
        }
        if matches!(token_type, Some("COMPACT_MARKED_CONNECTION_LINE") | Some("MARKED_CONNECTION_LINE")) {
            let marked = if token_type == Some("COMPACT_MARKED_CONNECTION_LINE") {
                parse_block_compact_marked_connection(token, line)?
            } else {
                parse_block_marked_connection(token, line)?
            };
            connections.push(GridConnection {
                from: marked.from,
                to: marked.to,
                kind: marked.kind,
                start_marker: marked.start_marker,
                end_marker: marked.end_marker,
                line_style: marked.line_style,
                label: marked.label,
            });
            continue;
        }
        if let Some((from, rest, kind, line_style)) = line
            .split_once("<-.->")
            .map(|(from, rest)| (from, rest, EdgeKind::Bidirectional, GridEdgeStyle::Dotted))
            .or_else(|| {
                line.split_once("<==>")
                    .map(|(from, rest)| (from, rest, EdgeKind::Bidirectional, GridEdgeStyle::Thick))
            })
            .or_else(|| {
                line.split_once("<-->")
                    .map(|(from, rest)| (from, rest, EdgeKind::Bidirectional, GridEdgeStyle::Solid))
            })
            .or_else(|| {
                line.split_once("-.->")
                    .map(|(from, rest)| (from, rest, EdgeKind::Directed, GridEdgeStyle::Dotted))
            })
            .or_else(|| {
                line.split_once("==>")
                    .map(|(from, rest)| (from, rest, EdgeKind::Directed, GridEdgeStyle::Thick))
            })
            .or_else(|| {
                line.split_once("-->")
                    .map(|(from, rest)| (from, rest, EdgeKind::Directed, GridEdgeStyle::Solid))
            })
            .or_else(|| {
                line.split_once("---")
                    .map(|(from, rest)| (from, rest, EdgeKind::Undirected, GridEdgeStyle::Solid))
            })
            .or_else(|| {
                split_block_tilde_connection(line)
                    .map(|(from, rest)| (from, rest, EdgeKind::Undirected, GridEdgeStyle::Solid))
            })
        {
            let (from, quoted_label) = parse_block_quoted_connection_label(token, from)?;
            let (to, label) = if let Some(rest) = rest.trim().strip_prefix('|') {
                let (label, to) = rest
                    .split_once('|')
                    .ok_or_else(|| token_error(token, "unterminated block connection label"))?;
                (to.trim(), Some(DiagramLabel::new(normalize_block_text(label.trim()))))
            } else {
                (rest.trim(), quoted_label.map(DiagramLabel::new))
            };
            let (from, to) = if matches!(
                token_type,
                Some("INLINE_LABELED_NODE_CONNECTION_LINE")
                    | Some("TILDE_NODE_CONNECTION_LINE")
                    | Some("INLINE_NODE_CONNECTION_LINE")
            ) {
                let parent_id = group_stack.last().cloned();
                (
                    register_inline_block_node(
                        token, &from, &parent_id, &mut next_order, &mut ids, &mut cells,
                        &mut class_assignments,
                    )?,
                    register_inline_block_node(
                        token, to, &parent_id, &mut next_order, &mut ids, &mut cells,
                        &mut class_assignments,
                    )?,
                )
            } else {
                (from, to.to_string())
            };
            connections.push(GridConnection {
                from,
                to,
                kind,
                start_marker: if kind == EdgeKind::Bidirectional { EdgeMarker::Point } else { EdgeMarker::None },
                end_marker: if matches!(kind, EdgeKind::Directed | EdgeKind::Bidirectional) {
                    EdgeMarker::Point
                } else {
                    EdgeMarker::None
                },
                line_style,
                label,
            });
            continue;
        }

        for item in split_block_items(line) {
            let (item, column_span) = parse_block_span(token, item)?;
            let parent_id = group_stack.last().cloned();
            let order = take_grid_order(&mut next_order, &parent_id);
            if item.eq_ignore_ascii_case("space") {
                space_count += 1;
                cells.push(GridCell {
                    id: format!("__space{space_count}"),
                    label: DiagramLabel::new(""),
                    shape: DiagramShape::Rect,
                    column_span,
                    parent_id,
                    order,
                    visible: false,
                    style: None,
                });
                continue;
            }
            let (item, inline_classes) = match item.split_once(":::") {
                Some((item, classes)) => (item, split_block_names(classes)),
                None => (item, Vec::new()),
            };
            let (id, label, shape) = parse_block_node(item);
            if token_type == Some("ARROW_NODE_LINE")
                && !matches!(&shape, DiagramShape::BlockArrow(_))
            {
                return Err(token_error(
                    token,
                    "block arrow direction must be left, right, up, down, x, or y",
                ));
            }
            if id.is_empty() || !ids.insert(id.clone()) {
                return Err(token_error(token, format!("duplicate or empty block id {id:?}")));
            }
            cells.push(GridCell {
                id: id.clone(),
                label: DiagramLabel::new(normalize_block_text(&unquote_block_label(&label))),
                shape,
                column_span,
                parent_id,
                order,
                visible: true,
                style: None,
            });
            if !inline_classes.is_empty() {
                class_assignments.push((vec![id], inline_classes));
            }
        }
    }

    let explicitly_classed = class_assignments
        .iter()
        .filter(|(_, classes)| !classes.is_empty())
        .flat_map(|(targets, _)| targets.iter().cloned())
        .collect::<HashSet<_>>();
    if let Some(default_style) = class_styles.get("default") {
        let default_targets = cells
            .iter()
            .filter(|cell| cell.visible && !explicitly_classed.contains(&cell.id))
            .map(|cell| cell.id.clone())
            .chain(
                groups
                    .iter()
                    .filter(|group| !explicitly_classed.contains(&group.id))
                    .map(|group| group.id.clone()),
            )
            .collect::<Vec<_>>();
        apply_block_style(&mut cells, &mut groups, &default_targets, default_style)?;
    }
    for (targets, classes) in class_assignments {
        for class_name in classes {
            let class_style = class_styles.get(&class_name).ok_or_else(|| ParseError {
                message: format!("unknown block style class {class_name:?}"), line: 1, col: 1,
            })?;
            apply_block_style(&mut cells, &mut groups, &targets, class_style)?;
        }
    }
    for (targets, style) in direct_styles {
        apply_block_style(&mut cells, &mut groups, &targets, &style)?;
    }

    for connection in &connections {
        if !ids.contains(&connection.from) || !ids.contains(&connection.to) {
            return Err(ParseError {
                message: format!("block connection references an unknown node: {} --> {}", connection.from, connection.to),
                line: 1,
                col: 1,
            });
        }
    }
    if cells.iter().all(|cell| !cell.visible) {
        return Err(ParseError { message: "block diagram requires a visible node".into(), line: 1, col: 1 });
    }

    Ok(GridDiagram {
        columns,
        title,
        accessibility_title,
        accessibility_description,
        cells,
        groups,
        connections,
    })
}

struct ParsedBlockConnection {
    from: String,
    to: String,
    kind: EdgeKind,
    line_style: GridEdgeStyle,
    start_marker: EdgeMarker,
    end_marker: EdgeMarker,
    label: Option<DiagramLabel>,
}

fn split_block_tilde_connection(source: &str) -> Option<(&str, &str)> {
    let start = source.find("~~~")?;
    let tilde_count = source[start..].bytes().take_while(|byte| *byte == b'~').count();
    Some((&source[..start], &source[start + tilde_count..]))
}

fn register_inline_block_node(
    token: &Token,
    source: &str,
    parent_id: &Option<String>,
    next_order: &mut HashMap<Option<String>, usize>,
    ids: &mut HashSet<String>,
    cells: &mut Vec<GridCell>,
    class_assignments: &mut Vec<(Vec<String>, Vec<String>)>,
) -> Result<String, ParseError> {
    let (source, inline_classes) = match source.split_once(":::") {
        Some((source, classes)) => (source, split_block_names(classes)),
        None => (source, Vec::new()),
    };
    let (id, label, shape) = parse_block_node(source.trim());
    if !is_block_id(&id) {
        return Err(token_error(token, "invalid inline block node id"));
    }
    if ids.contains(&id) {
        if label != id || !inline_classes.is_empty() {
            return Err(token_error(token, format!("duplicate inline block id {id:?}")));
        }
        return Ok(id);
    }
    ids.insert(id.clone());
    let order = take_grid_order(next_order, parent_id);
    cells.push(GridCell {
        id: id.clone(),
        label: DiagramLabel::new(normalize_block_text(&unquote_block_label(&label))),
        shape,
        column_span: 1,
        parent_id: parent_id.clone(),
        order,
        visible: true,
        style: None,
    });
    if !inline_classes.is_empty() {
        class_assignments.push((vec![id.clone()], inline_classes));
    }
    Ok(id)
}

fn parse_block_compact_marked_connection(
    token: &Token,
    line: &str,
) -> Result<ParsedBlockConnection, ParseError> {
    for (marker_index, marker) in line.char_indices() {
        let end_marker = match marker {
            'o' => EdgeMarker::Circle,
            'x' => EdgeMarker::Cross,
            _ => continue,
        };
        let target = &line[marker_index + marker.len_utf8()..];
        if !is_block_id(target) {
            continue;
        }

        let prefix = &line[..marker_index];
        let (link_start, line_style) = if prefix.ends_with("==") {
            let start = prefix.trim_end_matches('=').len();
            (start, GridEdgeStyle::Thick)
        } else if prefix.ends_with('-') {
            let trailing_dash = prefix.len() - 1;
            let dot_start = prefix[..trailing_dash].trim_end_matches('.').len();
            if dot_start < trailing_dash {
                let start = if prefix[..dot_start].ends_with('-') { dot_start - 1 } else { dot_start };
                (start, GridEdgeStyle::Dotted)
            } else if prefix.ends_with("--") {
                (prefix.len() - 2, GridEdgeStyle::Solid)
            } else {
                continue;
            }
        } else {
            continue;
        };
        let from = &prefix[..link_start];
        if !is_block_id(from) {
            continue;
        }
        return Ok(ParsedBlockConnection {
            from: from.to_string(),
            to: target.to_string(),
            kind: EdgeKind::Undirected,
            line_style,
            start_marker: EdgeMarker::None,
            end_marker,
            label: None,
        });
    }
    Err(token_error(token, "invalid compact marked block connection"))
}

fn is_block_id(value: &str) -> bool {
    value.starts_with(|character: char| character.is_ascii_alphabetic() || character == '_')
        && value.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
}

fn parse_block_marked_connection(token: &Token, line: &str) -> Result<ParsedBlockConnection, ParseError> {
    let mut parts = line.split_whitespace();
    let from = parts.next().unwrap_or_default();
    let mut link = parts.next().unwrap_or_default();
    let remainder = parts.collect::<Vec<_>>().join(" ");
    if from.is_empty() || link.is_empty() || remainder.is_empty() {
        return Err(token_error(token, "marked block connection requires source, link, and target"));
    }
    let (to, label) = if let Some(labelled) = remainder.strip_prefix('|') {
        let (label, to) = labelled
            .split_once('|')
            .ok_or_else(|| token_error(token, "unterminated marked block connection label"))?;
        (to.trim(), Some(DiagramLabel::new(normalize_block_text(label.trim()))))
    } else {
        (remainder.trim(), None)
    };
    if to.is_empty() || to.chars().any(char::is_whitespace) {
        return Err(token_error(token, "marked block connection requires one target id"));
    }

    let start_marker = match link.as_bytes().first().copied() {
        Some(b'o') => { link = &link[1..]; EdgeMarker::Circle }
        Some(b'x') => { link = &link[1..]; EdgeMarker::Cross }
        Some(b'<') => { link = &link[1..]; EdgeMarker::Point }
        _ => EdgeMarker::None,
    };
    let end_marker = match link.as_bytes().last().copied() {
        Some(b'o') => { link = &link[..link.len() - 1]; EdgeMarker::Circle }
        Some(b'x') => { link = &link[..link.len() - 1]; EdgeMarker::Cross }
        Some(b'>') => { link = &link[..link.len() - 1]; EdgeMarker::Point }
        _ => EdgeMarker::None,
    };
    let line_style = if link.contains("==") {
        GridEdgeStyle::Thick
    } else if link.contains('.') {
        GridEdgeStyle::Dotted
    } else {
        GridEdgeStyle::Solid
    };
    let kind = if start_marker == EdgeMarker::Point && end_marker == EdgeMarker::Point {
        EdgeKind::Bidirectional
    } else if start_marker == EdgeMarker::Point || end_marker == EdgeMarker::Point {
        EdgeKind::Directed
    } else {
        EdgeKind::Undirected
    };
    Ok(ParsedBlockConnection {
        from: from.to_string(),
        to: to.to_string(),
        kind,
        line_style,
        start_marker,
        end_marker,
        label,
    })
}

fn take_grid_order(next_order: &mut HashMap<Option<String>, usize>, parent_id: &Option<String>) -> usize {
    let order = next_order.entry(parent_id.clone()).or_default();
    let current = *order;
    *order += 1;
    current
}

fn prepare_block_source(source: &str) -> Result<String, ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let lines: Vec<_> = prepared.lines().collect();
    let mut output = Vec::with_capacity(lines.len());
    let mut index = 0usize;

    while index < lines.len() {
        if lines[index].trim() != "accDescr {" {
            output.push(lines[index].to_string());
            index += 1;
            continue;
        }

        let start_line = index + 1;
        index += 1;
        let mut description = Vec::new();
        while index < lines.len() && lines[index].trim() != "}" {
            description.push(lines[index].trim());
            index += 1;
        }
        if index == lines.len() {
            return Err(ParseError {
                message: "unterminated block accessibility description".into(),
                line: start_line,
                col: 1,
            });
        }
        output.push(format!("accDescr: {}", description.join("<br/>")));
        index += 1;
    }

    Ok(output
        .iter()
        .flat_map(|line| split_block_statements(line))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn split_block_statements(line: &str) -> Vec<&str> {
    let mut statements = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut quoted = false;

    for (index, character) in line.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '[' | '(' | '{' if !quoted => depth += 1,
            ']' | ')' | '}' if !quoted => depth = depth.saturating_sub(1),
            ';' if !quoted && depth == 0 && !is_block_entity_terminator(line, index) => {
                statements.push(&line[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    statements.push(&line[start..]);
    statements
}

fn is_block_entity_terminator(line: &str, semicolon: usize) -> bool {
    let Some(ampersand) = line[..semicolon].rfind('&') else { return false };
    let entity = &line[ampersand..=semicolon];
    !line[ampersand..semicolon].contains(';')
        && !entity.chars().any(char::is_whitespace)
        && commonmark_parser::entities::decode_entities(entity) != entity
}

fn parse_block_quoted_connection_label(token: &Token, source: &str) -> Result<(String, Option<String>), ParseError> {
    let source = source.trim();
    let Some(label_body) = source.strip_suffix('"') else {
        return Ok((source.to_string(), None));
    };
    let label_start = label_body.rfind('"')
        .ok_or_else(|| token_error(token, "invalid quoted block connection label"))?;
    let from_and_start_link = source[..label_start].trim_end();
    let from = ["--", "==", "-."].iter().find_map(|start_link| {
        from_and_start_link.strip_suffix(start_link).map(str::trim)
    }).filter(|from| !from.is_empty())
        .ok_or_else(|| token_error(token, "invalid quoted block connection start"))?;
    let label = &source[label_start + 1..source.len() - 1];
    Ok((from.to_string(), Some(normalize_block_text(label))))
}

fn split_block_names(source: &str) -> Vec<String> {
    source.split(|character: char| character == ',' || character.is_whitespace())
        .map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

fn apply_block_style(
    cells: &mut [GridCell],
    groups: &mut [GridGroup],
    targets: &[String],
    style: &DiagramStyle,
) -> Result<(), ParseError> {
    for target in targets {
        if let Some(cell) = cells.iter_mut().find(|cell| cell.visible && cell.id == *target) {
            merge_state_style(cell.style.get_or_insert_default(), style);
        } else if let Some(group) = groups.iter_mut().find(|group| group.id == *target) {
            merge_state_style(group.style.get_or_insert_default(), style);
        } else {
            return Err(ParseError {
                message: format!("block style references an unknown target {target:?}"),
                line: 1,
                col: 1,
            });
        }
    }
    Ok(())
}

fn parse_block_style(token: &Token, source: &str) -> Result<DiagramStyle, ParseError> {
    let mut style = DiagramStyle::default();
    for declaration in split_style_declarations(source) {
        let (property, value) = declaration.split_once(':')
            .ok_or_else(|| token_error(token, format!("invalid block style {declaration:?}")))?;
        let value = value.trim().trim_matches(['\'', '"']);
        match property.trim().to_ascii_lowercase().as_str() {
            "fill" => style.fill = Some(value.into()),
            "stroke" => style.stroke = Some(value.into()),
            "color" => style.text_color = Some(value.into()),
            "stroke-width" => style.stroke_width = Some(parse_block_style_number(token, value)?),
            "stroke-dasharray" => style.stroke_dash = Some(parse_block_dash_pattern(token, value)?),
            "font-size" => style.font_size = Some(parse_block_style_number(token, value)?),
            "font-weight" => style.font_weight = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => 400,
                "bold" => 700,
                "lighter" => 300,
                "bolder" => 700,
                _ => value.parse().map_err(|_| token_error(token, "invalid block font weight"))?,
            }),
            "font-style" => style.font_italic = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => false,
                "italic" | "oblique" => true,
                _ => return Err(token_error(token, "block font style must be normal, italic, or oblique")),
            }),
            "font-family" => style.font_family = Some(value.into()),
            property => return Err(token_error(token, format!("unsupported block style property {property:?}"))),
        }
    }
    Ok(style)
}

fn parse_block_dash_pattern(token: &Token, source: &str) -> Result<Vec<f64>, ParseError> {
    let values = source
        .split_whitespace()
        .map(|value| parse_block_style_number(token, value))
        .collect::<Result<Vec<_>, _>>()?;
    if values.is_empty() || values.iter().any(|value| *value <= 0.0) {
        return Err(token_error(
            token,
            "block stroke dasharray requires positive lengths",
        ));
    }
    Ok(values)
}

fn parse_block_style_number(token: &Token, source: &str) -> Result<f64, ParseError> {
    source.strip_suffix("px").unwrap_or(source).trim().parse::<f64>().ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| token_error(token, format!("invalid block style number {source:?}")))
}

fn parse_block_span<'a>(token: &Token, source: &'a str) -> Result<(&'a str, usize), ParseError> {
    let Some((item, span)) = source.rsplit_once(':') else {
        return Ok((source, 1));
    };
    if span.is_empty() || !span.chars().all(|character| character.is_ascii_digit()) {
        return Ok((source, 1));
    }
    let span = span
        .parse::<usize>()
        .ok()
        .filter(|span| *span > 0)
        .ok_or_else(|| token_error(token, "block span must be a positive integer"))?;
    Ok((item, span))
}

fn unquote_block_label(source: &str) -> String {
    let source = source.trim();
    if source.len() >= 2 && source.starts_with('"') && source.ends_with('"') {
        source[1..source.len() - 1].to_string()
    } else {
        source.to_string()
    }
}

fn normalize_block_text(source: &str) -> String {
    let text = normalize_mermaid_line_breaks(source);
    commonmark_parser::entities::decode_entities(&strip_block_html_markup(&text))
}

fn strip_block_html_markup(source: &str) -> String {
    let mut output = String::new();
    let mut rest = source;
    let mut suppressed_tag: Option<String> = None;
    let mut suppressed_depth = 0usize;

    while let Some(open) = rest.find('<') {
        if suppressed_tag.is_none() {
            output.push_str(&rest[..open]);
        }
        rest = &rest[open..];

        if rest.starts_with("<!--") {
            let Some(close) = rest.find("-->") else { break };
            rest = &rest[close + 3..];
            continue;
        }

        let Some(close) = rest.find('>') else {
            if suppressed_tag.is_none() {
                output.push_str(rest);
            }
            return output;
        };
        let body = rest[1..close].trim();
        let closing = body.starts_with('/');
        let body = body.trim_start_matches('/').trim_start();
        let name = body
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();

        if name.is_empty() || !name.starts_with(|character: char| character.is_ascii_alphabetic()) {
            if suppressed_tag.is_none() {
                output.push('<');
            }
            rest = &rest[1..];
            continue;
        }

        if let Some(suppressed) = &suppressed_tag {
            if name == *suppressed {
                if closing {
                    suppressed_depth -= 1;
                    if suppressed_depth == 0 {
                        suppressed_tag = None;
                    }
                } else if !body.ends_with('/') {
                    suppressed_depth += 1;
                }
            }
        } else if !closing && matches!(name.as_str(), "script" | "style") && !body.ends_with('/') {
            suppressed_depth = 1;
            suppressed_tag = Some(name);
        }
        rest = &rest[close + 1..];
    }

    if suppressed_tag.is_none() {
        output.push_str(rest);
    }
    output
}

fn prepare_line_grammar_source(source: &str) -> Result<String, ParseError> {
    let source = blank_mermaid_front_matter(source)?;
    let source = String::from_utf8(source).expect("front matter blanking preserves UTF-8");
    Ok(source
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with("%%") { "" } else { line }
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn split_block_items(line: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    let mut in_html_tag = false;
    for (index, character) in line.char_indices() {
        if in_html_tag {
            if character == '>' { in_html_tag = false; }
            continue;
        }
        if character == '<' {
            let tag = line[index + 1..].trim_start_matches('/');
            if tag.contains('>')
                && (tag.starts_with('!')
                    || tag.starts_with(|next: char| next.is_ascii_alphabetic()))
            {
                in_html_tag = true;
                continue;
            }
        }
        match character {
            '[' | '(' | '{' | '>' => depth += 1,
            ']' | ')' | '}' => depth = depth.saturating_sub(1),
            character if character.is_whitespace() && depth == 0 => {
                if start < index { items.push(&line[start..index]); }
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    if start < line.len() { items.push(&line[start..]); }
    items
}

fn parse_block_node(source: &str) -> (String, String, DiagramShape) {
    if let Some(open) = source.find("<[") {
        if let Some((label, directions)) = source[open + 2..].split_once("]>(") {
            if let Some(directions) = directions.strip_suffix(')') {
                let mut parsed = BlockArrowDirections::default();
                for direction in directions.split(',').map(str::trim) {
                    match direction.to_ascii_lowercase().as_str() {
                        "left" => parsed.left = true,
                        "right" => parsed.right = true,
                        "up" => parsed.up = true,
                        "down" => parsed.down = true,
                        "x" => { parsed.left = true; parsed.right = true; }
                        "y" => { parsed.up = true; parsed.down = true; }
                        _ => return (source.to_string(), source.to_string(), DiagramShape::RoundedRect),
                    }
                }
                if parsed.left || parsed.right || parsed.up || parsed.down {
                    return (source[..open].trim().to_string(), label.trim().to_string(), DiagramShape::BlockArrow(parsed));
                }
            }
        }
    }
    for (open, close, shape) in [
        ("(((", ")))", DiagramShape::DoubleCircle),
        ("[[", "]]", DiagramShape::Subroutine),
        ("[(", ")]", DiagramShape::Cylinder),
        ("{{", "}}", DiagramShape::Hexagon),
        ("([", "])", DiagramShape::Stadium),
        ("[/", "/]", DiagramShape::ParallelogramRight),
        ("[\\", "\\]", DiagramShape::ParallelogramLeft),
        ("[/", "\\]", DiagramShape::Trapezoid),
        ("[\\", "/]", DiagramShape::InvertedTrapezoid),
        ("((", "))", DiagramShape::Ellipse),
        ("[", "]", DiagramShape::Rect),
        ("(", ")", DiagramShape::RoundedRect),
        ("{", "}", DiagramShape::Diamond),
        (">", "]", DiagramShape::Asymmetric),
    ] {
        if let Some(index) = source.find(open) {
            if source.ends_with(close) {
                return (
                    source[..index].trim().to_string(),
                    source[index + open.len()..source.len() - close.len()].trim().to_string(),
                    shape,
                );
            }
        }
    }
    (source.to_string(), source.to_string(), DiagramShape::RoundedRect)
}

/// Parse the grammar-backed Mermaid mindmap subset into graph semantic IR.
///
/// The graph preserves the tree's parent/child relationships; the shared graph
/// layout and PaintScene lowering then keep rendering backend-neutral.
pub fn parse_mindmap(source: &str) -> Result<GraphDiagram, ParseError> {
    let prepared = prepare_mindmap_source(source)?;
    let tokens = try_tokenize_mermaid_mindmap(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(MINDMAP_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse mindmap.grammar: {error}"));
    let mut grammar_parser =
        GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH);
    grammar_parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })?;

    let mut nodes: Vec<GraphNode> = Vec::new();
    let mut edges = Vec::new();
    let mut ancestors = Vec::<(usize, String)>::new();
    let mut ids = HashSet::new();

    for token in tokens
        .iter()
        .filter(|token| token.type_name.as_deref() == Some("NODE_LINE"))
    {
        let indent = token
            .value
            .chars()
            .take_while(|character| character.is_whitespace())
            .map(|character| if character == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let source = token.value.trim();
        if let Some(icon) = source
            .strip_prefix("::icon(")
            .and_then(|value| value.strip_suffix(')'))
        {
            let node = nodes
                .last_mut()
                .ok_or_else(|| token_error(token, "mindmap icon must follow a node"))?;
            node.icon = Some(icon.trim().to_string());
            continue;
        }
        if let Some(classes) = source.strip_prefix(":::") {
            let classes = classes
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>();
            if classes.is_empty() {
                return Err(token_error(token, "mindmap class decoration requires a class"));
            }
            let node = nodes
                .last_mut()
                .ok_or_else(|| token_error(token, "mindmap class must follow a node"))?;
            node.classes.extend(classes);
            continue;
        }
        let (explicit_id, label, shape) = parse_mindmap_node(source);
        let base_id = explicit_id.unwrap_or_else(|| mindmap_slug(&label.text));
        let id = unique_mindmap_id(base_id, &mut ids);

        while ancestors.last().is_some_and(|(level, _)| *level >= indent) {
            ancestors.pop();
        }
        if !nodes.is_empty() && ancestors.is_empty() {
            return Err(token_error(
                token,
                "mindmap nodes after the root must be indented",
            ));
        }
        if let Some((_, parent_id)) = ancestors.last() {
            edges.push(GraphEdge {
                id: None,
                from: parent_id.clone(),
                to: id.clone(),
                label: None,
                kind: EdgeKind::Undirected,
                style: None,
            });
        }
        let depth = ancestors.len();
        nodes.push(GraphNode {
            id: id.clone(),
            label,
            shape: Some(shape),
            style: Some(mindmap_depth_style(depth)),
            classes: Vec::new(),
            icon: None,
        });
        ancestors.push((indent, id));
    }

    if nodes.is_empty() {
        return Err(ParseError {
            message: "mindmap requires a root node".into(),
            line: 1,
            col: 1,
        });
    }

    Ok(GraphDiagram {
        direction: DiagramDirection::Tb,
        requested_width: None,
        hide_empty_descriptions: false,
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        links: Vec::new(),
        groups: Vec::new(),
        nodes,
        edges,
    })
}

fn prepare_mindmap_source(source: &str) -> Result<String, ParseError> {
    let source = blank_mermaid_front_matter(source)?;
    let source = String::from_utf8(source).expect("front matter blanking preserves UTF-8");
    let source = collapse_mindmap_markdown_lines(&source)?;
    Ok(source
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || (trimmed.starts_with("%%{") && trimmed.ends_with("}%%"))
                || trimmed.starts_with("%%")
            {
                ""
            } else {
                strip_mindmap_trailing_comment(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn collapse_mindmap_markdown_lines(source: &str) -> Result<String, ParseError> {
    let mut output = Vec::new();
    let mut pending: Option<String> = None;
    let mut start_line = 0;

    for (index, line) in source.lines().enumerate() {
        if let Some(current) = &mut pending {
            current.push_str("\\n");
            current.push_str(line.trim());
            if line.contains("`\"") {
                output.push(pending.take().expect("pending markdown line exists"));
            }
        } else if line.contains("\"`") && !line.contains("`\"") {
            pending = Some(line.to_string());
            start_line = index + 1;
        } else {
            output.push(line.to_string());
        }
    }

    if pending.is_some() {
        return Err(ParseError {
            message: "unterminated mindmap Markdown string".into(),
            line: start_line,
            col: 1,
        });
    }
    Ok(output.join("\n"))
}

fn strip_mindmap_trailing_comment(line: &str) -> &str {
    for (index, _) in line.match_indices("%%") {
        let node = line[..index].trim_end();
        if ["]", ")", "}}", "(", "(("]
            .iter()
            .any(|closing| node.ends_with(closing))
        {
            return &line[..index];
        }
    }
    line
}

fn parse_mindmap_node(source: &str) -> (Option<String>, DiagramLabel, DiagramShape) {
    for (open, close, shape) in [
        ("{{", "}}", DiagramShape::Hexagon),
        ("))", "((", DiagramShape::Bang),
        (")", "(", DiagramShape::Cloud),
        ("((", "))", DiagramShape::Ellipse),
        ("[", "]", DiagramShape::Rect),
        ("(", ")", DiagramShape::RoundedRect),
    ] {
        if let Some(open_index) = source.find(open) {
            if source.ends_with(close) && open_index + open.len() <= source.len() - close.len() {
                let id = source[..open_index].trim();
                let label = parse_mermaid_label(
                    source[open_index + open.len()..source.len() - close.len()].trim(),
                );
                return (
                    (!id.is_empty()).then(|| id.to_string()),
                    label,
                    shape,
                );
            }
        }
    }
    (
        None,
        DiagramLabel::new(normalize_mermaid_line_breaks(source)),
        DiagramShape::RoundedRect,
    )
}

fn parse_mermaid_label(source: &str) -> DiagramLabel {
    let trimmed = source.trim();
    if let Some(markdown) = trimmed
        .strip_prefix("\"`")
        .and_then(|value| value.strip_suffix("`\""))
    {
        let markdown = normalize_mermaid_line_breaks(markdown).replace("\\n", "\n");
        let (text, spans) = parse_mindmap_markdown_spans(&markdown);
        return DiagramLabel::markdown(text, markdown, spans);
    }

    DiagramLabel::new(normalize_mermaid_line_breaks(&unquote_mermaid_string(trimmed)))
}

fn parse_mindmap_markdown_spans(markdown: &str) -> (String, Vec<DiagramTextSpan>) {
    let mut rest = markdown;
    let mut text = String::new();
    let mut current = String::new();
    let mut spans = Vec::new();
    let mut bold = false;
    let mut italic = false;

    let flush = |current: &mut String,
                 spans: &mut Vec<DiagramTextSpan>,
                 bold: bool,
                 italic: bool| {
        if !current.is_empty() {
            spans.push(DiagramTextSpan {
                text: std::mem::take(current),
                bold,
                italic,
            });
        }
    };

    while !rest.is_empty() {
        if rest.starts_with("***") || rest.starts_with("___") {
            flush(&mut current, &mut spans, bold, italic);
            bold = !bold;
            italic = !italic;
            rest = &rest[3..];
        } else if rest.starts_with("**") || rest.starts_with("__") {
            flush(&mut current, &mut spans, bold, italic);
            bold = !bold;
            rest = &rest[2..];
        } else if rest.starts_with('*') || rest.starts_with('_') {
            flush(&mut current, &mut spans, bold, italic);
            italic = !italic;
            rest = &rest[1..];
        } else {
            let character = rest.chars().next().expect("non-empty Markdown remainder");
            current.push(character);
            text.push(character);
            rest = &rest[character.len_utf8()..];
        }
    }
    flush(&mut current, &mut spans, bold, italic);
    (text, spans)
}

fn mindmap_slug(label: &str) -> String {
    let slug = label
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "node".into()
    } else {
        slug
    }
}

fn unique_mindmap_id(base: String, ids: &mut HashSet<String>) -> String {
    if ids.insert(base.clone()) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base}-{suffix}");
        if ids.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn mindmap_depth_style(depth: usize) -> DiagramStyle {
    let (fill, stroke, text_color) = match depth % 4 {
        0 => ("#fff3bf", "#d97706", "#78350f"),
        1 => ("#dbeafe", "#2563eb", "#1e3a8a"),
        2 => ("#dcfce7", "#16a34a", "#14532d"),
        _ => ("#fce7f3", "#db2777", "#831843"),
    };
    DiagramStyle {
        fill: Some(fill.into()),
        stroke: Some(stroke.into()),
        text_color: Some(text_color.into()),
        corner_radius: Some(12.0),
        ..DiagramStyle::default()
    }
}

/// Parse Mermaid requirements and elements into the shared structural IR.
pub fn parse_requirement_diagram(source: &str) -> Result<StructuralDiagram, ParseError> {
    let tokens = try_tokenize_mermaid_requirement(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(REQUIREMENT_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse requirement.grammar: {error}"));
    let mut parser = GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH);
    parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })?;

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut direction = None;
    let mut nodes = Vec::new();
    let mut relationships = Vec::new();
    let mut style_events = Vec::new();
    let mut cursor = TokenCursor::new(tokens);
    cursor.skip_terminators();
    cursor.consume_if("HEADER");
    cursor.skip_terminators();
    while !cursor.at_eof() {
        match token_name(cursor.current()) {
            "TITLE" => {
                let value = cursor.advance().value.clone();
                title = value
                    .split_once(char::is_whitespace)
                    .map(|(_, title)| title.trim().to_string());
            }
            "ACC_TITLE" => {
                accessibility_title = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            "ACC_DESCR" => {
                accessibility_description = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.advance().value.clone();
                let open = value.find('{').expect("accessibility block requires '{'");
                let close = value.rfind('}').expect("accessibility block requires '}'");
                accessibility_description = Some(
                    value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            "DIRECTION" => {
                let value = cursor.advance().value.clone();
                direction = Some(
                    match value
                        .split_whitespace()
                        .nth(1)
                        .map(|value| value.to_ascii_uppercase())
                        .as_deref()
                    {
                        Some("TB") => DiagramDirection::Tb,
                        Some("BT") => DiagramDirection::Bt,
                        Some("LR") => DiagramDirection::Lr,
                        Some("RL") => DiagramDirection::Rl,
                        _ => {
                            return Err(token_error(
                                cursor.current(),
                                "invalid requirement direction",
                            ))
                        }
                    },
                );
            }
            "STYLE" => {
                let (node_ids, style) = parse_requirement_style(cursor.advance())?;
                style_events.push(RequirementStyleEvent::Direct { node_ids, style });
            }
            "CLASSDEF" => {
                let (class_names, style) = parse_requirement_class_def(cursor.advance())?;
                style_events.push(RequirementStyleEvent::DefineClass { class_names, style });
            }
            "CLASS" => {
                let (node_ids, class_names) = parse_requirement_class_assignment(cursor.advance())?;
                style_events.push(RequirementStyleEvent::AssignClass {
                    node_ids,
                    class_names,
                });
            }
            "INLINE_CLASS" => {
                let (node_id, class_names) = parse_requirement_inline_class(cursor.advance())?;
                style_events.push(RequirementStyleEvent::AssignClass {
                    node_ids: vec![node_id],
                    class_names,
                });
            }
            "REQUIREMENT_START" | "ELEMENT_START" => {
                let is_element = token_name(cursor.current()) == "ELEMENT_START";
                let declaration = cursor
                    .advance()
                    .value
                    .trim_end_matches('{')
                    .trim()
                    .to_string();
                let (kind, node_ref) =
                    declaration.split_once(char::is_whitespace).ok_or_else(|| {
                        token_error(cursor.current(), "invalid requirement definition")
                    })?;
                let (name, inline_classes) = parse_requirement_node_ref(node_ref);
                let mut fields = Vec::new();
                let mut requirement_metadata = RequirementMetadata::default();
                if !is_element {
                    requirement_metadata.kind = parse_requirement_kind(kind);
                }
                let mut element_metadata = RequirementElementMetadata::default();
                cursor.skip_terminators();
                while token_name(cursor.current()) != "RBRACE" {
                    if cursor.at_eof() {
                        return Err(token_error(
                            cursor.current(),
                            "unterminated requirement definition",
                        ));
                    }
                    if matches!(
                        token_name(cursor.current()),
                        "ID_FIELD"
                            | "TEXT_FIELD"
                            | "RISK_FIELD"
                            | "VERIFY_FIELD"
                            | "TYPE_FIELD"
                            | "DOCREF_FIELD"
                    ) {
                        let value = cursor.advance().value.clone();
                        if let Some((key, value)) = value.split_once(':') {
                            let field_value = unquote_requirement_value(value);
                            match key.trim().to_ascii_lowercase().as_str() {
                                "id" => {
                                    requirement_metadata.external_id = Some(field_value.clone())
                                }
                                "text" => requirement_metadata.text = Some(field_value.clone()),
                                "risk" => {
                                    requirement_metadata.risk =
                                        Some(parse_requirement_risk(&field_value));
                                }
                                "verifymethod" => {
                                    requirement_metadata.verify_method =
                                        Some(parse_requirement_verify_method(&field_value));
                                }
                                "type" => element_metadata.element_type = Some(field_value.clone()),
                                "docref" => {
                                    element_metadata.document_reference = Some(field_value.clone());
                                }
                                _ => unreachable!("requirement grammar emitted an unknown field"),
                            }
                            fields.push(format!("{}: {}", key.trim(), field_value));
                        }
                    } else {
                        cursor.advance();
                    }
                    cursor.skip_terminators();
                }
                cursor.advance();
                nodes.push(StructuralNode {
                    id: name.clone(),
                    label: name.clone(),
                    stereotype: Some(kind.to_string()),
                    node_kind: if is_element {
                        StructuralNodeKind::Element
                    } else {
                        StructuralNodeKind::Requirement
                    },
                    metadata: Some(if is_element {
                        StructuralNodeMetadata::RequirementElement(element_metadata)
                    } else {
                        StructuralNodeMetadata::Requirement(requirement_metadata)
                    }),
                    style: None,
                    compartments: vec![Compartment {
                        kind: CompartmentKind::Values,
                        entries: fields,
                    }],
                    parent_group: None,
                });
                if !inline_classes.is_empty() {
                    style_events.push(RequirementStyleEvent::AssignClass {
                        node_ids: vec![name],
                        class_names: inline_classes,
                    });
                }
            }
            "RELATIONSHIP" => {
                let token = cursor.advance().clone();
                relationships.push(parse_requirement_relationship(&token)?);
            }
            _ => {
                cursor.advance();
            }
        }
        cursor.skip_terminators();
    }
    resolve_requirement_styles(&mut nodes, style_events, cursor.current())?;
    Ok(StructuralDiagram {
        kind: StructuralKind::Requirement,
        architecture_config: None,
        render_config: Default::default(),
        title,
        accessibility_title,
        accessibility_description,
        direction,
        alignments: Vec::new(),
        nodes,
        groups: Vec::new(),
        relationships,
    })
}

fn unquote_requirement_value(value: &str) -> String {
    value.trim().trim_matches('"').to_string()
}

fn parse_requirement_risk(value: &str) -> RequirementRisk {
    match value.trim().to_ascii_lowercase().as_str() {
        "low" => RequirementRisk::Low,
        "medium" => RequirementRisk::Medium,
        "high" => RequirementRisk::High,
        _ => unreachable!("requirement grammar accepted an unknown risk"),
    }
}

fn parse_requirement_style(token: &Token) -> Result<(Vec<String>, DiagramStyle), ParseError> {
    parse_requirement_target_style(token, "style")
}

fn parse_requirement_class_def(token: &Token) -> Result<(Vec<String>, DiagramStyle), ParseError> {
    parse_requirement_target_style(token, "classDef")
}

fn parse_requirement_target_style(
    token: &Token,
    keyword: &str,
) -> Result<(Vec<String>, DiagramStyle), ParseError> {
    let value = token
        .value
        .trim_end_matches(';')
        .get(keyword.len()..)
        .expect("requirement grammar emitted the expected style keyword")
        .trim();
    let (targets, declarations) = split_requirement_head(value)
        .ok_or_else(|| token_error(token, "invalid requirement style"))?;
    let mut style = DiagramStyle::default();
    for declaration in split_requirement_segments(declarations, ',') {
        let (property, value) = declaration
            .split_once(':')
            .ok_or_else(|| token_error(token, "invalid requirement style declaration"))?;
        let value = value.trim();
        match property.trim().to_ascii_lowercase().as_str() {
            "fill" => style.fill = Some(value.to_string()),
            "stroke" => style.stroke = Some(value.to_string()),
            "color" => style.text_color = Some(value.to_string()),
            "stroke-width" => {
                let width = value
                    .strip_suffix("px")
                    .unwrap_or(value)
                    .parse::<f64>()
                    .map_err(|_| token_error(token, "invalid requirement stroke width"))?;
                if width <= 0.0 {
                    return Err(token_error(
                        token,
                        "requirement stroke width must be positive",
                    ));
                }
                style.stroke_width = Some(width);
            }
            "font-size" => {
                let size = value
                    .strip_suffix("px")
                    .unwrap_or(value)
                    .parse::<f64>()
                    .map_err(|_| token_error(token, "invalid requirement font size"))?;
                if size <= 0.0 {
                    return Err(token_error(token, "requirement font size must be positive"));
                }
                style.font_size = Some(size);
            }
            "font-weight" => {
                let weight = match value.to_ascii_lowercase().as_str() {
                    "normal" => 400,
                    "bold" => 700,
                    numeric => numeric
                        .parse::<u16>()
                        .map_err(|_| token_error(token, "invalid requirement font weight"))?,
                };
                if !(100..=900).contains(&weight) || weight % 100 != 0 {
                    return Err(token_error(
                        token,
                        "requirement font weight must be normal, bold, or 100 through 900",
                    ));
                }
                style.font_weight = Some(weight);
            }
            "font-style" => {
                style.font_italic = Some(match value.to_ascii_lowercase().as_str() {
                    "normal" => false,
                    "italic" => true,
                    _ => {
                        return Err(token_error(
                            token,
                            "requirement font style must be normal or italic",
                        ))
                    }
                });
            }
            "font-family" => {
                let family = value.trim_matches('"').trim();
                if family.is_empty() {
                    return Err(token_error(
                        token,
                        "requirement font family cannot be empty",
                    ));
                }
                style.font_family = Some(family.to_string());
            }
            property => {
                return Err(token_error(
                    token,
                    format!("unsupported requirement style property {property:?}"),
                ));
            }
        }
    }
    Ok((split_requirement_list(targets), style))
}

fn parse_requirement_class_assignment(
    token: &Token,
) -> Result<(Vec<String>, Vec<String>), ParseError> {
    let value = token
        .value
        .trim_end_matches(';')
        .get("class".len()..)
        .expect("requirement grammar emitted the class keyword")
        .trim();
    let (node_ids, class_names) = split_requirement_head(value)
        .ok_or_else(|| token_error(token, "invalid requirement class assignment"))?;
    Ok((
        split_requirement_list(node_ids),
        split_requirement_list(class_names),
    ))
}

fn parse_requirement_node_ref(value: &str) -> (String, Vec<String>) {
    let (name, classes) = value
        .split_once(":::")
        .map(|(name, classes)| (name, split_requirement_list(classes)))
        .unwrap_or((value, Vec::new()));
    (unquote_requirement_value(name), classes)
}

fn parse_requirement_inline_class(token: &Token) -> Result<(String, Vec<String>), ParseError> {
    let value = token.value.trim_end_matches(';');
    let (node_id, class_names) = value
        .split_once(":::")
        .ok_or_else(|| token_error(token, "invalid requirement inline class assignment"))?;
    Ok((
        unquote_requirement_value(node_id),
        split_requirement_list(class_names),
    ))
}

fn split_requirement_list(value: &str) -> Vec<String> {
    split_requirement_segments(value, ',')
        .into_iter()
        .map(unquote_requirement_value)
        .filter(|value| !value.is_empty())
        .collect()
}

fn split_requirement_head(value: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (index, character) in value.char_indices() {
        match character {
            '"' => quoted = !quoted,
            character if character.is_whitespace() && !quoted => {
                let tail = value[index..].trim_start();
                if !tail.is_empty() {
                    return Some((&value[..index], tail));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_requirement_segments(value: &str, separator: char) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (index, character) in value.char_indices() {
        match character {
            '"' => quoted = !quoted,
            character if character == separator && !quoted => {
                segments.push(value[start..index].trim());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    segments.push(value[start..].trim());
    segments
}

enum RequirementStyleEvent {
    DefineClass {
        class_names: Vec<String>,
        style: DiagramStyle,
    },
    AssignClass {
        node_ids: Vec<String>,
        class_names: Vec<String>,
    },
    Direct {
        node_ids: Vec<String>,
        style: DiagramStyle,
    },
}

fn resolve_requirement_styles(
    nodes: &mut [StructuralNode],
    events: Vec<RequirementStyleEvent>,
    error_token: &Token,
) -> Result<(), ParseError> {
    let mut classes = HashMap::<String, DiagramStyle>::new();
    let mut memberships = nodes
        .iter()
        .map(|node| (node.id.clone(), vec!["default".to_string()]))
        .collect::<HashMap<_, _>>();

    for event in events {
        match event {
            RequirementStyleEvent::DefineClass { class_names, style } => {
                for class_name in class_names {
                    merge_requirement_style(classes.entry(class_name.clone()).or_default(), &style);
                    for node in nodes
                        .iter_mut()
                        .filter(|node| memberships[&node.id].iter().any(|name| name == &class_name))
                    {
                        merge_requirement_style(node.style.get_or_insert_default(), &style);
                    }
                }
            }
            RequirementStyleEvent::AssignClass {
                node_ids,
                class_names,
            } => {
                for node_id in node_ids {
                    let node = requirement_style_node(nodes, &node_id, error_token)?;
                    let node_memberships = memberships
                        .get_mut(&node_id)
                        .expect("styled requirement node has memberships");
                    for class_name in &class_names {
                        node_memberships.push(class_name.clone());
                        if let Some(style) = classes.get(class_name) {
                            merge_requirement_style(node.style.get_or_insert_default(), style);
                        }
                    }
                }
            }
            RequirementStyleEvent::Direct { node_ids, style } => {
                for node_id in node_ids {
                    let node = requirement_style_node(nodes, &node_id, error_token)?;
                    merge_requirement_style(node.style.get_or_insert_default(), &style);
                }
            }
        }
    }
    Ok(())
}

fn requirement_style_node<'a>(
    nodes: &'a mut [StructuralNode],
    node_id: &str,
    token: &Token,
) -> Result<&'a mut StructuralNode, ParseError> {
    nodes
        .iter_mut()
        .find(|node| node.id == node_id)
        .ok_or_else(|| token_error(token, format!("unknown styled node {node_id:?}")))
}

fn merge_requirement_style(target: &mut DiagramStyle, source: &DiagramStyle) {
    if source.fill.is_some() {
        target.fill.clone_from(&source.fill);
    }
    if source.stroke.is_some() {
        target.stroke.clone_from(&source.stroke);
    }
    if source.stroke_width.is_some() {
        target.stroke_width = source.stroke_width;
    }
    if source.text_color.is_some() {
        target.text_color.clone_from(&source.text_color);
    }
    if source.font_size.is_some() {
        target.font_size = source.font_size;
    }
    if source.font_weight.is_some() {
        target.font_weight = source.font_weight;
    }
    if source.font_italic.is_some() {
        target.font_italic = source.font_italic;
    }
    if source.font_family.is_some() {
        target.font_family.clone_from(&source.font_family);
    }
}

fn parse_requirement_kind(value: &str) -> RequirementKind {
    match value.to_ascii_lowercase().as_str() {
        "requirement" => RequirementKind::Requirement,
        "functionalrequirement" => RequirementKind::Functional,
        "interfacerequirement" => RequirementKind::Interface,
        "performancerequirement" => RequirementKind::Performance,
        "physicalrequirement" => RequirementKind::Physical,
        "designconstraint" => RequirementKind::DesignConstraint,
        _ => unreachable!("requirement grammar accepted an unknown definition kind"),
    }
}

fn parse_requirement_verify_method(value: &str) -> RequirementVerifyMethod {
    match value.trim().to_ascii_lowercase().as_str() {
        "analysis" => RequirementVerifyMethod::Analysis,
        "inspection" => RequirementVerifyMethod::Inspection,
        "test" => RequirementVerifyMethod::Test,
        "demonstration" => RequirementVerifyMethod::Demonstration,
        _ => unreachable!("requirement grammar accepted an unknown verification method"),
    }
}

fn parse_requirement_relationship(token: &Token) -> Result<StructuralRelationship, ParseError> {
    let value = token.value.trim();
    let (from, kind, to) = if let Some((left, to)) = value.split_once("->") {
        let (from, kind) = left
            .rsplit_once('-')
            .ok_or_else(|| token_error(token, "invalid relationship"))?;
        (from, kind, to)
    } else if let Some((to, right)) = value.split_once("<-") {
        let (kind, from) = right
            .split_once('-')
            .ok_or_else(|| token_error(token, "invalid relationship"))?;
        (from, kind, to)
    } else {
        return Err(token_error(token, "invalid requirement relationship"));
    };
    let label = kind.trim().to_ascii_lowercase();
    let relationship_kind = match label.as_str() {
        "contains" => RelKind::Composition,
        "copies" => RelKind::Association,
        "derives" | "verifies" => RelKind::Dependency,
        "satisfies" => RelKind::Realization,
        "refines" => RelKind::Inheritance,
        "traces" => RelKind::Link,
        _ => return Err(token_error(token, "unknown requirement relationship")),
    };
    Ok(StructuralRelationship {
        from: unquote_requirement_value(from),
        to: unquote_requirement_value(to),
        kind: relationship_kind,
        start_arrow: false,
        end_arrow: true,
        from_group: false,
        to_group: false,
        from_port: None,
        to_port: None,
        routing: StructuralRouting::Direct,
        from_mult: None,
        to_mult: None,
        label: Some(label),
        label_offset_x: 0.0,
        label_offset_y: 0.0,
        metadata: None,
        style: None,
    })
}

pub fn parse_journey(source: &str) -> Result<(Option<String>, JourneyDiagram), ParseError> {
    let number = |key| quadrant_directive_value(source, key).and_then(|value| value.parse().ok());
    let font_size = |key| quadrant_directive_value(source, key).and_then(parse_mermaid_font_size);
    let config = JourneyConfig {
        diagram_margin_x: number("diagramMarginX"),
        diagram_margin_y: number("diagramMarginY"),
        task_width: number("width"),
        task_height: number("height"),
        task_margin: number("taskMargin"),
        task_font_size: font_size("taskFontSize"),
        task_font_family: quadrant_directive_value(source, "taskFontFamily"),
        title_font_size: font_size("titleFontSize"),
        title_font_family: quadrant_directive_value(source, "titleFontFamily"),
        title_color: quadrant_directive_value(source, "titleColor"),
        actor_colors: mermaid_directive_string_array(source, "actorColours"),
        section_fills: mermaid_directive_string_array(source, "sectionFills"),
        section_colors: mermaid_directive_string_array(source, "sectionColours"),
        left_margin: number("leftMargin"),
        max_label_width: number("maxLabelWidth"),
    };
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens =
        try_tokenize_mermaid_journey(&preprocessed.source).map_err(|message| ParseError {
            message,
            line: 1,
            col: 1,
        })?;
    let grammar = parse_parser_grammar(JOURNEY_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse journey.grammar: {error}"));
    let mut grammar_parser =
        GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH);
    grammar_parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })?;

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut sections = Vec::<JourneySection>::new();
    for token in tokens {
        match token.type_name.as_deref() {
            Some("TITLE_STATEMENT") => {
                title = Some(normalize_mermaid_line_breaks(token.value["title".len()..].trim()));
            }
            Some("ACC_TITLE_STATEMENT") => {
                accessibility_title = token
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_STATEMENT") => {
                accessibility_description = token
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_BLOCK") => {
                let open = token.value.find('{').expect("journey token requires '{'");
                let close = token.value.rfind('}').expect("journey token requires '}'");
                accessibility_description = Some(
                    token.value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            Some("SECTION_STATEMENT") => sections.push(JourneySection {
                label: normalize_mermaid_line_breaks(token.value["section".len()..].trim()),
                tasks: Vec::new(),
            }),
            Some("TASK_STATEMENT") => {
                let mut parts = token.value.split(':');
                let label = normalize_mermaid_line_breaks(parts.next().unwrap_or_default().trim());
                let score = parts
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| token_error(&token, "invalid journey task score"))?;
                let people = parts
                    .next()
                    .map(|value| {
                        value
                            .split(',')
                            .map(str::trim)
                            .filter(|person| !person.is_empty())
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                let section = sections
                    .last_mut()
                    .ok_or_else(|| token_error(&token, "journey task must follow a section"))?;
                section.tasks.push(JourneyTask {
                    label,
                    score,
                    people,
                });
            }
            _ => {}
        }
    }
    Ok((
        title,
        JourneyDiagram {
            accessibility_title,
            accessibility_description,
            config,
            sections,
        },
    ))
}

/// Parse Mermaid 11.16.1 timeline statements into temporal semantic IR.
pub fn parse_timeline(source: &str) -> Result<(Option<String>, TimelineDiagram), ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens = try_tokenize_mermaid_timeline(&preprocessed.source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(TIMELINE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse timeline.grammar: {error}"));
    let mut grammar_parser =
        GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH);
    grammar_parser.parse().map_err(|error| ParseError {
        message: error.message,
        line: error.token.line,
        col: error.token.column,
    })?;

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut direction = TimelineDirection::LeftRight;
    let mut sections = Vec::<TimelineSection>::new();
    for token in tokens {
        match token.type_name.as_deref() {
            Some("HEADER_LR") => direction = TimelineDirection::LeftRight,
            Some("HEADER_TD") => direction = TimelineDirection::TopDown,
            Some("HEADER") => direction = TimelineDirection::LeftRight,
            Some("TITLE_STATEMENT") => {
                title = Some(normalize_mermaid_line_breaks(token.value["title".len()..].trim()));
            }
            Some("ACC_TITLE_STATEMENT") => {
                accessibility_title = token.value.split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_STATEMENT") => {
                accessibility_description = token.value.split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            Some("ACC_DESCR_BLOCK") => {
                let open = token.value.find('{').expect("timeline token requires '{'");
                let close = token.value.rfind('}').expect("timeline token requires '}'");
                accessibility_description = Some(
                    token.value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            Some("SECTION_STATEMENT") => sections.push(TimelineSection {
                label: Some(normalize_mermaid_line_breaks(
                    token.value["section".len()..].trim(),
                )),
                periods: Vec::new(),
            }),
            Some("PERIOD_STATEMENT") => {
                if sections.is_empty() {
                    sections.push(TimelineSection { label: None, periods: Vec::new() });
                }
                sections.last_mut().expect("timeline section exists").periods.push(
                    TimelinePeriod {
                        label: normalize_mermaid_line_breaks(token.value.trim()),
                        events: Vec::new(),
                    },
                );
            }
            Some("EVENT_STATEMENT") => {
                let period = sections.last_mut()
                    .and_then(|section| section.periods.last_mut())
                    .ok_or_else(|| token_error(&token, "timeline event requires a preceding period"))?;
                period.events.extend(split_timeline_events(&token.value).into_iter()
                    .map(|event| normalize_mermaid_line_breaks(&event)));
            }
            _ => {}
        }
    }

    Ok((title, TimelineDiagram {
        accessibility_title,
        accessibility_description,
        config: parse_timeline_config(source),
        direction,
        sections,
    }))
}

fn split_timeline_events(raw: &str) -> Vec<String> {
    let content = raw.trim_start().strip_prefix(':').unwrap_or(raw).trim_start();
    let mut events = Vec::new();
    let mut start = 0usize;
    for (index, character) in content.char_indices() {
        if character == ':' && content[index + 1..].chars().next().is_some_and(char::is_whitespace) {
            let event = content[start..index].trim();
            if !event.is_empty() { events.push(event.to_string()); }
            start = index + 1;
        }
    }
    let event = content[start..].trim();
    if !event.is_empty() { events.push(event.to_string()); }
    events
}

fn parse_timeline_config(source: &str) -> TimelineConfig {
    let defaults = TimelineConfig::default();
    let root_front_matter = mermaid_front_matter_section(source, &["config"]);
    let front_matter = mermaid_front_matter_section(source, &["config", "timeline"]);
    let config = mermaid_directive_object(source, "timeline")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config, name).or_else(|| {
            config.lines().find_map(|line| {
                let (key, value) = line.trim().split_once(':')?;
                (key.trim() == name)
                    .then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let boolean = |name: &str, fallback: bool| {
        value(name)
            .and_then(|value| match value.to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            })
            .unwrap_or(fallback)
    };
    let padding = value("padding")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(defaults.padding);
    let left_margin = value("leftMargin")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(defaults.left_margin);
    let root_value = |name: &str| quadrant_directive_value(source, name).or_else(|| {
        root_front_matter.as_deref().and_then(|config| config.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name)
                .then(|| value.trim().trim_matches(['"', '\'']).to_string())
        }))
    });
    let font_size = root_value("fontSize")
        .and_then(parse_mermaid_font_size)
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(defaults.font_size);
    let theme_front_matter = mermaid_front_matter_section(source, &["config", "themeVariables"])
        .or_else(|| mermaid_front_matter_section(source, &["themeVariables"]));
    let theme = mermaid_directive_object(source, "themeVariables")
        .or(theme_front_matter.as_deref())
        .unwrap_or("");
    let theme_value = |name: &str| quadrant_directive_value(theme, name).or_else(|| {
        theme.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name)
                .then(|| value.trim().trim_matches(['"', '\'']).to_string())
        })
    });
    TimelineConfig {
        padding,
        left_margin,
        font_size,
        font_family: sanitize_railroad_font_family(
            theme_value("fontFamily").as_deref(),
            &defaults.font_family,
        ),
        use_max_width: boolean("useMaxWidth", defaults.use_max_width),
        disable_multicolor: boolean("disableMulticolor", defaults.disable_multicolor),
        section_colors: parse_timeline_theme_colors(source, "cScale", &defaults.section_colors),
        section_label_colors: parse_timeline_theme_colors(
            source,
            "cScaleLabel",
            &defaults.section_label_colors,
        ),
        section_inverse_colors: parse_timeline_theme_colors(
            source,
            "cScaleInv",
            &defaults.section_inverse_colors,
        ),
    }
}

fn parse_timeline_theme_colors(source: &str, prefix: &str, defaults: &[String]) -> Vec<String> {
    let front_matter = mermaid_front_matter_section(source, &["config", "themeVariables"])
        .or_else(|| mermaid_front_matter_section(source, &["themeVariables"]));
    let theme = mermaid_directive_object(source, "themeVariables")
        .or(front_matter.as_deref())
        .unwrap_or("");
    defaults.iter().enumerate().map(|(index, fallback)| {
        let key = format!("{prefix}{index}");
        let value = quadrant_directive_value(theme, &key).or_else(|| {
            theme.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key)
                    .then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        });
        sanitize_railroad_color(value.as_deref(), fallback)
    }).collect()
}

fn parse_mermaid_font_size(value: String) -> Option<f64> {
    let value = value.trim();
    for (suffix, scale) in [("rem", 16.0), ("px", 1.0), ("em", 16.0), ("ex", 8.0)] {
        if let Some(number) = value.strip_suffix(suffix) {
            return number.trim().parse::<f64>().ok().map(|size| size * scale);
        }
    }
    value.parse().ok()
}

fn mermaid_directive_string_array(source: &str, key: &str) -> Vec<String> {
    for quote in ['"', '\''] {
        let needle = format!("{quote}{key}{quote}");
        let Some(after_key) = source
            .find(&needle)
            .map(|index| &source[index + needle.len()..])
        else {
            continue;
        };
        let Some(after_open) = after_key.split_once('[').map(|(_, value)| value) else {
            continue;
        };
        let Some((values, _)) = after_open.split_once(']') else {
            continue;
        };
        return values
            .split(',')
            .map(str::trim)
            .map(|value| value.trim_matches(['"', '\'']))
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect();
    }
    Vec::new()
}

fn normalize_mermaid_line_breaks(source: &str) -> String {
    let mut output = String::new();
    let mut rest = source;
    while let Some(open) = rest.find('<') {
        output.push_str(&rest[..open]);
        let Some(relative_close) = rest[open + 1..].find('>') else {
            output.push_str(&rest[open..]);
            return output;
        };
        let close = open + 1 + relative_close;
        let tag = rest[open + 1..close]
            .chars()
            .filter(|character| !character.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect::<String>();
        if matches!(tag.as_str(), "br" | "br/" | "/br" | "/br/") {
            output.push('\n');
        } else {
            output.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    output.push_str(rest);
    output
}

fn first_keyword(source: &str) -> String {
    let mut in_front_matter = false;
    let mut can_start_front_matter = true;
    let mut in_directive = false;

    for line in source.lines() {
        let trimmed = line.trim();

        if can_start_front_matter && trimmed.is_empty() {
            continue;
        }
        if can_start_front_matter && trimmed == "---" {
            in_front_matter = true;
            can_start_front_matter = false;
            continue;
        }
        if in_front_matter {
            if trimmed == "---" {
                in_front_matter = false;
            }
            continue;
        }

        can_start_front_matter = false;
        if in_directive {
            if trimmed.contains("}%%") {
                in_directive = false;
            }
            continue;
        }
        if trimmed.starts_with("%%{") {
            in_directive = !trimmed.contains("}%%");
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }

        return trimmed
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches(':')
            .to_string();
    }
    String::new()
}

// ── classDiagram parser ───────────────────────────────────────────────────

/// Parse a Mermaid `classDiagram` block into a `StructuralDiagram`.
///
/// Handles:
/// ```text
/// classDiagram
///   class Animal { +name: String; +speak() void }
///   class Dog
///   Animal <|-- Dog : extends
/// ```
pub fn parse_class_diagram(source: &str) -> Result<StructuralDiagram, ParseError> {
    let mut nodes: Vec<StructuralNode> = Vec::new();
    let mut relationships: Vec<StructuralRelationship> = Vec::new();
    let mut title: Option<String> = None;

    let mut lines = source.lines().peekable();

    // Skip the `classDiagram` header line.
    for line in lines.by_ref() {
        let t = line.trim();
        if t == "classDiagram" {
            break;
        }
        if t.starts_with("%%") || t.is_empty() {
            continue;
        }
        if t.starts_with("title") {
            title = Some(t.trim_start_matches("title").trim().to_string());
        }
    }

    for line in lines {
        let t = line.trim();
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }

        if t.starts_with("class ") {
            let rest = t[6..].trim();
            let (id_str, body_str): (String, Option<String>) = if let Some(pos) = rest.find('{') {
                (
                    rest[..pos].trim().to_string(),
                    Some(rest[pos + 1..].trim_end_matches('}').to_string()),
                )
            } else {
                (rest.to_string(), None)
            };
            let id = id_str.trim().to_string();

            let mut compartments: Vec<Compartment> = Vec::new();
            if let Some(body) = body_str.as_deref() {
                let entries: Vec<String> = body
                    .split(';')
                    .map(|e| e.trim().to_string())
                    .filter(|e| !e.is_empty())
                    .collect();
                if !entries.is_empty() {
                    // Heuristic: entries with `()` are methods, otherwise fields.
                    let fields: Vec<String> = entries
                        .iter()
                        .filter(|e| !e.contains('('))
                        .map(|e| strip_visibility(e))
                        .collect();
                    let methods: Vec<String> = entries
                        .iter()
                        .filter(|e| e.contains('('))
                        .map(|e| strip_visibility(e))
                        .collect();
                    if !fields.is_empty() {
                        compartments.push(Compartment {
                            kind: CompartmentKind::Fields,
                            entries: fields,
                        });
                    }
                    if !methods.is_empty() {
                        compartments.push(Compartment {
                            kind: CompartmentKind::Methods,
                            entries: methods,
                        });
                    }
                }
            }

            // Update existing node or create a new one.
            if let Some(existing) = nodes.iter_mut().find(|n| n.id == id) {
                if !compartments.is_empty() {
                    existing.compartments = compartments;
                }
            } else {
                nodes.push(StructuralNode {
                    id: id.clone(),
                    label: id,
                    stereotype: None,
                    node_kind: StructuralNodeKind::Class,
                    metadata: None,
                    style: None,
                    compartments,
                    parent_group: None,
                });
            }
        } else if let Some(rel) = parse_class_relationship(t) {
            // Make sure both nodes exist.
            for id in [&rel.from, &rel.to] {
                if !nodes.iter().any(|n| &n.id == id) {
                    nodes.push(StructuralNode {
                        id: id.clone(),
                        label: id.clone(),
                        stereotype: None,
                        node_kind: StructuralNodeKind::Class,
                        metadata: None,
                        style: None,
                        compartments: vec![],
                        parent_group: None,
                    });
                }
            }
            relationships.push(rel);
        }
    }

    Ok(StructuralDiagram {
        kind: StructuralKind::Class,
        architecture_config: None,
        render_config: Default::default(),
        title,
        accessibility_title: None,
        accessibility_description: None,
        direction: None,
        alignments: Vec::new(),
        nodes,
        groups: vec![],
        relationships,
    })
}

fn strip_visibility(s: &str) -> String {
    let s = s.trim();
    if s.starts_with(['+', '-', '#', '~']) {
        s[1..].trim().to_string()
    } else {
        s.to_string()
    }
}

#[allow(dead_code)] // retained as API surface / scaffolding
#[allow(clippy::ptr_arg)] // dead code; signature kept as-is
fn strip_visibility_owned(s: &String) -> String {
    strip_visibility(s.as_str())
}

/// Parse a Mermaid class relationship line like `Animal <|-- Dog : extends`.
fn parse_class_relationship(line: &str) -> Option<StructuralRelationship> {
    // Try each arrow pattern.
    let arrows: &[(&str, RelKind)] = &[
        ("<|--", RelKind::Inheritance),
        ("<|..", RelKind::Realization),
        ("*--", RelKind::Composition),
        ("o--", RelKind::Aggregation),
        ("-->", RelKind::Association),
        ("..", RelKind::Dependency),
        ("--", RelKind::Link),
    ];
    for (arrow, kind) in arrows {
        if let Some(pos) = line.find(arrow) {
            let from = line[..pos].trim().to_string();
            let after = line[pos + arrow.len()..].trim();
            let (to, label) = if let Some(colon) = after.find(':') {
                (
                    after[..colon].trim().to_string(),
                    Some(after[colon + 1..].trim().to_string()),
                )
            } else {
                (after.to_string(), None)
            };
            if !from.is_empty() && !to.is_empty() {
                return Some(StructuralRelationship {
                    from,
                    to,
                    kind: kind.clone(),
                    start_arrow: false,
                    end_arrow: true,
                    from_group: false,
                    to_group: false,
                    from_port: None,
                    to_port: None,
                    routing: StructuralRouting::Direct,
                    from_mult: None,
                    to_mult: None,
                    label,
                    label_offset_x: 0.0,
                    label_offset_y: 0.0,
                    metadata: None,
                    style: None,
                });
            }
        }
    }
    None
}

// ── eventmodeling parser ──────────────────────────────────────────────────

fn event_model_entity_kind(value: &str) -> EventModelEntityKind {
    match value {
        "ui" => EventModelEntityKind::Ui,
        "pcr" | "processor" => EventModelEntityKind::Processor,
        "cmd" | "command" => EventModelEntityKind::Command,
        "rmo" | "readmodel" => EventModelEntityKind::ReadModel,
        "evt" | "event" => EventModelEntityKind::Event,
        _ => unreachable!("grammar restricts event-model entity kinds"),
    }
}

fn parse_event_model_config(source: &str) -> EventModelConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "eventmodeling"]);
    let config_source = mermaid_directive_object(source, "eventmodeling")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key| {
        quadrant_directive_value(config_source, key).or_else(|| {
            config_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().to_string())
            })
        })
    };
    let defaults = EventModelConfig::default();
    let non_negative = |key, fallback| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(fallback)
    };
    let positive = |key, fallback| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(fallback)
    };
    let use_max_width = value("useMaxWidth")
        .and_then(|value| match value.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
        .unwrap_or(defaults.use_max_width);
    let theme_front = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .or(theme_front.as_deref())
        .unwrap_or("");
    let theme_value = |key: &str, fallback: &str| {
        quadrant_directive_value(theme_source, key)
            .or_else(|| {
                theme_source.lines().find_map(|line| {
                    let (name, value) = line.trim().split_once(':')?;
                    (name.trim() == key)
                        .then(|| value.trim().trim_matches(['"', '\'']).to_string())
                })
            })
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    let style_defaults = EventModelStyles::default();
    EventModelConfig {
        padding: non_negative("padding", defaults.padding),
        row_height: positive("rowHeight", defaults.row_height),
        use_max_width,
        styles: EventModelStyles {
            ui_fill: theme_value("emUiFill", &style_defaults.ui_fill),
            ui_stroke: theme_value("emUiStroke", &style_defaults.ui_stroke),
            processor_fill: theme_value("emProcessorFill", &style_defaults.processor_fill),
            processor_stroke: theme_value("emProcessorStroke", &style_defaults.processor_stroke),
            read_model_fill: theme_value("emReadModelFill", &style_defaults.read_model_fill),
            read_model_stroke: theme_value("emReadModelStroke", &style_defaults.read_model_stroke),
            command_fill: theme_value("emCommandFill", &style_defaults.command_fill),
            command_stroke: theme_value("emCommandStroke", &style_defaults.command_stroke),
            event_fill: theme_value("emEventFill", &style_defaults.event_fill),
            event_stroke: theme_value("emEventStroke", &style_defaults.event_stroke),
        },
    }
}

/// Parse the Mermaid 11.16.1 event-modeling frame subset into dedicated IR.
pub fn parse_event_modeling(source: &str) -> Result<EventModelDiagram, ParseError> {
    let config = parse_event_model_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_eventmodeling(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(EVENTMODELING_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse eventmodeling.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;

    let mut diagram = EventModelDiagram {
        config,
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        entities: Vec::new(),
        data_blocks: Vec::new(),
        notes: Vec::new(),
        gwt: Vec::new(),
        frames: Vec::new(),
    };
    let mut data_blocks = HashMap::<String, EventModelDataBlock>::new();
    for token in tokens.iter().filter(|token| token_name(token) == "DATA_BLOCK") {
        let open = token.value.find('{').expect("grammar requires data block to open");
        let close = token.value.rfind('}').expect("grammar requires data block to close");
        let fields = token.value[..open].split_whitespace().collect::<Vec<_>>();
        let id = fields[1].to_string();
        let data_type = fields.get(2).map(|value| value.trim_matches('`').to_string());
        let block = EventModelDataBlock {
            id: id.clone(),
            data_type,
            data: token.value[open + 1..close].trim().to_string(),
        };
        if data_blocks.insert(id.clone(), block.clone()).is_some() {
            return Err(token_error(token, format!("duplicate event-model data block {id:?}")));
        }
        diagram.data_blocks.push(block);
    }
    let mut frame_ids = HashSet::new();
    let mut frame_authored_kinds = HashMap::<String, String>::new();
    let mut explicit_source_checks = Vec::<(
        usize,
        usize,
        EventModelEntityKind,
        Vec<String>,
    )>::new();
    let mut previous_id: Option<String> = None;

    for token in &tokens {
        match token_name(token) {
            "TITLE_STATEMENT" => {
                diagram.title = Some(unquote_mermaid_string(token.value["title".len()..].trim()));
            }
            "ACC_TITLE_STATEMENT" => {
                diagram.accessibility_title = Some(xychart_metadata_value(token));
            }
            "ACC_DESCR_STATEMENT" => {
                diagram.accessibility_description = Some(xychart_metadata_value(token));
            }
            "ACC_DESCR_BLOCK" => {
                let open = token.value.find('{').expect("grammar requires '{'");
                let close = token.value.rfind('}').expect("grammar requires '}'");
                diagram.accessibility_description =
                    Some(token.value[open + 1..close].trim().to_string());
            }
            "ENTITY_STATEMENT" => {
                let id = token.value["entity".len()..].trim().to_string();
                let namespace = id.rsplit_once('.').map(|(prefix, _)| prefix.to_string());
                diagram.entities.push(EventModelEntity { id, namespace });
            }
            "FRAME_STATEMENT" => {
                let data_start = [
                    token.value.find('{'),
                    token.value.find('"'),
                    token.value.find('\''),
                ]
                .into_iter()
                .flatten()
                .min();
                let inline_data = data_start.map(|start| {
                    let delimiter = token.value.as_bytes()[start] as char;
                    let close_delimiter = if delimiter == '{' { '}' } else { delimiter };
                    let close = token.value.rfind(close_delimiter)
                        .expect("grammar requires inline data to close");
                    token.value[start + 1..close].trim().to_string()
                });
                let mut frame_end = data_start.unwrap_or(token.value.len());
                let data_type = data_start.and_then(|start| {
                    let prefix = token.value[..start].trim_end();
                    if !prefix.ends_with('`') {
                        return None;
                    }
                    let start = prefix[..prefix.len() - 1].rfind('`')?;
                    frame_end = start;
                    Some(prefix[start + 1..prefix.len() - 1].to_string())
                });
                let fields = token.value[..frame_end].split_whitespace().collect::<Vec<_>>();
                let reset = matches!(fields[0], "rf" | "resetframe");
                let id = fields[1].to_string();
                if !frame_ids.insert(id.clone()) {
                    return Err(token_error(token, format!("duplicate event-model frame {id:?}")));
                }
                let kind = event_model_entity_kind(fields[2]);
                frame_authored_kinds.insert(id.clone(), fields[2].to_string());
                let entity = fields[3];
                let namespace = entity.rsplit_once('.').map(|(prefix, _)| prefix.to_string());
                let explicit_source_frames = fields[4..]
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .map(|source| (*source).to_string())
                    .collect::<Vec<_>>();
                let mut source_frames = explicit_source_frames.clone();
                if source_frames.is_empty() && !reset {
                    if let Some(previous) = &previous_id {
                        source_frames.push(previous.clone());
                    }
                }
                if !explicit_source_frames.is_empty() {
                    explicit_source_checks.push((
                        token.line,
                        token.column,
                        kind.clone(),
                        explicit_source_frames,
                    ));
                }
                diagram.frames.push(EventModelFrame {
                    id: id.clone(),
                    entity_id: entity.to_string(),
                    label: entity.to_string(),
                    namespace,
                    kind,
                    reset,
                    source_frames,
                    data_reference: None,
                    data_type,
                    data: inline_data,
                });
                previous_id = Some(id);
            }
            "DATA_REFERENCE" => {
                let reference = token.value[2..token.value.len() - 2].to_string();
                let block = data_blocks.get(&reference).ok_or_else(|| {
                    token_error(token, format!("unknown event-model data block {reference:?}"))
                })?;
                let frame = diagram.frames.last_mut().expect("grammar attaches data references to frames");
                frame.data_reference = Some(reference);
                frame.data_type = block.data_type.clone();
                frame.data = Some(block.data.clone());
            }
            "NOTE_BLOCK" => {
                let open = token.value.find('{').expect("grammar requires note block to open");
                let close = token.value.rfind('}').expect("grammar requires note block to close");
                let fields = token.value[..open].split_whitespace().collect::<Vec<_>>();
                diagram.notes.push(EventModelNote {
                    source_frame: fields[1].to_string(),
                    data_type: fields.get(2).map(|value| value.trim_matches('`').to_string()),
                    data: token.value[open + 1..close].trim().to_string(),
                });
            }
            "GWT_BLOCK" => {
                let fields = token.value.split_whitespace().collect::<Vec<_>>();
                let mut gwt = EventModelGwt {
                    source_frame: fields[1].to_string(),
                    given: Vec::new(),
                    when: Vec::new(),
                    then: Vec::new(),
                };
                let mut section = "given";
                let mut index = 3;
                while index < fields.len() {
                    if matches!(fields[index], "when" | "then") {
                        section = fields[index];
                        index += 1;
                        continue;
                    }
                    let statement = EventModelGwtStatement {
                        kind: event_model_entity_kind(fields[index]),
                        entity_id: fields[index + 1].to_string(),
                    };
                    match section {
                        "given" => gwt.given.push(statement),
                        "when" => gwt.when.push(statement),
                        "then" => gwt.then.push(statement),
                        _ => unreachable!("grammar restricts GWT sections"),
                    }
                    index += 2;
                }
                diagram.gwt.push(gwt);
            }
            _ => {}
        }
    }

    for frame in &diagram.frames {
        for source_id in &frame.source_frames {
            if !frame_ids.contains(source_id) {
                return Err(ParseError {
                    message: format!("unknown source frame {source_id:?} for {:?}", frame.id),
                    line: 1,
                    col: 1,
                });
            }
        }
    }
    let mut source_type_errors = Vec::new();
    let mut first_source_type_location = None;
    for (line, col, target_kind, source_ids) in explicit_source_checks {
        let (target_label, expected_source_label) = match target_kind {
            EventModelEntityKind::Command => ("command", "ui or processor"),
            EventModelEntityKind::Event => ("event", "command"),
            EventModelEntityKind::ReadModel => ("read model", "event"),
            EventModelEntityKind::Processor => ("processor", "read model"),
            EventModelEntityKind::Ui => ("ui", "read model"),
        };
        for source_id in source_ids {
            let Some(source_kind) = frame_authored_kinds.get(&source_id) else {
                continue;
            };
            let allowed = match target_kind {
                EventModelEntityKind::Command => matches!(
                    source_kind.as_str(),
                    "ui" | "pcr" | "processor"
                ),
                EventModelEntityKind::Event => {
                    matches!(source_kind.as_str(), "cmd" | "command")
                }
                EventModelEntityKind::ReadModel => {
                    matches!(source_kind.as_str(), "evt" | "event")
                }
                EventModelEntityKind::Processor | EventModelEntityKind::Ui => {
                    matches!(source_kind.as_str(), "rmo" | "readmodel")
                }
            };
            if !allowed {
                first_source_type_location.get_or_insert((line, col));
                source_type_errors.push(format!(
                    "A {target_label} can only receive input from a {expected_source_label}, not from '{source_kind}'."
                ));
            }
        }
    }
    if let Some((line, col)) = first_source_type_location {
        return Err(ParseError {
            message: source_type_errors.join("\n"),
            line,
            col,
        });
    }
    for note in &diagram.notes {
        if !frame_ids.contains(&note.source_frame) {
            return Err(ParseError {
                message: format!("unknown source frame {:?} for event-model note", note.source_frame),
                line: 1,
                col: 1,
            });
        }
    }
    for gwt in &diagram.gwt {
        if !frame_ids.contains(&gwt.source_frame) {
            return Err(ParseError {
                message: format!("unknown source frame {:?} for event-model GWT", gwt.source_frame),
                line: 1,
                col: 1,
            });
        }
    }
    Ok(diagram)
}

// ── treemap parser ────────────────────────────────────────────────────────

fn parse_treemap_config(source: &str) -> diagram_ir::TreemapConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "treemap"]);
    let config_source = mermaid_directive_object(source, "treemap")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key| {
        quadrant_directive_value(config_source, key).or_else(|| {
            config_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['\"', '\'']).to_string())
            })
        })
    };
    let defaults = diagram_ir::TreemapConfig::default();
    let non_negative = |key, fallback| value(key).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(fallback);
    let positive = |key, fallback| value(key).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback);
    let optional_positive = |key| value(key).and_then(parse_mermaid_font_size)
        .filter(|value| value.is_finite() && *value > 0.0);
    let optional_color = |key| value(key).filter(|value| !value.is_empty());
    let boolean = |key, fallback| value(key).and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(fallback);
    let theme_front = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .or(theme_front.as_deref())
        .unwrap_or("");
    let theme_value = |key: &str| {
        quadrant_directive_value(theme_source, key).or_else(|| {
            theme_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().trim_matches(['\"', '\'']).to_string())
            })
        }).filter(|value| !value.is_empty())
    };
    let mut theme = defaults.theme.clone();
    for index in 0..12 {
        if let Some(value) = theme_value(&format!("cScale{index}")) { theme.fills[index] = value; }
        if let Some(value) = theme_value(&format!("cScalePeer{index}")) { theme.strokes[index] = value; }
        if let Some(value) = theme_value(&format!("cScaleLabel{index}")) { theme.labels[index] = value; }
    }
    diagram_ir::TreemapConfig {
        use_max_width: boolean("useMaxWidth", defaults.use_max_width),
        padding: non_negative("padding", defaults.padding),
        diagram_padding: non_negative("diagramPadding", defaults.diagram_padding),
        show_values: boolean("showValues", defaults.show_values),
        node_width: positive("nodeWidth", defaults.node_width),
        node_height: positive("nodeHeight", defaults.node_height),
        border_width: non_negative("borderWidth", defaults.border_width),
        value_font_size: positive("valueFontSize", defaults.value_font_size),
        label_font_size: positive("labelFontSize", defaults.label_font_size),
        section_stroke_color: optional_color("sectionStrokeColor"),
        section_stroke_width: optional_positive("sectionStrokeWidth"),
        section_fill_color: optional_color("sectionFillColor"),
        leaf_stroke_color: optional_color("leafStrokeColor"),
        leaf_stroke_width: optional_positive("leafStrokeWidth"),
        leaf_fill_color: optional_color("leafFillColor"),
        label_color: optional_color("labelColor"),
        value_color: optional_color("valueColor"),
        title_color: optional_color("titleColor"),
        title_font_size: optional_positive("titleFontSize"),
        value_format: value("valueFormat").filter(|value| !value.is_empty()).unwrap_or(defaults.value_format),
        theme,
    }
}

/// Parse the Mermaid 11.16.1 quoted, indentation-based treemap syntax.
pub fn parse_treemap(source: &str) -> Result<TreemapDiagram, ParseError> {
    let config = parse_treemap_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_treemap(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(TREEMAP_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse treemap.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;

    let mut diagram = TreemapDiagram {
        config,
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        nodes: Vec::new(),
    };
    let mut class_styles = HashMap::<String, diagram_ir::TreemapStyle>::new();
    for token in tokens.iter().filter(|token| token_name(token) == "CLASS_DEF_STATEMENT") {
        let declaration = token.value.trim().trim_end_matches(';').trim();
        let value = declaration.strip_prefix("classDef").expect("grammar requires classDef").trim();
        let mut parts = value.splitn(2, char::is_whitespace);
        let name = parts.next().expect("grammar requires a class name");
        let declarations = parts.next().unwrap_or("").trim();
        class_styles.insert(name.to_string(), parse_treemap_style(token, declarations)?);
    }
    let mut ancestors = Vec::<(usize, String)>::new();

    for (line_index, line) in prepared.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || matches!(trimmed, "treemap" | "treemap-beta") {
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("title") {
            diagram.title = Some(value.trim().to_string());
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("accTitle:") {
            diagram.accessibility_title = Some(value.trim().to_string());
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("accDescr:") {
            diagram.accessibility_description = Some(value.trim().to_string());
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("accDescr") {
            if let Some(value) = value.trim().strip_prefix('{').and_then(|value| value.strip_suffix('}')) {
                diagram.accessibility_description = Some(value.trim().to_string());
            }
            continue;
        }
        if trimmed.starts_with("classDef") {
            continue;
        }

        let indentation = line
            .chars()
            .take_while(|character| character.is_whitespace())
            .map(|character| if character == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let quote = trimmed.chars().next().unwrap_or_default();
        let closing = trimmed[1..].find(quote).map(|offset| offset + 1).ok_or_else(|| ParseError {
            message: "unterminated treemap node label".into(),
            line: line_index + 1,
            col: indentation + 1,
        })?;
        let label = trimmed[1..closing].to_string();
        let remainder = trimmed[closing + 1..].trim();
        let (value_text, class_selector) = remainder
            .split_once(":::")
            .map_or((remainder, None), |(value, class)| (value.trim(), Some(class.trim().to_string())));
        let value = value_text
            .strip_prefix(':')
            .or_else(|| value_text.strip_prefix(','))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.replace(['_', ','], "").parse::<f64>())
            .transpose()
            .map_err(|_| ParseError {
                message: format!("invalid treemap value for {label:?}"),
                line: line_index + 1,
                col: closing + 2,
            })?;
        if value.is_some_and(|value| !value.is_finite() || value < 0.0) {
            return Err(ParseError {
                message: "treemap values must be finite and non-negative".into(),
                line: line_index + 1,
                col: closing + 2,
            });
        }

        while ancestors.last().is_some_and(|(depth, _)| *depth >= indentation) {
            ancestors.pop();
        }
        let id = format!("treemap-{}", diagram.nodes.len() + 1);
        let parent_id = ancestors.last().map(|(_, id)| id.clone());
        let style = class_selector.as_ref().and_then(|class| class_styles.get(class)).cloned();
        diagram.nodes.push(TreemapNode {
            id: id.clone(),
            label,
            value,
            class_selector,
            style,
            parent_id,
        });
        ancestors.push((indentation, id));
    }

    Ok(diagram)
}

fn parse_treemap_style(token: &Token, source: &str) -> Result<diagram_ir::TreemapStyle, ParseError> {
    let mut style = diagram_ir::TreemapStyle::default();
    for declaration in split_style_declarations(source) {
        let (property, value) = declaration.split_once(':')
            .ok_or_else(|| token_error(token, format!("invalid treemap style {declaration:?}")))?;
        let value = value.trim().trim_matches(['\'', '"']);
        match property.trim().to_ascii_lowercase().as_str() {
            "opacity" => style.opacity = Some(parse_treemap_opacity(token, value)?),
            "fill-opacity" => style.fill_opacity = Some(parse_treemap_opacity(token, value)?),
            "stroke-opacity" => style.stroke_opacity = Some(parse_treemap_opacity(token, value)?),
            "stroke-dashoffset" => {
                style.stroke_dash_offset = Some(value.strip_suffix("px").unwrap_or(value).trim().parse::<f64>().ok()
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| token_error(token, "invalid treemap stroke dash offset"))?);
            }
            "border-radius" => style.border_radius = Some(parse_treemap_border_radius(token, value)?),
            "text-align" => style.text_align = Some(match value.to_ascii_lowercase().as_str() {
                "left" | "start" => diagram_ir::TreemapTextAlign::Start,
                "center" => diagram_ir::TreemapTextAlign::Center,
                "right" | "end" => diagram_ir::TreemapTextAlign::End,
                "justify" => diagram_ir::TreemapTextAlign::Justify,
                _ => return Err(token_error(token, "treemap text-align must be left, center, right, start, end, or justify")),
            }),
            "text-align-last" => style.text_align_last = Some(match value.to_ascii_lowercase().as_str() {
                "auto" => diagram_ir::TreemapTextAlignLast::Auto,
                "left" | "start" => diagram_ir::TreemapTextAlignLast::Start,
                "center" => diagram_ir::TreemapTextAlignLast::Center,
                "right" | "end" => diagram_ir::TreemapTextAlignLast::End,
                "justify" => diagram_ir::TreemapTextAlignLast::Justify,
                _ => return Err(token_error(token, "treemap text-align-last must be auto, left, center, right, start, end, or justify")),
            }),
            "text-justify" => style.text_justify = Some(match value.to_ascii_lowercase().as_str() {
                "auto" => diagram_ir::TreemapTextJustify::Auto,
                "none" => diagram_ir::TreemapTextJustify::None,
                "inter-word" => diagram_ir::TreemapTextJustify::InterWord,
                "inter-character" => diagram_ir::TreemapTextJustify::InterCharacter,
                _ => return Err(token_error(token, "treemap text-justify must be auto, none, inter-word, or inter-character")),
            }),
            "text-transform" => style.text_transform = Some(match value.to_ascii_lowercase().as_str() {
                "none" => diagram_ir::TreemapTextTransform::None,
                "uppercase" => diagram_ir::TreemapTextTransform::Uppercase,
                "lowercase" => diagram_ir::TreemapTextTransform::Lowercase,
                "capitalize" => diagram_ir::TreemapTextTransform::Capitalize,
                "full-width" => diagram_ir::TreemapTextTransform::FullWidth,
                "full-size-kana" => diagram_ir::TreemapTextTransform::FullSizeKana,
                _ => return Err(token_error(token, "unsupported treemap text-transform")),
            }),
            "text-decoration" => parse_treemap_text_decoration(token, value, &mut style)?,
            "text-decoration-line" => style.text_decoration = Some(
                parse_treemap_text_decoration_line(token, value)?
            ),
            "text-decoration-color" if value.eq_ignore_ascii_case("currentcolor") => {
                style.text_decoration_color = Some(diagram_ir::TreemapTextDecorationColor::CurrentColor);
            }
            "text-decoration-color" if !value.is_empty() => {
                style.text_decoration_color = Some(diagram_ir::TreemapTextDecorationColor::Color(value.into()));
            }
            "text-decoration-color" => return Err(token_error(token, "treemap text-decoration-color cannot be empty")),
            "text-decoration-style" => style.text_decoration_style = Some(match value.to_ascii_lowercase().as_str() {
                "solid" => diagram_ir::TreemapTextDecorationStyle::Solid,
                "double" => diagram_ir::TreemapTextDecorationStyle::Double,
                "dotted" => diagram_ir::TreemapTextDecorationStyle::Dotted,
                "dashed" => diagram_ir::TreemapTextDecorationStyle::Dashed,
                "wavy" => diagram_ir::TreemapTextDecorationStyle::Wavy,
                _ => return Err(token_error(token, "unsupported treemap text-decoration-style")),
            }),
            "text-decoration-thickness" => style.text_decoration_thickness = Some(
                parse_treemap_text_decoration_thickness(token, value)?
            ),
            "text-underline-offset" => style.text_underline_offset = Some(
                parse_treemap_text_underline_offset(token, value)?
            ),
            "text-underline-position" => style.text_underline_position = Some(match value.to_ascii_lowercase().as_str() {
                "auto" => diagram_ir::TreemapTextUnderlinePosition::Auto,
                "from-font" => diagram_ir::TreemapTextUnderlinePosition::FromFont,
                "under" => diagram_ir::TreemapTextUnderlinePosition::Under,
                _ => return Err(token_error(token, "treemap text-underline-position must be auto, from-font, or under")),
            }),
            "line-height" => style.line_height = Some(parse_treemap_line_height(token, value)?),
            "text-indent" => {
                let (indent, hanging, each_line) = parse_treemap_text_indent(token, value)?;
                style.text_indent = Some(indent);
                style.text_indent_hanging = hanging;
                style.text_indent_each_line = each_line;
            }
            "white-space" => style.white_space = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => diagram_ir::TreemapWhiteSpace::Normal,
                "nowrap" => diagram_ir::TreemapWhiteSpace::NoWrap,
                "pre" => diagram_ir::TreemapWhiteSpace::Pre,
                "pre-wrap" => diagram_ir::TreemapWhiteSpace::PreWrap,
                "pre-line" => diagram_ir::TreemapWhiteSpace::PreLine,
                "break-spaces" => diagram_ir::TreemapWhiteSpace::BreakSpaces,
                _ => return Err(token_error(token, "unsupported treemap white-space")),
            }),
            "white-space-collapse" => style.white_space = Some(match value.to_ascii_lowercase().as_str() {
                "collapse" => diagram_ir::TreemapWhiteSpace::Normal,
                "preserve" => diagram_ir::TreemapWhiteSpace::PreWrap,
                "preserve-breaks" => diagram_ir::TreemapWhiteSpace::PreLine,
                "preserve-spaces" => diagram_ir::TreemapWhiteSpace::PreserveSpaces,
                "break-spaces" => diagram_ir::TreemapWhiteSpace::BreakSpaces,
                _ => return Err(token_error(token, "treemap white-space-collapse must be collapse, preserve, preserve-breaks, preserve-spaces, or break-spaces")),
            }),
            "overflow-wrap" | "word-wrap" => style.overflow_wrap = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => diagram_ir::TreemapOverflowWrap::Normal,
                "break-word" => diagram_ir::TreemapOverflowWrap::BreakWord,
                "anywhere" => diagram_ir::TreemapOverflowWrap::Anywhere,
                _ => return Err(token_error(token, "treemap overflow-wrap must be normal, break-word, or anywhere")),
            }),
            "word-break" => style.word_break = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => diagram_ir::TreemapWordBreak::Normal,
                "break-all" => diagram_ir::TreemapWordBreak::BreakAll,
                "keep-all" => diagram_ir::TreemapWordBreak::KeepAll,
                _ => return Err(token_error(token, "treemap word-break must be normal, break-all, or keep-all")),
            }),
            "line-break" => style.line_break = Some(match value.to_ascii_lowercase().as_str() {
                "auto" => diagram_ir::TreemapLineBreak::Auto,
                "loose" => diagram_ir::TreemapLineBreak::Loose,
                "normal" => diagram_ir::TreemapLineBreak::Normal,
                "strict" => diagram_ir::TreemapLineBreak::Strict,
                "anywhere" => diagram_ir::TreemapLineBreak::Anywhere,
                _ => return Err(token_error(token, "treemap line-break must be auto, loose, normal, strict, or anywhere")),
            }),
            "hyphens" => style.hyphens = Some(match value.to_ascii_lowercase().as_str() {
                "none" => diagram_ir::TreemapHyphens::None,
                "manual" => diagram_ir::TreemapHyphens::Manual,
                _ => return Err(token_error(token, "treemap hyphens must be none or manual")),
            }),
            "hyphenate-character" => {
                style.hyphenate_character = Some(if value.eq_ignore_ascii_case("auto") {
                    diagram_ir::TreemapHyphenateCharacter::Auto
                } else if let Some(character) = value.strip_prefix('"').and_then(|value| value.strip_suffix('"'))
                    .filter(|value| !value.is_empty()).or_else(|| (!value.is_empty()).then_some(value)) {
                    diagram_ir::TreemapHyphenateCharacter::Character(character.into())
                } else {
                    return Err(token_error(token, "treemap hyphenate-character must be auto or a non-empty quoted string"));
                });
            }
            "text-overflow" => style.text_overflow = Some(match value.to_ascii_lowercase().as_str() {
                "clip" => diagram_ir::TreemapTextOverflow::Clip,
                "ellipsis" => diagram_ir::TreemapTextOverflow::Ellipsis,
                _ => return Err(token_error(token, "treemap text-overflow must be clip or ellipsis")),
            }),
            "text-wrap-mode" => style.text_wrap_mode = Some(match value.to_ascii_lowercase().as_str() {
                "wrap" => diagram_ir::TreemapTextWrapMode::Wrap,
                "nowrap" => diagram_ir::TreemapTextWrapMode::NoWrap,
                _ => return Err(token_error(token, "treemap text-wrap-mode must be wrap or nowrap")),
            }),
            "text-wrap" => match value.to_ascii_lowercase().as_str() {
                "wrap" => {
                    style.text_wrap_mode = Some(diagram_ir::TreemapTextWrapMode::Wrap);
                    style.text_wrap_style = Some(diagram_ir::TreemapTextWrapStyle::Auto);
                }
                "nowrap" => {
                    style.text_wrap_mode = Some(diagram_ir::TreemapTextWrapMode::NoWrap);
                    style.text_wrap_style = Some(diagram_ir::TreemapTextWrapStyle::Auto);
                }
                "balance" => {
                    style.text_wrap_mode = Some(diagram_ir::TreemapTextWrapMode::Wrap);
                    style.text_wrap_style = Some(diagram_ir::TreemapTextWrapStyle::Balance);
                }
                "pretty" => {
                    style.text_wrap_mode = Some(diagram_ir::TreemapTextWrapMode::Wrap);
                    style.text_wrap_style = Some(diagram_ir::TreemapTextWrapStyle::Pretty);
                }
                "stable" => {
                    style.text_wrap_mode = Some(diagram_ir::TreemapTextWrapMode::Wrap);
                    style.text_wrap_style = Some(diagram_ir::TreemapTextWrapStyle::Stable);
                }
                _ => return Err(token_error(token, "treemap text-wrap must be wrap, nowrap, balance, or pretty")),
            },
            "text-wrap-style" => style.text_wrap_style = Some(match value.to_ascii_lowercase().as_str() {
                "auto" => diagram_ir::TreemapTextWrapStyle::Auto,
                "balance" => diagram_ir::TreemapTextWrapStyle::Balance,
                "pretty" => diagram_ir::TreemapTextWrapStyle::Pretty,
                "stable" => diagram_ir::TreemapTextWrapStyle::Stable,
                _ => return Err(token_error(token, "treemap text-wrap-style must be auto, balance, pretty, or stable")),
            }),
            "letter-spacing" => style.letter_spacing = Some(parse_treemap_letter_spacing(token, value)?),
            "word-spacing" => style.word_spacing = Some(parse_treemap_word_spacing(token, value)?),
            "direction" => style.direction = Some(match value.to_ascii_lowercase().as_str() {
                "ltr" => diagram_ir::TreemapTextDirection::LeftToRight,
                "rtl" => diagram_ir::TreemapTextDirection::RightToLeft,
                _ => return Err(token_error(token, "treemap direction must be ltr or rtl")),
            }),
            "font-stretch" => style.font_stretch = Some(match value.to_ascii_lowercase().as_str() {
                "ultra-condensed" => diagram_ir::TreemapFontStretch::UltraCondensed,
                "extra-condensed" => diagram_ir::TreemapFontStretch::ExtraCondensed,
                "condensed" => diagram_ir::TreemapFontStretch::Condensed,
                "semi-condensed" => diagram_ir::TreemapFontStretch::SemiCondensed,
                "normal" => diagram_ir::TreemapFontStretch::Normal,
                "semi-expanded" => diagram_ir::TreemapFontStretch::SemiExpanded,
                "expanded" => diagram_ir::TreemapFontStretch::Expanded,
                "extra-expanded" => diagram_ir::TreemapFontStretch::ExtraExpanded,
                "ultra-expanded" => diagram_ir::TreemapFontStretch::UltraExpanded,
                _ => diagram_ir::TreemapFontStretch::Percentage(
                    value.strip_suffix('%').and_then(|value| value.trim().parse::<f64>().ok())
                        .filter(|value| value.is_finite() && *value > 0.0)
                        .ok_or_else(|| token_error(token, "unsupported treemap font-stretch"))?
                ),
            }),
            "font-size" => style.font_size = Some(parse_treemap_font_size(token, value)?),
            "font-weight" => {
                let weight = match value.to_ascii_lowercase().as_str() {
                    "normal" => 400,
                    "bold" | "bolder" => 700,
                    "lighter" => 300,
                    numeric => numeric.parse::<u16>()
                        .ok().filter(|weight| (1..=1000).contains(weight))
                        .ok_or_else(|| token_error(token, "treemap font-weight must be normal, bold, bolder, lighter, or an integer from 1 through 1000"))?,
                };
                style.node.font_weight = Some(weight);
            }
            "text-shadow" => style.text_shadow = Some(parse_treemap_text_shadow(token, value)?),
            "tab-size" => style.tab_size = Some(value.parse::<u16>().ok()
                .filter(|value| *value <= 256)
                .ok_or_else(|| token_error(token, "treemap tab-size must be an integer from 0 through 256"))?),
            _ => merge_treemap_node_style(&mut style.node, &parse_block_style(token, declaration)?),
        }
    }
    Ok(style)
}

fn parse_treemap_font_size(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapFontSize, ParseError> {
    let source = source.trim();
    let parsed = match source.to_ascii_lowercase().as_str() {
        "xx-small" => Some(diagram_ir::TreemapFontSize::Pixels(9.0)),
        "x-small" => Some(diagram_ir::TreemapFontSize::Pixels(10.0)),
        "small" => Some(diagram_ir::TreemapFontSize::Pixels(13.0)),
        "medium" => Some(diagram_ir::TreemapFontSize::Pixels(16.0)),
        "large" => Some(diagram_ir::TreemapFontSize::Pixels(18.0)),
        "x-large" => Some(diagram_ir::TreemapFontSize::Pixels(24.0)),
        "xx-large" => Some(diagram_ir::TreemapFontSize::Pixels(32.0)),
        "xxx-large" => Some(diagram_ir::TreemapFontSize::Pixels(48.0)),
        "smaller" => Some(diagram_ir::TreemapFontSize::Factor(5.0 / 6.0)),
        "larger" => Some(diagram_ir::TreemapFontSize::Factor(1.2)),
        _ => None,
    }.or_else(|| if let Some(value) = source.strip_suffix('%') {
        value.trim().parse::<f64>().ok()
            .map(|value| diagram_ir::TreemapFontSize::Factor(value / 100.0))
    } else if let Some(value) = source.strip_suffix("rem") {
        value.trim().parse::<f64>().ok()
            .map(|value| diagram_ir::TreemapFontSize::Pixels(value * 16.0))
    } else if let Some(value) = source.strip_suffix("em") {
        value.trim().parse::<f64>().ok().map(diagram_ir::TreemapFontSize::Factor)
    } else {
        source.strip_suffix("px").unwrap_or(source).trim().parse::<f64>().ok()
            .map(diagram_ir::TreemapFontSize::Pixels)
    });
    parsed.filter(|size| match size {
        diagram_ir::TreemapFontSize::Pixels(value) | diagram_ir::TreemapFontSize::Factor(value) =>
            value.is_finite() && *value > 0.0,
    }).ok_or_else(|| token_error(token, "unsupported treemap font-size"))
}

fn parse_treemap_border_radius(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapBorderRadius, ParseError> {
    let source = source.trim();
    let radius = if let Some(value) = source.strip_suffix('%') {
        value.trim().parse::<f64>().ok()
            .map(|value| diagram_ir::TreemapBorderRadius::Factor(value / 100.0))
    } else {
        source.strip_suffix("px").unwrap_or(source).trim().parse::<f64>().ok()
            .map(diagram_ir::TreemapBorderRadius::Pixels)
    };
    radius.filter(|radius| match radius {
        diagram_ir::TreemapBorderRadius::Pixels(value) | diagram_ir::TreemapBorderRadius::Factor(value) =>
            value.is_finite() && *value >= 0.0,
    }).ok_or_else(|| token_error(token, "treemap border-radius must be a non-negative pixel or percentage value"))
}

fn split_style_declarations(source: &str) -> Vec<&str> {
    let mut declarations = Vec::new();
    let mut start = 0;
    let mut depth = 0_u32;
    let mut quote = None;
    for (index, character) in source.char_indices() {
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let next = source[index + 1..].trim_start();
                let property = next.split_ascii_whitespace().next().unwrap_or_default();
                if property.contains(':') {
                    declarations.push(source[start..index].trim());
                    start = index + 1;
                }
            }
            _ => {}
        }
    }
    declarations.push(source[start..].trim());
    declarations.into_iter().filter(|value| !value.is_empty()).collect()
}

fn parse_treemap_opacity(token: &Token, source: &str) -> Result<f64, ParseError> {
    let value = source.strip_suffix('%').map_or_else(
        || source.parse::<f64>().ok(),
        |value| value.trim().parse::<f64>().ok().map(|value| value / 100.0),
    );
    value.filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        .ok_or_else(|| token_error(token, "treemap opacity must be between 0 and 1 or 0% and 100%"))
}

fn parse_treemap_letter_spacing(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapLetterSpacing, ParseError> {
    if source.eq_ignore_ascii_case("normal") {
        return Ok(diagram_ir::TreemapLetterSpacing::Normal);
    }
    let (number, factor) = if let Some(number) = source.strip_suffix("px") {
        (number, false)
    } else if let Some(number) = source.strip_suffix("em") {
        (number, true)
    } else {
        return Err(token_error(token, "treemap letter-spacing must be normal or a px or em length"));
    };
    let value = number.trim().parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or_else(|| token_error(token, "invalid treemap letter-spacing"))?;
    Ok(if factor {
        diagram_ir::TreemapLetterSpacing::Factor(value)
    } else {
        diagram_ir::TreemapLetterSpacing::Pixels(value)
    })
}

fn parse_treemap_word_spacing(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapWordSpacing, ParseError> {
    let source = source.trim();
    if source.eq_ignore_ascii_case("normal") {
        return Ok(diagram_ir::TreemapWordSpacing::Normal);
    }
    let (number, is_factor) = if let Some(value) = source.strip_suffix("px") {
        (value.trim(), false)
    } else if let Some(value) = source.strip_suffix("em") {
        (value.trim(), true)
    } else {
        return Err(token_error(token, "treemap word-spacing must be normal or a px or em length"));
    };
    let value = number.parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or_else(|| token_error(token, "invalid treemap word-spacing"))?;
    Ok(if is_factor {
        diagram_ir::TreemapWordSpacing::Factor(value)
    } else {
        diagram_ir::TreemapWordSpacing::Pixels(value)
    })
}

fn parse_treemap_text_shadow(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapTextShadow, ParseError> {
    if source.eq_ignore_ascii_case("none") {
        return Ok(diagram_ir::TreemapTextShadow::None);
    }
    if source.split(',').any(|shadow| shadow.trim().eq_ignore_ascii_case("none")) {
        return Err(token_error(token, "treemap text-shadow none cannot be combined with shadow layers"));
    }
    let shadows = source.split(',').map(|shadow| parse_treemap_text_shadow_layer(token, shadow.trim()))
        .collect::<Result<Vec<_>, _>>()?;
    if shadows.is_empty() {
        return Err(token_error(token, "treemap text-shadow requires at least one layer"));
    }
    Ok(diagram_ir::TreemapTextShadow::Shadows(shadows))
}

fn parse_treemap_text_shadow_layer(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapTextShadowLayer, ParseError> {
    let mut lengths = Vec::new();
    let mut color = None;
    for value in source.split_ascii_whitespace() {
        let length = if value == "0" {
            Some(0.0)
        } else {
            value.strip_suffix("px").and_then(|number| number.parse::<f64>().ok())
        };
        if let Some(length) = length.filter(|length| length.is_finite()) {
            lengths.push(length);
        } else if color.replace(value.to_string()).is_some() {
            return Err(token_error(token, "treemap text-shadow supports one color"));
        }
    }
    if !(2..=3).contains(&lengths.len()) {
        return Err(token_error(token, "treemap text-shadow requires x/y px offsets and optional px blur and color"));
    }
    let blur_radius = lengths.get(2).copied().unwrap_or(0.0);
    if blur_radius < 0.0 {
        return Err(token_error(token, "treemap text-shadow blur radius cannot be negative"));
    }
    Ok(diagram_ir::TreemapTextShadowLayer {
        offset_x: lengths[0],
        offset_y: lengths[1],
        blur_radius,
        color: match color {
            None => diagram_ir::TreemapTextShadowColor::CurrentColor,
            Some(color) if color.eq_ignore_ascii_case("currentcolor") =>
                diagram_ir::TreemapTextShadowColor::CurrentColor,
            Some(color) => diagram_ir::TreemapTextShadowColor::Color(color),
        },
    })
}

fn parse_treemap_text_decoration(
    token: &Token,
    source: &str,
    style: &mut diagram_ir::TreemapStyle,
) -> Result<(), ParseError> {
    let tokens = source.split_ascii_whitespace().collect::<Vec<_>>();
    if tokens.is_empty() {
        return Err(token_error(token, "unsupported treemap text-decoration"));
    }
    if tokens.iter().any(|value| value.eq_ignore_ascii_case("none")) {
        if tokens.len() != 1 {
            return Err(token_error(token, "treemap text-decoration none cannot be combined"));
        }
        style.text_decoration = Some(diagram_ir::TreemapTextDecoration::default());
        style.text_decoration_color = None;
        style.text_decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Solid);
        style.text_decoration_thickness = Some(diagram_ir::TreemapTextDecorationThickness::Auto);
        return Ok(());
    }

    let mut decoration = diagram_ir::TreemapTextDecoration::default();
    let mut saw_line = false;
    let mut decoration_style = None;
    let mut thickness = None;
    let mut color = None;
    for value in tokens {
        match value.to_ascii_lowercase().as_str() {
            "underline" => { decoration.underline = true; saw_line = true; }
            "overline" => { decoration.overline = true; saw_line = true; }
            "line-through" => { decoration.line_through = true; saw_line = true; }
            "solid" => decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Solid),
            "double" => decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Double),
            "dotted" => decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Dotted),
            "dashed" => decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Dashed),
            "wavy" => decoration_style = Some(diagram_ir::TreemapTextDecorationStyle::Wavy),
            "auto" | "from-font" => thickness = Some(parse_treemap_text_decoration_thickness(token, value)?),
            _ if value.ends_with("px") || value.ends_with('%') => {
                thickness = Some(parse_treemap_text_decoration_thickness(token, value)?);
            }
            _ if color.is_none() => color = Some(value.to_string()),
            _ => return Err(token_error(token, "unsupported treemap text-decoration")),
        }
    }
    if !saw_line {
        return Err(token_error(token, "unsupported treemap text-decoration: shorthand requires a line"));
    }
    style.text_decoration = Some(decoration);
    style.text_decoration_color = color.map(|value| {
        if value.eq_ignore_ascii_case("currentcolor") {
            diagram_ir::TreemapTextDecorationColor::CurrentColor
        } else {
            diagram_ir::TreemapTextDecorationColor::Color(value)
        }
    });
    style.text_decoration_style = Some(decoration_style.unwrap_or(diagram_ir::TreemapTextDecorationStyle::Solid));
    style.text_decoration_thickness = Some(thickness.unwrap_or(diagram_ir::TreemapTextDecorationThickness::Auto));
    Ok(())
}

fn parse_treemap_text_decoration_line(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapTextDecoration, ParseError> {
    let tokens = source.split_ascii_whitespace().collect::<Vec<_>>();
    if tokens.is_empty() {
        return Err(token_error(token, "unsupported treemap text-decoration-line"));
    }
    if tokens.iter().any(|value| value.eq_ignore_ascii_case("none")) {
        return if tokens.len() == 1 {
            Ok(diagram_ir::TreemapTextDecoration::default())
        } else {
            Err(token_error(token, "treemap text-decoration-line none cannot be combined"))
        };
    }
    let mut decoration = diagram_ir::TreemapTextDecoration::default();
    for value in tokens {
        match value.to_ascii_lowercase().as_str() {
            "underline" => decoration.underline = true,
            "overline" => decoration.overline = true,
            "line-through" => decoration.line_through = true,
            _ => return Err(token_error(token, "unsupported treemap text-decoration-line")),
        }
    }
    Ok(decoration)
}

fn parse_treemap_text_decoration_thickness(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapTextDecorationThickness, ParseError> {
    match source.to_ascii_lowercase().as_str() {
        "auto" => Ok(diagram_ir::TreemapTextDecorationThickness::Auto),
        "from-font" => Ok(diagram_ir::TreemapTextDecorationThickness::FromFont),
        _ => {
            let (number, factor) = if let Some(number) = source.strip_suffix('%') {
                (Some(number), Some(100.0))
            } else if let Some(number) = source.strip_suffix("em") {
                (Some(number), Some(1.0))
            } else {
                (source.strip_suffix("px"), None)
            };
            let value = number.and_then(|number| number.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .ok_or_else(|| token_error(token, "invalid treemap text-decoration-thickness"))?;
            Ok(if let Some(divisor) = factor {
                diagram_ir::TreemapTextDecorationThickness::Factor(value / divisor)
            } else {
                diagram_ir::TreemapTextDecorationThickness::Pixels(value)
            })
        }
    }
}

fn parse_treemap_text_underline_offset(
    token: &Token,
    source: &str,
) -> Result<diagram_ir::TreemapTextUnderlineOffset, ParseError> {
    if source.eq_ignore_ascii_case("auto") {
        return Ok(diagram_ir::TreemapTextUnderlineOffset::Auto);
    }
    let (number, factor) = if let Some(number) = source.strip_suffix('%') {
        (Some(number), Some(100.0))
    } else if let Some(number) = source.strip_suffix("em") {
        (Some(number), Some(1.0))
    } else {
        (source.strip_suffix("px"), None)
    };
    let value = number.and_then(|number| number.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .ok_or_else(|| token_error(token, "invalid treemap text-underline-offset"))?;
    Ok(if let Some(divisor) = factor {
        diagram_ir::TreemapTextUnderlineOffset::Factor(value / divisor)
    } else {
        diagram_ir::TreemapTextUnderlineOffset::Pixels(value)
    })
}

fn parse_treemap_line_height(token: &Token, source: &str) -> Result<diagram_ir::TreemapLineHeight, ParseError> {
    if source.eq_ignore_ascii_case("normal") {
        return Ok(diagram_ir::TreemapLineHeight::Factor(1.2));
    }
    let (number, pixels, divisor) = if let Some(value) = source.strip_suffix("px") {
        (value, true, 1.0)
    } else if let Some(value) = source.strip_suffix('%') {
        (value, false, 100.0)
    } else {
        (source, false, 1.0)
    };
    let value = number.trim().parse::<f64>().ok()
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| token_error(token, "treemap line-height must be normal or a positive number, percentage, or pixel length"))?
        / divisor;
    Ok(if pixels { diagram_ir::TreemapLineHeight::Pixels(value) } else { diagram_ir::TreemapLineHeight::Factor(value) })
}

fn parse_treemap_text_indent(
    token: &Token,
    source: &str,
) -> Result<(diagram_ir::TreemapTextIndent, bool, bool), ParseError> {
    let mut amount = None;
    let mut hanging = false;
    let mut each_line = false;
    for component in source.split_whitespace() {
        if component.eq_ignore_ascii_case("hanging") && !hanging {
            hanging = true;
        } else if component.eq_ignore_ascii_case("each-line") && !each_line {
            each_line = true;
        } else if amount.is_none() {
            amount = Some(component);
        } else {
            return Err(token_error(token, "invalid treemap text-indent"));
        }
    }
    let trimmed = amount.ok_or_else(|| token_error(token, "treemap text-indent requires a length"))?;
    if let Some(value) = trimmed.strip_suffix('%') {
        let indent = value.trim().parse::<f64>().ok().filter(|value| value.is_finite())
            .map(|value| diagram_ir::TreemapTextIndent::Factor(value / 100.0))
            .ok_or_else(|| token_error(token, "invalid treemap text-indent"))?;
        return Ok((indent, hanging, each_line));
    }
    let number = trimmed.strip_suffix("px").or_else(|| (trimmed == "0").then_some(trimmed))
        .ok_or_else(|| token_error(token, "treemap text-indent must use pixels or a percentage"))?;
    let value = number.trim().parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or_else(|| token_error(token, "invalid treemap text-indent"))?;
    Ok((diagram_ir::TreemapTextIndent::Pixels(value), hanging, each_line))
}

fn merge_treemap_node_style(target: &mut DiagramStyle, source: &DiagramStyle) {
    if source.fill.is_some() { target.fill.clone_from(&source.fill); }
    if source.stroke.is_some() { target.stroke.clone_from(&source.stroke); }
    if source.stroke_width.is_some() { target.stroke_width = source.stroke_width; }
    if source.stroke_dash.is_some() { target.stroke_dash.clone_from(&source.stroke_dash); }
    if source.text_color.is_some() { target.text_color.clone_from(&source.text_color); }
    if source.font_size.is_some() { target.font_size = source.font_size; }
    if source.font_weight.is_some() { target.font_weight = source.font_weight; }
    if source.font_italic.is_some() { target.font_italic = source.font_italic; }
    if source.font_family.is_some() { target.font_family.clone_from(&source.font_family); }
    if source.corner_radius.is_some() { target.corner_radius = source.corner_radius; }
}

// ── venn-beta parser ──────────────────────────────────────────────────────

/// Parse Mermaid 11.16.1 Venn declarations into dedicated set IR.
pub fn parse_venn(source: &str) -> Result<VennDiagram, ParseError> {
    let config = parse_venn_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_venn(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(VENN_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse venn.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;

    let mut diagram = VennDiagram { config, ..Default::default() };
    let mut known_sets = std::collections::HashSet::new();
    let mut current_sets: Option<Vec<String>> = None;
    let mut pending_styles = Vec::<(Vec<String>, VennStyle)>::new();
    for (line_index, line) in prepared.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("venn-beta") { continue; }
        if let Some(value) = strip_keyword_ci(trimmed, "title") {
            diagram.title = Some(unquote_mermaid_string(value.trim())); continue;
        }
        if let Some(value) = strip_keyword_ci(trimmed, "set") {
            let (id, label, size) = parse_venn_region(value, line_index + 1)?;
            let id = unquote_mermaid_string(&id);
            if !known_sets.insert(id.clone()) { return Err(venn_error(line_index + 1, format!("duplicate set identifier {id:?}"))); }
            current_sets = Some(vec![id.clone()]);
            diagram.regions.push(VennRegion { sets: vec![id], size: size.unwrap_or(10.0), label, style: VennStyle::default() });
            continue;
        }
        if let Some(value) = strip_keyword_ci(trimmed, "union") {
            let (raw_ids, label, size) = parse_venn_region(value, line_index + 1)?;
            let mut sets = split_venn_identifiers(&raw_ids, line_index + 1)?;
            if sets.len() < 2 { return Err(venn_error(line_index + 1, "union requires multiple identifiers")); }
            for set in &sets { if !known_sets.contains(set) { return Err(venn_error(line_index + 1, format!("unknown set identifier {set:?}"))); } }
            sets.sort(); sets.dedup(); current_sets = Some(sets.clone());
            diagram.regions.push(VennRegion { sets, size: size.unwrap_or(2.5), label, style: VennStyle::default() });
            continue;
        }
        if let Some(value) = strip_keyword_ci(trimmed, "text") {
            let (head, label, _) = parse_venn_region(value, line_index + 1)?;
            let (sets, id) = if head.contains(',') {
                let split = head.rfind(char::is_whitespace).ok_or_else(|| venn_error(line_index + 1, "explicit text requires target sets and an id"))?;
                (split_venn_identifiers(head[..split].trim(), line_index + 1)?, unquote_mermaid_string(head[split..].trim()))
            } else { (current_sets.clone().ok_or_else(|| venn_error(line_index + 1, "text requires set"))?, unquote_mermaid_string(head.trim())) };
            diagram.texts.push(VennText { sets, id, label, style: VennStyle::default() }); continue;
        }
        if let Some(value) = strip_keyword_ci(trimmed, "style") {
            let split = value.find(char::is_whitespace).ok_or_else(|| venn_error(line_index + 1, "style requires targets and properties"))?;
            pending_styles.push((split_venn_identifiers(value[..split].trim(), line_index + 1)?, parse_venn_style(value[split..].trim(), line_index + 1)?));
        }
    }
    for (mut targets, style) in pending_styles {
        targets.sort();
        if let Some(region) = diagram.regions.iter_mut().find(|region| region.sets == targets) {
            merge_venn_style(&mut region.style, style);
        } else if targets.len() == 1 {
            if let Some(text) = diagram.texts.iter_mut().find(|text| text.id == targets[0]) {
                merge_venn_style(&mut text.style, style);
            }
        }
    }
    if diagram.regions.iter().all(|region| region.sets.len() != 1) { return Err(venn_error(1, "venn requires at least one set")); }
    Ok(diagram)
}

fn parse_venn_config(source: &str) -> VennConfig {
    let defaults = VennConfig::default();
    let front_matter = mermaid_front_matter_section(source, &["config", "venn"]);
    let config = mermaid_directive_object(source, "venn").or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        }))
    };
    let positive = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback);
    let non_negative = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(fallback);
    let boolean = |name: &str, fallback: bool| value(name).and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(fallback);
    let theme_front = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme = mermaid_directive_object(source, "themeVariables").or(theme_front.as_deref()).unwrap_or("");
    let theme_value = |name: &str| quadrant_directive_value(theme, name).or_else(|| theme.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    }));
    let title_text_color = sanitize_railroad_color(
        theme_value("vennTitleTextColor").or_else(|| theme_value("titleColor")).as_deref(), &defaults.title_text_color);
    let set_text_color = sanitize_railroad_color(
        theme_value("vennSetTextColor").or_else(|| theme_value("textColor")).as_deref(), &defaults.set_text_color);
    let font_family = sanitize_railroad_font_family(theme_value("fontFamily").as_deref(), &defaults.font_family);
    let theme_colors = defaults.theme_colors.iter().enumerate().map(|(index, fallback)| {
        sanitize_railroad_color(theme_value(&format!("venn{}", index + 1)).as_deref(), fallback)
    }).collect();
    VennConfig { width: positive("width", defaults.width), height: positive("height", defaults.height),
        padding: non_negative("padding", defaults.padding), use_max_width: boolean("useMaxWidth", defaults.use_max_width),
        use_debug_layout: boolean("useDebugLayout", defaults.use_debug_layout), font_family, title_text_color, set_text_color,
        theme_colors }
}

fn strip_keyword_ci<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let (head, tail) = line.split_at(keyword.len().min(line.len()));
    (head.eq_ignore_ascii_case(keyword) && tail.starts_with(char::is_whitespace)).then(|| tail.trim_start())
}

fn parse_venn_region(raw: &str, line: usize) -> Result<(String, Option<String>, Option<f64>), ParseError> {
    let mut quote = false; let mut bracket = None;
    for (index, ch) in raw.char_indices() {
        if ch == '"' { quote = !quote; }
        if ch == '[' && !quote { bracket = Some(index); break; }
    }
    let (head, label, tail) = if let Some(open) = bracket {
        let close = raw[open + 1..].find(']').map(|offset| open + 1 + offset).ok_or_else(|| venn_error(line, "unterminated Venn label"))?;
        (raw[..open].trim(), Some(unquote_mermaid_string(raw[open + 1..close].trim())), raw[close + 1..].trim())
    } else if let Some(colon) = raw.rfind(':').filter(|index| !raw[*index + 1..].trim().is_empty()) {
        (raw[..colon].trim(), None, raw[colon..].trim())
    } else { (raw.trim(), None, "") };
    if head.is_empty() { return Err(venn_error(line, "missing Venn identifier")); }
    let size = tail.strip_prefix(':').map(str::trim).filter(|value| !value.is_empty()).map(str::parse::<f64>).transpose().map_err(|_| venn_error(line, "invalid Venn size"))?;
    if size.is_some_and(|value| !value.is_finite() || value < 0.0) { return Err(venn_error(line, "Venn sizes must be finite and non-negative")); }
    Ok((head.to_string(), label, size))
}

fn split_venn_identifiers(raw: &str, line: usize) -> Result<Vec<String>, ParseError> {
    let mut values = Vec::new(); let mut start = 0; let mut quote = false;
    for (index, ch) in raw.char_indices() {
        if ch == '"' { quote = !quote; }
        if ch == ',' && !quote {
            values.push(unquote_mermaid_string(raw[start..index].trim()));
            start = index + 1;
        }
    }
    values.push(unquote_mermaid_string(raw[start..].trim()));
    if quote || values.iter().any(String::is_empty) { return Err(venn_error(line, "invalid Venn identifier list")); }
    Ok(values)
}

fn parse_venn_style(raw: &str, line: usize) -> Result<VennStyle, ParseError> {
    let mut style = VennStyle::default();
    for property in split_venn_style_properties(raw) {
        let (name, value) = property.split_once(':').ok_or_else(|| venn_error(line, "invalid Venn style property"))?;
        let value = value.trim().trim_matches('"').to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "fill" => style.fill = Some(parse_venn_style_color(&value, line, "fill")?),
            "stroke" => style.stroke = Some(parse_venn_style_color(&value, line, "stroke")?),
            "color" => style.text_color = Some(parse_venn_style_color(&value, line, "color")?),
            "stroke-width" => style.stroke_width = Some(parse_venn_style_number(
                value.trim_end_matches("px"), line, "stroke-width", |number| number >= 0.0)?),
            "fill-opacity" => style.fill_opacity = Some(parse_venn_style_number(
                &value, line, "fill-opacity", |number| (0.0..=1.0).contains(&number))?),
            _ => {}
        }
    }
    Ok(style)
}

fn parse_venn_style_color(value: &str, line: usize, property: &str) -> Result<String, ParseError> {
    let sanitized = sanitize_railroad_color(Some(value), "");
    if sanitized.is_empty() {
        Err(venn_error(line, format!("invalid Venn {property} color")))
    } else {
        Ok(sanitized)
    }
}

fn parse_venn_style_number(
    value: &str, line: usize, property: &str, valid: impl FnOnce(f64) -> bool,
) -> Result<f64, ParseError> {
    let number = value.parse::<f64>().map_err(|_| venn_error(line, format!("invalid Venn {property}")))?;
    if number.is_finite() && valid(number) {
        Ok(number)
    } else {
        Err(venn_error(line, format!("invalid Venn {property}")))
    }
}

fn merge_venn_style(base: &mut VennStyle, overlay: VennStyle) {
    if overlay.fill.is_some() { base.fill = overlay.fill; }
    if overlay.stroke.is_some() { base.stroke = overlay.stroke; }
    if overlay.stroke_width.is_some() { base.stroke_width = overlay.stroke_width; }
    if overlay.text_color.is_some() { base.text_color = overlay.text_color; }
    if overlay.fill_opacity.is_some() { base.fill_opacity = overlay.fill_opacity; }
}

fn split_venn_style_properties(raw: &str) -> Vec<&str> {
    let mut properties = Vec::new(); let mut start = 0; let mut depth = 0;
    for (index, ch) in raw.char_indices() {
        match ch { '(' => depth += 1, ')' => depth = (depth - 1).max(0), ',' if depth == 0 => {
            properties.push(raw[start..index].trim()); start = index + 1;
        }, _ => {} }
    }
    properties.push(raw[start..].trim()); properties
}

fn venn_error(line: usize, message: impl Into<String>) -> ParseError { ParseError { message: message.into(), line, col: 1 } }

// ── ishikawa parser ───────────────────────────────────────────────────────

/// Parse Mermaid 11.16.1 indentation-based Ishikawa diagrams into causal IR.
pub fn parse_ishikawa(source: &str) -> Result<IshikawaDiagram, ParseError> {
    let config = parse_ishikawa_config(source);
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_ishikawa(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(ISHIKAWA_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse ishikawa.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;

    let mut saw_header = false;
    let lines: Vec<_> = prepared.lines().enumerate().filter_map(|(index, line)| {
        let text = line.trim();
        if text.is_empty() {
            None
        } else if !saw_header {
            saw_header = true;
            let header_length = if text.get(..13).is_some_and(|head| head.eq_ignore_ascii_case("ishikawa-beta")) {
                13
            } else {
                8
            };
            let effect = text[header_length..].trim_start();
            (!effect.is_empty()).then(|| (index + 1, 0, effect.to_string()))
        } else {
            Some((index + 1, indentation_width(line), text.to_string()))
        }
    }).collect();
    let Some((_, _, effect)) = lines.first() else { return Err(ParseError { message: "ishikawa requires an effect".into(), line: 1, col: 1 }); };
    let mut causes = Vec::new();
    let mut stack = Vec::<(usize, String)>::new();
    let mut base_level = None;
    for (line, indentation, label) in lines.iter().skip(1) {
        let base_level = *base_level.get_or_insert(*indentation);
        let level = indentation.saturating_sub(base_level) + 1;
        while stack.last().is_some_and(|(stack_level, _)| *stack_level >= level) { stack.pop(); }
        let parent_id = stack.last().map(|(_, id)| id.clone());
        let id = format!("cause-{}", causes.len() + 1);
        let depth = parent_id.as_ref().and_then(|parent| causes.iter().find(|cause: &&IshikawaCause| &cause.id == parent)).map_or(1, |cause| cause.depth + 1);
        if label.is_empty() { return Err(ParseError { message: "empty Ishikawa cause".into(), line: *line, col: 1 }); }
        causes.push(IshikawaCause { id: id.clone(), label: label.clone(), parent_id, depth });
        stack.push((level, id));
    }
    Ok(IshikawaDiagram { effect: effect.clone(), causes, config })
}

fn parse_ishikawa_config(source: &str) -> IshikawaConfig {
    let defaults = IshikawaConfig::default();
    let root_front_matter = mermaid_front_matter_section(source, &["config"]);
    let front_matter = mermaid_front_matter_section(source, &["config", "ishikawa"]);
    let config = mermaid_directive_object(source, "ishikawa")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |name: &str| quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    }));
    let diagram_padding = value("diagramPadding").and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(defaults.diagram_padding);
    let use_max_width = value("useMaxWidth").and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(defaults.use_max_width);
    let root_value = |name: &str| quadrant_directive_value(source, name).or_else(|| root_front_matter.as_deref().and_then(|config| config.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    })));
    let font_size = root_value("fontSize").and_then(parse_mermaid_font_size)
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(defaults.font_size);
    let look = match root_value("look").as_deref() {
        Some(value) if value.eq_ignore_ascii_case("handdrawn") => IshikawaLook::HandDrawn,
        _ => IshikawaLook::Classic,
    };
    let hand_drawn_seed = root_value("handDrawnSeed").and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(defaults.hand_drawn_seed);
    let theme_front = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme = mermaid_directive_object(source, "themeVariables").or(theme_front.as_deref()).unwrap_or("");
    let theme_value = |name: &str| quadrant_directive_value(theme, name).or_else(|| theme.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    }));
    IshikawaConfig { diagram_padding, use_max_width, font_size, look, hand_drawn_seed,
        font_family: sanitize_railroad_font_family(theme_value("fontFamily").as_deref(), &defaults.font_family),
        line_color: sanitize_railroad_color(theme_value("lineColor").as_deref(), &defaults.line_color),
        fill_color: sanitize_railroad_color(theme_value("mainBkg").as_deref(), &defaults.fill_color),
        text_color: sanitize_railroad_color(theme_value("textColor").as_deref(), &defaults.text_color) }
}

fn indentation_width(line: &str) -> usize {
    line.chars().take_while(|character| character.is_whitespace()).map(|character| if character == '\t' { 4 } else { 1 }).sum()
}

// ── wardley parser ───────────────────────────────────────────────────────

/// Parse the coordinate-based core of Mermaid 11.16.1 Wardley maps.
pub fn parse_wardley(source: &str) -> Result<WardleyDiagram, ParseError> {
    let config = parse_wardley_config(source);
    let (prepared, multiline_descriptions) = prepare_wardley_source(source)?;
    let tokens = try_tokenize_mermaid_wardley(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(WARDLEY_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse wardley.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;
    let mut diagram = WardleyDiagram { title: None, accessibility_title: None, accessibility_description: None, config,
        stages: vec!["Genesis".into(), "Custom Built".into(), "Product".into(), "Commodity".into()],
        stage_boundaries: Vec::new(),
        nodes: Vec::new(), links: Vec::new(), evolves: Vec::new(), notes: Vec::new(), annotations_box: None, annotations: Vec::new(), forces: Vec::new(), pipelines: Vec::new() };
    let mut active_pipeline: Option<usize> = None;
    for (index, raw) in prepared.lines().enumerate() {
        let line_number = index + 1;
        let line = raw.split("%%").next().unwrap_or("").trim();
        if line.is_empty() || line.eq_ignore_ascii_case("wardley-beta") { continue; }
        if let Some(pipeline_index) = active_pipeline {
            if line == "}" {
                if diagram.pipelines[pipeline_index].component_ids.is_empty() {
                    return Err(wardley_error(line_number, "Wardley pipeline requires at least one component"));
                }
                active_pipeline = None; continue;
            }
            let Some(value) = line.strip_prefix("component ") else {
                return Err(wardley_error(line_number, "Wardley pipeline bodies only accept components"));
            };
            let parent_id = diagram.pipelines[pipeline_index].parent_id.clone();
            let parent_visibility = diagram.nodes.iter().find(|node| node.id == parent_id)
                .map(|node| node.visibility).ok_or_else(|| wardley_error(line_number, "unknown Wardley pipeline parent"))?;
            let node = parse_wardley_pipeline_component(value, parent_visibility, line_number, diagram.nodes.len())?;
            diagram.pipelines[pipeline_index].component_ids.push(node.id.clone()); diagram.nodes.push(node); continue;
        }
        if line == "}" { return Err(wardley_error(line_number, "unexpected Wardley pipeline terminator")); }
        if let Some(value) = line.strip_prefix("title ") { diagram.title = Some(value.trim().to_string()); continue; }
        if let Some((_, value)) = line.split_once(':').filter(|(keyword, _)| keyword.trim() == "accTitle") {
            diagram.accessibility_title = Some(value.trim().to_string()); continue;
        }
        if let Some((_, value)) = line.split_once(':').filter(|(keyword, _)| keyword.trim() == "accDescr") {
            let value = value.trim();
            diagram.accessibility_description = value.strip_prefix("__WARDLEY_MULTILINE_")
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| multiline_descriptions.get(index).cloned())
                .or_else(|| Some(value.to_string()));
            continue;
        }
        if let Some(value) = line.strip_prefix("size ") {
            let (width, height) = parse_wardley_coordinates(value, line_number)?;
            if width <= 0.0 || height <= 0.0 { return Err(wardley_error(line_number, "size must be positive")); }
            diagram.config.width = width; diagram.config.height = height; continue;
        }
        if let Some(value) = line.strip_prefix("evolution ") {
            let parsed: Result<Vec<_>, _> = value.split("->").map(|stage| parse_wardley_stage(stage, line_number)).collect();
            let parsed = parsed?;
            if parsed.len() < 2 || parsed.iter().any(|(label, _)| label.is_empty()) {
                return Err(wardley_error(line_number, "evolution requires at least two stages"));
            }
            diagram.stage_boundaries = parsed.iter().filter_map(|(_, boundary)| *boundary).collect();
            diagram.stages = parsed.into_iter().map(|(label, _)| label).collect(); continue;
        }
        if let Some(value) = line.strip_prefix("anchor ") {
            diagram.nodes.push(parse_wardley_node(value, true, line_number, diagram.nodes.len())?); continue;
        }
        if let Some(value) = line.strip_prefix("component ") {
            diagram.nodes.push(parse_wardley_node(value, false, line_number, diagram.nodes.len())?); continue;
        }
        if let Some(value) = line.strip_prefix("pipeline ") {
            let Some(parent) = value.strip_suffix('{') else { return Err(wardley_error(line_number, "Wardley pipeline requires an opening brace")); };
            let parent = wardley_name(parent);
            let Some(parent_node) = diagram.nodes.iter_mut().find(|node| node.label == parent) else {
                return Err(wardley_error(line_number, format!("Wardley pipeline {parent} must reference an existing component")));
            };
            parent_node.pipeline_parent = true;
            diagram.pipelines.push(WardleyPipeline { parent_id: parent_node.id.clone(), component_ids: Vec::new() });
            active_pipeline = Some(diagram.pipelines.len() - 1); continue;
        }
        if let Some(value) = line.strip_prefix("evolve ") {
            let Some((name, target)) = value.rsplit_once(char::is_whitespace) else { return Err(wardley_error(line_number, "invalid evolve statement")); };
            let target = target.parse::<f64>().map_err(|_| wardley_error(line_number, "invalid evolve target"))?;
            if !(0.0..=1.0).contains(&target) { return Err(wardley_error(line_number, "evolve target must be between 0 and 1")); }
            diagram.evolves.push(WardleyEvolution { component: wardley_name(name), target }); continue;
        }
        if let Some(value) = line.strip_prefix("note ") {
            let Some(open) = value.rfind('[') else { return Err(wardley_error(line_number, "Wardley note requires coordinates")); };
            let authored_text = value[..open].trim();
            if authored_text.len() < 2 || !matches!((authored_text.chars().next(), authored_text.chars().last()),
                (Some('"'), Some('"')) | (Some('\''), Some('\''))) {
                return Err(wardley_error(line_number, "Wardley note text must be quoted"));
            }
            let (visibility, evolution) = parse_wardley_coordinates(&value[open..], line_number)?;
            if !(0.0..=1.0).contains(&visibility) || !(0.0..=1.0).contains(&evolution) {
                return Err(wardley_error(line_number, "Wardley note coordinates must be between 0 and 1"));
            }
            diagram.notes.push(WardleyNote { text: wardley_name(authored_text), visibility, evolution }); continue;
        }
        if let Some(value) = line.strip_prefix("accelerator ") {
            diagram.forces.push(parse_wardley_force(value, WardleyForceKind::Accelerator, line_number)?); continue;
        }
        if let Some(value) = line.strip_prefix("deaccelerator ") {
            diagram.forces.push(parse_wardley_force(value, WardleyForceKind::Deaccelerator, line_number)?); continue;
        }
        if let Some(value) = line.strip_prefix("annotations ") {
            let (visibility, evolution) = parse_wardley_coordinates(value, line_number)?;
            if !(0.0..=1.0).contains(&visibility) || !(0.0..=1.0).contains(&evolution) {
                return Err(wardley_error(line_number, "Wardley annotations box coordinates must be between 0 and 1"));
            }
            diagram.annotations_box = Some((visibility, evolution)); continue;
        }
        if let Some(value) = line.strip_prefix("annotation ") {
            let Some((number, remainder)) = value.split_once(',') else { return Err(wardley_error(line_number, "invalid Wardley annotation")); };
            let number = number.trim().parse::<usize>().map_err(|_| wardley_error(line_number, "invalid Wardley annotation number"))?;
            let Some(close) = remainder.find(']') else { return Err(wardley_error(line_number, "Wardley annotation requires coordinates")); };
            let (visibility, evolution) = parse_wardley_coordinates(&remainder[..=close], line_number)?;
            let authored_text = remainder[close + 1..].trim();
            if authored_text.len() < 2 || !matches!((authored_text.chars().next(), authored_text.chars().last()),
                (Some('"'), Some('"')) | (Some('\''), Some('\''))) {
                return Err(wardley_error(line_number, "Wardley annotation text must be quoted"));
            }
            if !(0.0..=1.0).contains(&visibility) || !(0.0..=1.0).contains(&evolution) {
                return Err(wardley_error(line_number, "Wardley annotation coordinates must be between 0 and 1"));
            }
            if let Some(annotation) = diagram.annotations.iter_mut().find(|annotation| annotation.number == number) {
                annotation.coordinates.push((visibility, evolution));
                if annotation.text.is_empty() { annotation.text = wardley_name(authored_text); }
            } else {
                diagram.annotations.push(WardleyAnnotation { number, text: wardley_name(authored_text),
                    coordinates: vec![(visibility, evolution)] });
            }
            continue;
        }
        if let Some(link) = parse_wardley_link(line, line_number)? { diagram.links.push(link); continue; }
        return Err(wardley_error(line_number, format!("unsupported Wardley statement: {line}")));
    }
    let names: HashSet<_> = diagram.nodes.iter().map(|node| node.label.as_str()).collect();
    if let Some(link) = diagram.links.iter().find(|link| !names.contains(link.source.as_str()) || !names.contains(link.target.as_str())) {
        return Err(wardley_error(1, format!("unknown Wardley link endpoint in {} -> {}", link.source, link.target)));
    }
    if let Some(evolve) = diagram.evolves.iter().find(|evolve| !names.contains(evolve.component.as_str())) {
        return Err(wardley_error(1, format!("unknown evolved component {}", evolve.component)));
    }
    if active_pipeline.is_some() { return Err(wardley_error(prepared.lines().count(), "unterminated Wardley pipeline")); }
    Ok(diagram)
}

fn prepare_wardley_source(source: &str) -> Result<(String, Vec<String>), ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let lines: Vec<_> = prepared.lines().collect(); let mut output = Vec::with_capacity(lines.len());
    let mut multiline_descriptions = Vec::new(); let mut index = 0usize;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        let Some(after_keyword) = trimmed.strip_prefix("accDescr") else {
            output.push(lines[index].to_string()); index += 1; continue;
        };
        let Some(mut remainder) = after_keyword.trim_start().strip_prefix('{') else {
            output.push(lines[index].to_string()); index += 1; continue;
        };
        let start_line = index + 1; let mut description = Vec::new();
        loop {
            if let Some((content, trailing)) = remainder.split_once('}') {
                if !trailing.trim().is_empty() {
                    return Err(wardley_error(index + 1, "unexpected content after Wardley accessibility description"));
                }
                description.push(content.trim()); break;
            }
            description.push(remainder.trim()); index += 1;
            if index == lines.len() { return Err(wardley_error(start_line, "unterminated Wardley accessibility description")); }
            remainder = lines[index];
        }
        while description.first().is_some_and(|line| line.is_empty()) { description.remove(0); }
        while description.last().is_some_and(|line| line.is_empty()) { description.pop(); }
        let description_index = multiline_descriptions.len(); multiline_descriptions.push(description.join("\n"));
        output.push(format!("accDescr: __WARDLEY_MULTILINE_{description_index}")); index += 1;
    }
    Ok((output.join("\n"), multiline_descriptions))
}

fn parse_wardley_link(value: &str, line: usize) -> Result<Option<WardleyLink>, ParseError> {
    let Some(operator) = wardley_link_operator(value) else { return Ok(None); };
    let source = wardley_name(&value[..operator.start]);
    let (target, annotation) = split_wardley_link_annotation(&value[operator.end..]);
    if annotation.is_some_and(|label| label.trim().is_empty()) {
        return Err(wardley_error(line, "Wardley link annotations cannot be empty"));
    }
    let (target, target_flow) = wardley_link_target_port(target);
    let target = wardley_name(target);
    if source.is_empty() || target.is_empty() {
        return Err(wardley_error(line, "Wardley links require source and target components"));
    }
    let annotation = annotation.map(str::trim).filter(|label| !label.is_empty()).map(str::to_string);
    Ok(Some(WardleyLink { source, target, dashed: operator.dashed,
        label: operator.label.or(annotation), flow: operator.flow.or(target_flow) }))
}

struct WardleyLinkOperator {
    start: usize, end: usize, dashed: bool, flow: Option<WardleyLinkFlow>, label: Option<String>,
}

fn wardley_link_operator(value: &str) -> Option<WardleyLinkOperator> {
    let bytes = value.as_bytes(); let mut index = 0; let mut quote = None;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            if byte == active { quote = None; }
            index += 1; continue;
        }
        if matches!(byte, b'\'' | b'"') { quote = Some(byte); index += 1; continue; }
        if byte == b'+' && bytes.get(index + 1) == Some(&b'\'') {
            let label_start = index + 2;
            let label_end = value[label_start..].find('\'').map(|offset| label_start + offset)?;
            let suffix_start = label_end + 1;
            let (suffix_length, flow) = if value[suffix_start..].starts_with("<>") {
                (2, WardleyLinkFlow::Bidirectional)
            } else if value[suffix_start..].starts_with('<') {
                (1, WardleyLinkFlow::Backward)
            } else if value[suffix_start..].starts_with('>') {
                (1, WardleyLinkFlow::Forward)
            } else { return None; };
            return Some(WardleyLinkOperator { start: index, end: suffix_start + suffix_length,
                dashed: false, flow: Some(flow), label: Some(value[label_start..label_end].to_string()) });
        }
        for (operator, dashed, flow) in [
            ("-.->", true, None), ("-->", false, None), ("->", false, None),
            ("+<>", false, Some(WardleyLinkFlow::Bidirectional)),
            ("+>", false, Some(WardleyLinkFlow::Forward)),
            ("+<", false, Some(WardleyLinkFlow::Backward)),
        ] {
            if value[index..].starts_with(operator) {
                return Some(WardleyLinkOperator { start: index, end: index + operator.len(), dashed, flow, label: None });
            }
        }
        index += 1;
    }
    None
}

fn split_wardley_link_annotation(value: &str) -> (&str, Option<&str>) {
    let mut quote = None;
    for (index, byte) in value.bytes().enumerate() {
        if let Some(active) = quote {
            if byte == active { quote = None; }
        } else if matches!(byte, b'\'' | b'"') {
            quote = Some(byte);
        } else if byte == b';' {
            return (&value[..index], Some(&value[index + 1..]));
        }
    }
    (value, None)
}

fn wardley_link_target_port(value: &str) -> (&str, Option<WardleyLinkFlow>) {
    let value = value.trim_end();
    for (port, flow) in [("+<>", WardleyLinkFlow::Bidirectional),
        ("+>", WardleyLinkFlow::Forward), ("+<", WardleyLinkFlow::Backward)] {
        if let Some(target) = value.strip_suffix(port) { return (target.trim_end(), Some(flow)); }
    }
    (value, None)
}

fn parse_wardley_config(source: &str) -> WardleyConfig {
    let defaults = WardleyConfig::default();
    let front_matter = mermaid_front_matter_section(source, &["config", "wardley-beta"]);
    let config = mermaid_directive_object(source, "wardley-beta").or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    }));
    let positive = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback);
    let non_negative = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(fallback);
    let boolean = |name: &str, fallback: bool| value(name).and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(fallback);
    WardleyConfig { width: positive("width", defaults.width), height: positive("height", defaults.height),
        padding: non_negative("padding", defaults.padding), node_radius: positive("nodeRadius", defaults.node_radius),
        node_label_offset: non_negative("nodeLabelOffset", defaults.node_label_offset),
        axis_font_size: positive("axisFontSize", defaults.axis_font_size),
        label_font_size: positive("labelFontSize", defaults.label_font_size),
        show_grid: boolean("showGrid", defaults.show_grid), use_max_width: boolean("useMaxWidth", defaults.use_max_width),
        theme: parse_wardley_theme(source) }
}

fn parse_wardley_theme(source: &str) -> WardleyTheme {
    let defaults = WardleyTheme::default();
    let root_front = mermaid_front_matter_section(source, &["config", "themeVariables"]);
    let root = mermaid_directive_object(source, "themeVariables").or(root_front.as_deref()).unwrap_or("");
    let nested_front = mermaid_front_matter_section(source, &["config", "themeVariables", "wardley"]);
    let nested = mermaid_directive_object(root, "wardley").or(nested_front.as_deref()).unwrap_or("");
    let value = |section: &str, name: &str| quadrant_directive_value(section, name).or_else(|| section.lines().find_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
    }));
    let color = |name: &str, fallback: &str| sanitize_railroad_color(value(nested, name).as_deref(), fallback);
    let background = sanitize_railroad_color(value(root, "background").as_deref(), &defaults.background_color);
    let primary_text = sanitize_railroad_color(value(root, "primaryTextColor").as_deref(), &defaults.axis_text_color);
    WardleyTheme { background_color: color("backgroundColor", &background), axis_color: color("axisColor", &defaults.axis_color),
        axis_text_color: color("axisTextColor", &primary_text), grid_color: color("gridColor", &defaults.grid_color),
        component_fill: color("componentFill", &defaults.component_fill),
        component_stroke: color("componentStroke", &defaults.component_stroke),
        component_label_color: color("componentLabelColor", &primary_text),
        link_stroke: color("linkStroke", &defaults.link_stroke),
        evolution_stroke: color("evolutionStroke", &defaults.evolution_stroke),
        annotation_stroke: color("annotationStroke", &defaults.annotation_stroke),
        annotation_text_color: color("annotationTextColor", &primary_text),
        annotation_fill: color("annotationFill", &background) }
}

fn parse_wardley_node(value: &str, anchor: bool, line: usize, index: usize) -> Result<WardleyNode, ParseError> {
    let Some(open) = value.find('[') else { return Err(wardley_error(line, "Wardley node requires coordinates")); };
    let Some(relative_close) = value[open..].find(']') else { return Err(wardley_error(line, "Wardley node requires coordinates")); };
    let close = open + relative_close;
    let label = wardley_name(&value[..open]);
    let (visibility, evolution) = parse_wardley_coordinates(&value[open..=close], line)?;
    if label.is_empty() || !(0.0..=1.0).contains(&visibility) || !(0.0..=1.0).contains(&evolution) {
        return Err(wardley_error(line, "Wardley node names must be non-empty and coordinates between 0 and 1"));
    }
    let suffix = parse_wardley_component_suffix(value[close + 1..].trim(), anchor, line)?;
    Ok(WardleyNode { id: format!("wardley-{}", index + 1), label, visibility, evolution, anchor, pipeline_parent: false,
        label_offset_x: suffix.label_offset_x, label_offset_y: suffix.label_offset_y,
        source_strategy: suffix.source_strategy, inertia: suffix.inertia })
}

fn parse_wardley_stage(value: &str, line: usize) -> Result<(String, Option<f64>), ParseError> {
    let (name, boundary_and_second) = value.trim().split_once('@').map_or((value.trim(), None), |(name, rest)| (name.trim(), Some(rest.trim())));
    let (boundary, second) = if let Some(rest) = boundary_and_second {
        let (boundary, second) = rest.split_once('/').map_or((rest, None), |(boundary, second)| (boundary.trim(), Some(second.trim())));
        let boundary = boundary.parse::<f64>().map_err(|_| wardley_error(line, "invalid Wardley stage boundary"))?;
        if !(0.0..=1.0).contains(&boundary) { return Err(wardley_error(line, "Wardley stage boundaries must be between 0 and 1")); }
        (Some(boundary), second)
    } else {
        let (first, second) = name.split_once('/').map_or((name, None), |(first, second)| (first.trim(), Some(second.trim())));
        return Ok((wardley_stage_label(first, second), None));
    };
    Ok((wardley_stage_label(name, second), boundary))
}

fn wardley_stage_label(first: &str, second: Option<&str>) -> String {
    let first = wardley_name(first);
    second.map_or(first.clone(), |second| format!("{first} / {}", wardley_name(second)))
}

fn parse_wardley_pipeline_component(value: &str, visibility: f64, line: usize, index: usize) -> Result<WardleyNode, ParseError> {
    let Some(open) = value.find('[') else { return Err(wardley_error(line, "Wardley pipeline component requires evolution")); };
    let Some(relative_close) = value[open..].find(']') else { return Err(wardley_error(line, "Wardley pipeline component requires evolution")); };
    let close = open + relative_close;
    let label = wardley_name(&value[..open]);
    let evolution = value[open..=close].trim().strip_prefix('[').and_then(|value| value.strip_suffix(']'))
        .ok_or_else(|| wardley_error(line, "invalid Wardley pipeline evolution"))?.trim().parse::<f64>()
        .map_err(|_| wardley_error(line, "invalid Wardley pipeline evolution"))?;
    if label.is_empty() || !(0.0..=1.0).contains(&evolution) {
        return Err(wardley_error(line, "Wardley pipeline component names must be non-empty and evolution between 0 and 1"));
    }
    let suffix = parse_wardley_component_suffix(value[close + 1..].trim(), false, line)?;
    if suffix.source_strategy.is_some() || suffix.inertia { return Err(wardley_error(line, "Wardley pipeline children only accept label offsets")); }
    Ok(WardleyNode { id: format!("wardley-{}", index + 1), label, visibility, evolution, anchor: false, pipeline_parent: false,
        label_offset_x: suffix.label_offset_x, label_offset_y: suffix.label_offset_y, source_strategy: None, inertia: false })
}

struct WardleyComponentSuffix { label_offset_x: Option<f64>, label_offset_y: Option<f64>,
    source_strategy: Option<WardleySourceStrategy>, inertia: bool }

fn parse_wardley_component_suffix(value: &str, anchor: bool, line: usize) -> Result<WardleyComponentSuffix, ParseError> {
    if value.is_empty() { return Ok(WardleyComponentSuffix { label_offset_x: None, label_offset_y: None,
        source_strategy: None, inertia: false }); }
    if anchor { return Err(wardley_error(line, "Wardley anchors do not accept component suffixes")); }
    let mut remainder = value; let mut offsets = (None, None); let mut strategy = None; let mut inertia = false;
    if let Some(after_label) = remainder.strip_prefix("label ") {
        let Some(close) = after_label.find(']') else { return Err(wardley_error(line, "invalid Wardley label offsets")); };
        let (x, y) = parse_wardley_coordinates(&after_label[..=close], line)?;
        if x.fract() != 0.0 || y.fract() != 0.0 { return Err(wardley_error(line, "Wardley label offsets must be integers")); }
        offsets = (Some(x), Some(y)); remainder = after_label[close + 1..].trim();
    }
    while !remainder.is_empty() {
        let (decorator, rest) = if let Some(parenthesized) = remainder.strip_prefix('(') {
            let Some(close) = parenthesized.find(')') else { return Err(wardley_error(line, "invalid Wardley decorator")); };
            (&parenthesized[..close], parenthesized[close + 1..].trim())
        } else if let Some(rest) = remainder.strip_prefix("inertia") { ("inertia", rest.trim()) }
        else { return Err(wardley_error(line, "unsupported Wardley component suffix")); };
        match decorator {
            "inertia" if !inertia => inertia = true,
            "build" if strategy.is_none() => strategy = Some(WardleySourceStrategy::Build),
            "buy" if strategy.is_none() => strategy = Some(WardleySourceStrategy::Buy),
            "outsource" if strategy.is_none() => strategy = Some(WardleySourceStrategy::Outsource),
            "market" if strategy.is_none() => strategy = Some(WardleySourceStrategy::Market),
            _ => return Err(wardley_error(line, format!("invalid or duplicate Wardley decorator {decorator}"))),
        }
        remainder = rest;
    }
    Ok(WardleyComponentSuffix { label_offset_x: offsets.0, label_offset_y: offsets.1,
        source_strategy: strategy, inertia })
}

fn parse_wardley_force(value: &str, kind: WardleyForceKind, line: usize) -> Result<WardleyForce, ParseError> {
    let Some(open) = value.rfind('[') else { return Err(wardley_error(line, "Wardley force requires coordinates")); };
    let label = wardley_name(&value[..open]);
    let (visibility, evolution) = parse_wardley_coordinates(&value[open..], line)?;
    if label.is_empty() || !(0.0..=1.0).contains(&visibility) || !(0.0..=1.0).contains(&evolution) {
        return Err(wardley_error(line, "Wardley force names must be non-empty and coordinates between 0 and 1"));
    }
    Ok(WardleyForce { label, visibility, evolution, kind })
}

fn parse_wardley_coordinates(value: &str, line: usize) -> Result<(f64, f64), ParseError> {
    let value = value.trim();
    let Some(inner) = value.strip_prefix('[').and_then(|value| value.strip_suffix(']')) else {
        return Err(wardley_error(line, "invalid Wardley coordinates"));
    };
    let Some((first, second)) = inner.split_once(',') else { return Err(wardley_error(line, "coordinates require two values")); };
    let first = first.trim().parse().map_err(|_| wardley_error(line, "invalid coordinate"))?;
    let second = second.trim().parse().map_err(|_| wardley_error(line, "invalid coordinate"))?;
    Ok((first, second))
}

fn wardley_name(value: &str) -> String { value.trim().trim_matches('"').trim().to_string() }
fn wardley_error(line: usize, message: impl Into<String>) -> ParseError { ParseError { message: message.into(), line, col: 1 } }

// ── cynefin parser ───────────────────────────────────────────────────────

/// Parse Mermaid 11.16.1 Cynefin domains, items, and cross-domain transitions.
pub fn parse_cynefin(source: &str) -> Result<CynefinDiagram, ParseError> {
    let config = parse_cynefin_config(source);
    let (prepared, multiline_descriptions) = prepare_cynefin_source(source)?;
    let tokens = try_tokenize_mermaid_cynefin(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(CYNEFIN_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse cynefin.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;
    let mut diagram = CynefinDiagram { title: None, accessibility_title: None, accessibility_description: None, config, domains: Vec::new(), transitions: Vec::new() };
    let mut current_domain: Option<usize> = None;
    for (index, raw) in prepared.lines().enumerate() {
        let line_number = index + 1; let line = raw.trim();
        if line.is_empty() || matches!(line.to_ascii_lowercase().as_str(), "cynefin-beta" | "cynefin-beta:") { continue; }
        if let Some(title) = line.strip_prefix("title").filter(|rest| rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
            diagram.title = Some(title.trim().to_string()); current_domain = None; continue;
        }
        if let Some((_, value)) = line.split_once(':').filter(|(keyword, _)| keyword.trim() == "accTitle") {
            diagram.accessibility_title = Some(value.trim().to_string()); current_domain = None; continue;
        }
        if let Some((_, value)) = line.split_once(':').filter(|(keyword, _)| keyword.trim() == "accDescr") {
            let value = value.trim();
            diagram.accessibility_description = value.strip_prefix("__CYNEFIN_MULTILINE_")
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| multiline_descriptions.get(index).cloned())
                .or_else(|| Some(value.to_string()));
            current_domain = None; continue;
        }
        if let Some((from, rest)) = line.split_once("-->") {
            let (to, label) = rest.split_once(':').map_or((rest, None), |(to, label)|
                (to, parse_cynefin_quoted_string(label.trim())));
            let from = from.trim().to_ascii_lowercase(); let to = to.trim().to_ascii_lowercase();
            if from != to { diagram.transitions.push(CynefinTransition { from, to, label }); }
            current_domain = None; continue;
        }
        let lower = line.to_ascii_lowercase();
        if matches!(lower.as_str(), "complex" | "complicated" | "clear" | "chaotic" | "confusion") {
            let domain_index = if let Some(existing) = diagram.domains.iter().position(|domain| domain.name == lower) {
                diagram.domains[existing].items.clear(); existing
            }
                else { diagram.domains.push(CynefinDomain { name: lower, items: Vec::new() }); diagram.domains.len() - 1 };
            current_domain = Some(domain_index); continue;
        }
        if let Some(label) = parse_cynefin_quoted_string(line) {
            let Some(domain) = current_domain.and_then(|domain| diagram.domains.get_mut(domain)) else {
                return Err(ParseError { message: "Cynefin item requires a preceding domain".into(), line: line_number, col: 1 });
            };
            domain.items.push(label); continue;
        }
        return Err(ParseError { message: format!("unsupported Cynefin statement: {line}"), line: line_number, col: 1 });
    }
    Ok(diagram)
}

fn parse_cynefin_quoted_string(value: &str) -> Option<String> {
    let quote = value.chars().next()?;
    if !matches!(quote, '\'' | '"') || value.chars().last()? != quote { return None; }
    let mut chars = value[quote.len_utf8()..value.len() - quote.len_utf8()].chars();
    let mut output = String::new();
    while let Some(ch) = chars.next() {
        if ch != '\\' { output.push(ch); continue; }
        let escaped = chars.next()?;
        output.push(match escaped { 'n' => '\n', 'r' => '\r', 't' => '\t', 'b' => '\u{0008}', 'f' => '\u{000c}', other => other });
    }
    Some(output)
}

fn parse_cynefin_config(source: &str) -> CynefinConfig {
    let defaults = CynefinConfig::default();
    let front_matter = mermaid_front_matter_section(source, &["config", "cynefin"]);
    let config = mermaid_directive_object(source, "cynefin").or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        }))
    };
    let positive = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback);
    let non_negative = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(fallback);
    let boolean = |name: &str, fallback: bool| value(name).and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(fallback);
    let seed = value("seed").and_then(|value| value.parse::<i32>().ok()).filter(|seed| *seed != 0)
        .unwrap_or_else(|| mermaid_string_hash(source));
    CynefinConfig { width: positive("width", defaults.width), height: positive("height", defaults.height),
        padding: non_negative("padding", defaults.padding),
        show_domain_descriptions: boolean("showDomainDescriptions", defaults.show_domain_descriptions),
        boundary_amplitude: non_negative("boundaryAmplitude", defaults.boundary_amplitude), seed,
        style: parse_cynefin_style(source) }
}

fn parse_cynefin_style(source: &str) -> CynefinStyle {
    let defaults = CynefinStyle::default();
    let front_matter = mermaid_front_matter_section(source, &["config", "themeVariables", "cynefin"]);
    let config = mermaid_directive_object(source, "themeVariables")
        .and_then(|theme| mermaid_directive_object(theme, "cynefin"))
        .or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        }))
    };
    let positive = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(fallback);
    let text = |name: &str, fallback: &str| value(name).filter(|value| !value.is_empty()).unwrap_or_else(|| fallback.to_string());
    CynefinStyle { domain_font_size: positive("domainFontSize", defaults.domain_font_size),
        item_font_size: positive("itemFontSize", defaults.item_font_size),
        boundary_color: text("boundaryColor", &defaults.boundary_color),
        boundary_width: positive("boundaryWidth", defaults.boundary_width),
        cliff_color: text("cliffColor", &defaults.cliff_color), cliff_width: positive("cliffWidth", defaults.cliff_width),
        arrow_color: text("arrowColor", &defaults.arrow_color), arrow_width: positive("arrowWidth", defaults.arrow_width),
        complex_bg: text("complexBg", &defaults.complex_bg), complicated_bg: text("complicatedBg", &defaults.complicated_bg),
        chaotic_bg: text("chaoticBg", &defaults.chaotic_bg), clear_bg: text("clearBg", &defaults.clear_bg),
        confusion_bg: text("confusionBg", &defaults.confusion_bg), text_color: text("textColor", &defaults.text_color),
        label_color: text("labelColor", &defaults.label_color) }
}

fn mermaid_string_hash(value: &str) -> i32 {
    value.encode_utf16().fold(0i32, |hash, unit| hash.wrapping_shl(5).wrapping_sub(hash).wrapping_add(i32::from(unit)))
}

fn prepare_cynefin_source(source: &str) -> Result<(String, Vec<String>), ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let lines: Vec<_> = prepared.lines().collect();
    let mut output = Vec::with_capacity(lines.len());
    let mut multiline_descriptions = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        let Some(after_keyword) = trimmed.strip_prefix("accDescr") else {
            output.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let after_keyword = after_keyword.trim_start();
        let Some(mut remainder) = after_keyword.strip_prefix('{') else {
            output.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let start_line = index + 1;
        let mut description = Vec::new();
        loop {
            if let Some((content, trailing)) = remainder.split_once('}') {
                if !trailing.trim().is_empty() {
                    return Err(ParseError { message: "unexpected content after Cynefin accessibility description".into(), line: index + 1, col: 1 });
                }
                description.push(content.trim());
                break;
            }
            description.push(remainder.trim());
            index += 1;
            if index == lines.len() {
                return Err(ParseError { message: "unterminated Cynefin accessibility description".into(), line: start_line, col: 1 });
            }
            remainder = lines[index];
        }
        let description_index = multiline_descriptions.len();
        while description.first().is_some_and(|line| line.is_empty()) { description.remove(0); }
        while description.last().is_some_and(|line| line.is_empty()) { description.pop(); }
        multiline_descriptions.push(description.join("\n"));
        output.push(format!("accDescr: __CYNEFIN_MULTILINE_{description_index}"));
        index += 1;
    }
    Ok((output.join("\n"), multiline_descriptions))
}

// ── radar-beta parser ─────────────────────────────────────────────────────

/// Parse Mermaid 11.16.1 TreeView hierarchy and node annotations.
pub fn parse_treeview(source: &str) -> Result<TreeViewDiagram, ParseError> {
    let config = parse_treeview_config(source);
    let (prepared, multiline_descriptions) = prepare_treeview_source(source)?;
    let preprocessed = preprocess_treeview_box_drawing(&prepared)?;
    let normalized = &preprocessed.text;
    let tokens = try_tokenize_mermaid_treeview(normalized).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(TREEVIEW_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse treeview.grammar: {error}"));
    GrammarParser::new(tokens, grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message,
            line: preprocessed.original_line(error.token.line), col: error.token.column })?;
    let implicit_root_id = "treeview-root".to_string();
    let mut diagram = TreeViewDiagram { title: None, accessibility_title: None, accessibility_description: None, config,
        nodes: vec![TreeViewNode { id: implicit_root_id.clone(), is_implicit_root: true, parent_id: None, depth: 0,
            label: "/".into(), kind: TreeViewNodeKind::Directory, class_selector: None, icon: None, description: None }] };
    let mut ancestors = Vec::<(usize, usize, String)>::new();
    let mut authored_node_count = 0usize;
    for (index, raw) in normalized.lines().enumerate() {
        let line_number = preprocessed.original_line(index + 1);
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "treeView-beta" || trimmed.starts_with("%%") { continue; }
        if let Some(value) = trimmed.strip_prefix("title").filter(|rest| rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
            diagram.title = Some(value.trim().to_string()); continue;
        }
        if let Some((_, value)) = trimmed.split_once(':').filter(|(keyword, _)| keyword.trim() == "accTitle") {
            diagram.accessibility_title = Some(value.trim().to_string()); continue;
        }
        if let Some((_, value)) = trimmed.split_once(':').filter(|(keyword, _)| keyword.trim() == "accDescr") {
            let value = value.trim();
            diagram.accessibility_description = value.strip_prefix("__TREEVIEW_MULTILINE_")
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| multiline_descriptions.get(index).cloned())
                .or_else(|| Some(value.to_string()));
            continue;
        }
        let indentation = raw.chars().take_while(|character| character.is_whitespace())
            .map(|character| if character == '\t' { 4 } else { 1 }).sum::<usize>();
        while ancestors.last().is_some_and(|(ancestor_indent, _, _)| *ancestor_indent >= indentation) { ancestors.pop(); }
        let depth = ancestors.last().map_or(1, |(_, depth, _)| depth + 1);
        let (label, kind, class_selector, icon, description) = parse_treeview_node(trimmed, line_number)?;
        let icon = resolve_treeview_icon(&diagram.config, &label, &kind, icon);
        authored_node_count += 1;
        let id = format!("treeview-{authored_node_count}");
        let parent_id = Some(ancestors.last().map_or_else(|| implicit_root_id.clone(), |(_, _, id)| id.clone()));
        diagram.nodes.push(TreeViewNode { id: id.clone(), is_implicit_root: false, parent_id, depth, label, kind,
            class_selector, icon, description });
        ancestors.push((indentation, depth, id));
    }
    Ok(diagram)
}

fn parse_treeview_config(source: &str) -> TreeViewConfig {
    let defaults = TreeViewConfig::default();
    let front_matter = mermaid_front_matter_section(source, &["config", "treeView"]);
    let config = mermaid_directive_object(source, "treeView").or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config, name).or_else(|| config.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        }))
    };
    let non_negative = |name: &str, fallback: f64| value(name).and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).unwrap_or(fallback);
    let boolean = |name: &str, fallback: bool| value(name).and_then(|value| match value.to_ascii_lowercase().as_str() {
        "true" => Some(true), "false" => Some(false), _ => None,
    }).unwrap_or(fallback);
    TreeViewConfig {
        row_indent: non_negative("rowIndent", defaults.row_indent),
        padding_x: non_negative("paddingX", defaults.padding_x),
        padding_y: non_negative("paddingY", defaults.padding_y),
        line_thickness: non_negative("lineThickness", defaults.line_thickness),
        use_max_width: boolean("useMaxWidth", defaults.use_max_width),
        show_icons: boolean("showIcons", defaults.show_icons),
        default_icon_pack: value("defaultIconPack").unwrap_or(defaults.default_icon_pack),
        filename_icons: parse_treeview_icon_map(source, config, "filenameIcons", false),
        extension_icons: parse_treeview_icon_map(source, config, "extensionIcons", true),
        theme: parse_treeview_theme(source),
    }
}

fn parse_treeview_theme(source: &str) -> TreeViewTheme {
    let front_matter = mermaid_front_matter_section(source, &["themeVariables", "treeView"]);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .and_then(|theme| mermaid_directive_object(theme, "treeView"))
        .or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(theme_source, name).or_else(|| theme_source.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        })).filter(|value| !value.is_empty())
    };
    let defaults = TreeViewTheme::default();
    let color = |name: &str, fallback: &str| value(name).unwrap_or_else(|| fallback.to_string());
    TreeViewTheme {
        label_font_size: value("labelFontSize").and_then(parse_mermaid_font_size)
            .filter(|value| value.is_finite() && *value > 0.0).unwrap_or(defaults.label_font_size),
        label_color: color("labelColor", &defaults.label_color),
        line_color: color("lineColor", &defaults.line_color),
        icon_color: color("iconColor", &defaults.icon_color),
        description_color: color("descriptionColor", &defaults.description_color),
        highlight_background: color("highlightBg", &defaults.highlight_background),
        highlight_stroke: color("highlightStroke", &defaults.highlight_stroke),
    }
}

fn parse_treeview_icon_map(
    source: &str,
    config: &str,
    name: &str,
    normalize_extensions: bool,
) -> std::collections::BTreeMap<String, String> {
    let mut entries = std::collections::BTreeMap::new();
    if let Some(object) = mermaid_directive_object(config, name) {
        let json = format!("{{{object}}}");
        if let Ok(values) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&json) {
            entries.extend(values);
        }
    }
    if let Some(section) = mermaid_front_matter_section(source, &["config", "treeView", name]) {
        entries.extend(section.lines().filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim().trim_matches(['"', '\'']).to_string(),
                value.trim().trim_matches(['"', '\'']).to_string()))
        }));
    }
    if normalize_extensions {
        entries = entries.into_iter()
            .map(|(key, value)| (key.trim_start_matches('.').to_ascii_lowercase(), value))
            .collect();
    }
    entries
}

fn resolve_treeview_icon(
    config: &TreeViewConfig,
    label: &str,
    kind: &TreeViewNodeKind,
    explicit: Option<String>,
) -> Option<String> {
    let icon = if let Some(explicit) = explicit {
        explicit
    } else if !config.show_icons {
        return None;
    } else if matches!(kind, TreeViewNodeKind::Directory) {
        "folder".to_string()
    } else {
        config.filename_icons.get(label).filter(|icon| !icon.is_empty()).cloned().or_else(|| {
            label.rfind('.').filter(|index| *index > 0).and_then(|index|
                config.extension_icons.get(&label[index + 1..].to_ascii_lowercase())
                    .filter(|icon| !icon.is_empty()).cloned())
        }).unwrap_or_else(|| "file".to_string())
    };
    if icon == "none" {
        return Some(icon);
    }
    if icon.contains(':') {
        Some(icon)
    } else if matches!(icon.as_str(), "file" | "folder") || config.default_icon_pack.is_empty() {
        Some(format!("mermaid-treeview:{icon}"))
    } else {
        Some(format!("{}:{icon}", config.default_icon_pack))
    }
}

fn prepare_treeview_source(source: &str) -> Result<(String, Vec<String>), ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let lines: Vec<_> = prepared.lines().collect();
    let mut output = Vec::with_capacity(lines.len());
    let mut multiline_descriptions = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        let Some(after_keyword) = trimmed.strip_prefix("accDescr") else {
            output.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let Some(mut remainder) = after_keyword.trim_start().strip_prefix('{') else {
            output.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let start_line = index + 1;
        let mut description = Vec::new();
        loop {
            if let Some((content, trailing)) = remainder.split_once('}') {
                if !trailing.trim().is_empty() {
                    return Err(ParseError { message: "unexpected content after TreeView accessibility description".into(), line: index + 1, col: 1 });
                }
                description.push(content.trim());
                break;
            }
            description.push(remainder.trim());
            index += 1;
            if index == lines.len() {
                return Err(ParseError { message: "unterminated TreeView accessibility description".into(), line: start_line, col: 1 });
            }
            remainder = lines[index];
        }
        while description.first().is_some_and(|line| line.is_empty()) { description.remove(0); }
        while description.last().is_some_and(|line| line.is_empty()) { description.pop(); }
        let description_index = multiline_descriptions.len();
        multiline_descriptions.push(description.join("\n"));
        output.push(format!("accDescr: __TREEVIEW_MULTILINE_{description_index}"));
        index += 1;
    }
    Ok((output.join("\n"), multiline_descriptions))
}

type ParsedTreeViewNode = (String, TreeViewNodeKind, Option<String>, Option<String>, Option<String>);

fn parse_treeview_node(line: &str, line_number: usize) -> Result<ParsedTreeViewNode, ParseError> {
    let mut content = line.trim();
    let mut description = None;
    if let Some((before, value)) = content.split_once(" ##") {
        content = before.trim_end();
        description = (!value.trim().is_empty()).then(|| value.trim().to_string());
    }
    let mut class_selector = None;
    let mut icon = None;
    loop {
        if let Some(start) = content.rfind(" :::") {
            let candidate = content[start + 4..].trim();
            if !candidate.is_empty() && candidate.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-')) {
                class_selector = Some(candidate.to_string()); content = content[..start].trim_end(); continue;
            }
        }
        if content.ends_with(')') {
            if let Some(start) = content.rfind(" icon(") {
                let value = content[start + 6..content.len() - 1].trim();
                if value.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | ':')) {
                    icon = Some(if value.is_empty() { "none".into() } else { value.into() });
                    content = content[..start].trim_end(); continue;
                }
            }
        }
        break;
    }
    if (content.starts_with('"') && !content.ends_with('"')) || (content.starts_with('\'') && !content.ends_with('\'')) {
        return Err(ParseError { message: "unterminated TreeView quoted label".into(), line: line_number, col: 1 });
    }
    let mut label = if (content.starts_with('"') && content.ends_with('"')) || (content.starts_with('\'') && content.ends_with('\'')) {
        content[1..content.len() - 1].to_string()
    } else { content.trim_end().to_string() };
    if label.is_empty() && !matches!(content, "\"\"" | "''") {
        return Err(ParseError { message: "TreeView node label cannot be empty".into(), line: line_number, col: 1 });
    }
    let kind = if label.ends_with('/') { label.pop(); TreeViewNodeKind::Directory } else { TreeViewNodeKind::File };
    Ok((label, kind, class_selector, icon, description))
}

struct TreeViewBoxDrawingSource {
    text: String,
    line_map: Vec<usize>,
}

impl TreeViewBoxDrawingSource {
    fn original_line(&self, output_line: usize) -> usize {
        self.line_map.get(output_line.saturating_sub(1)).copied().unwrap_or(output_line)
    }
}

fn preprocess_treeview_box_drawing(source: &str) -> Result<TreeViewBoxDrawingSource, ParseError> {
    let lines = source.lines().collect::<Vec<_>>();
    let Some(header_index) = lines.iter().position(|line| line.trim() == "treeView-beta") else {
        return Ok(TreeViewBoxDrawingSource { text: source.to_string(), line_map: Vec::new() });
    };
    let content_lines = lines[header_index + 1..].iter().filter_map(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") || is_treeview_metadata_line(line)
            || line.chars().all(|character| character.is_whitespace() || matches!(character, '│' | '┃')) {
            None
        } else {
            Some(line.replace('\t', "    "))
        }
    }).collect::<Vec<_>>();
    if !content_lines.iter().any(|line| contains_treeview_box_character(line)) {
        return Ok(TreeViewBoxDrawingSource { text: source.to_string(), line_map: Vec::new() });
    }
    let segment_width = content_lines.iter().find_map(|line| {
        treeview_branch_position(line).and_then(|(_, column)| (column > 0).then_some(column))
    }).unwrap_or(4);
    let mut output = Vec::new();
    let mut line_map = Vec::new();
    for (index, line) in lines.iter().enumerate().take(header_index + 1) {
        output.push((*line).to_string());
        line_map.push(index + 1);
    }
    for (index, raw) in lines.iter().enumerate().skip(header_index + 1) {
        let original_line = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") || is_treeview_metadata_line(raw) {
            output.push((*raw).to_string());
            line_map.push(original_line);
            continue;
        }
        if raw.chars().all(|character| character.is_whitespace() || matches!(character, '│' | '┃')) {
            continue;
        }
        let normalized = raw.replace('\t', "    ");
        if let Some((branch_byte, branch_column)) = treeview_branch_position(&normalized) {
            let remainder = normalized[branch_byte..].chars().skip(1).collect::<String>();
            let remainder = remainder.trim_start_matches(['─', '━']).trim_start_matches(' ').trim_end();
            if remainder.is_empty() {
                return Err(ParseError { message: "empty TreeView box-drawing node".into(),
                    line: original_line, col: branch_column + 1 });
            }
            let depth = ((branch_column as f64 / segment_width as f64).round() as usize) + 1;
            output.push(format!("{}{}", "    ".repeat(depth), remainder));
            line_map.push(original_line);
        } else if normalized.chars().all(|character| character.is_whitespace()
            || matches!(character, '─' | '━' | '│' | '┃' | '└' | '┗' | '├' | '┣')) {
            continue;
        } else if contains_treeview_box_character(&normalized) || !normalized.starts_with(char::is_whitespace) {
            output.push(normalized);
            line_map.push(original_line);
        } else {
            return Err(ParseError { message: "unexpected indentation without box-drawing characters".into(),
                line: original_line, col: 1 });
        }
    }
    Ok(TreeViewBoxDrawingSource { text: output.join("\n"), line_map })
}

fn contains_treeview_box_character(line: &str) -> bool {
    line.chars().any(|character| matches!(character, '─' | '━' | '│' | '┃' | '└' | '┗' | '├' | '┣'))
}

fn treeview_branch_position(line: &str) -> Option<(usize, usize)> {
    line.char_indices().enumerate().find_map(|(column, (byte, character))|
        matches!(character, '└' | '┗' | '├' | '┣').then_some((byte, column)))
}

fn is_treeview_metadata_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("title ") || trimmed.starts_with("title\t")
        || trimmed.strip_prefix("accTitle").is_some_and(|value| value.trim_start().starts_with(':'))
        || trimmed.strip_prefix("accDescr").is_some_and(|value| {
            let value = value.trim_start(); value.starts_with(':') || value.starts_with('{')
        })
}

/// Parse Mermaid 11.16.1 Swimlane ownership lanes and Flowchart-style steps.
pub fn parse_swimlane(source: &str) -> Result<SwimlaneDiagram, ParseError> {
    let line_hops = parse_swimlane_line_hops(source)?;
    let automatic_lane_ordering = parse_swimlane_automatic_lane_ordering(source)?;
    let ignore_cross_lane_edges = parse_swimlane_ignore_cross_lane_edges(source)?;
    let optimize_ranks_by_crossings = parse_swimlane_optimize_ranks_by_crossings(source)?;
    let flowchart_config = parse_swimlane_flowchart_config(source)?;
    let theme = parse_swimlane_theme(source);
    let prepared = collapse_swimlane_markdown_lines(&prepare_line_grammar_source(source)?)?;
    let tokens = try_tokenize_mermaid_swimlane(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(SWIMLANE_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse swimlane.grammar: {error}"));
    GrammarParser::new(tokens, grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;

    let mut diagram = SwimlaneDiagram {
        direction: DiagramDirection::Tb,
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        lanes: Vec::new(),
        groups: Vec::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        links: Vec::new(),
        callbacks: Vec::new(),
        line_hops,
        automatic_lane_ordering,
        ignore_cross_lane_edges,
        optimize_ranks_by_crossings,
        flowchart_config,
        theme,
        icons: BTreeMap::new(),
        icon_nodes: BTreeMap::new(),
        image_nodes: BTreeMap::new(),
    };
    let mut current_lane: Option<usize> = None;
    let mut group_stack = Vec::<usize>::new();
    let mut last_edge_targets: Option<Vec<String>> = None;
    let mut class_styles = HashMap::new();
    let mut pending_classes = Vec::new();
    let mut pending_styles = Vec::new();
    let mut pending_link_styles = Vec::new();
    let mut pending_edge_configs = Vec::new();
    for (index, raw) in prepared.lines().enumerate() {
        let line_number = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let is_edge = next_swimlane_operator(line).is_some();
        if !is_edge {
            last_edge_targets = None;
        }
        if line.to_ascii_lowercase().starts_with("swimlane-beta") {
            diagram.direction = parse_swimlane_direction(line, line_number)?;
            continue;
        }
        if let Some(value) = line.strip_prefix("title ") {
            diagram.title = Some(normalize_swimlane_text(value));
            continue;
        }
        if let Some(value) = line.strip_prefix("accTitle:") {
            diagram.accessibility_title = Some(normalize_swimlane_text(value));
            continue;
        }
        if let Some(value) = line.strip_prefix("accDescr:") {
            diagram.accessibility_description = Some(normalize_swimlane_text(value));
            continue;
        }
        if let Some(value) = line.strip_prefix("subgraph ") {
            let (id, label, classes) = parse_swimlane_lane(
                value, diagram.lanes.len() + diagram.groups.len() + 1, line_number,
            )?;
            if diagram.lanes.iter().any(|lane| lane.id == id)
                || diagram.groups.iter().any(|group| group.id == id)
            {
                return Err(swimlane_error(
                    line_number,
                    format!("duplicate Swimlane subgraph id {id:?}"),
                ));
            }
            if let Some(lane) = current_lane {
                let parent_id = group_stack.last().map(|group| diagram.groups[*group].id.clone());
                diagram.groups.push(SwimlaneGroup {
                    id, label, lane_id: diagram.lanes[lane].id.clone(), parent_id, node_ids: Vec::new(),
                    classes, style: DiagramStyle::default(),
                });
                group_stack.push(diagram.groups.len() - 1);
            } else {
                diagram.lanes.push(SwimlaneLane {
                    id, label, node_ids: Vec::new(), classes, style: DiagramStyle::default(),
                });
                current_lane = Some(diagram.lanes.len() - 1);
            }
            continue;
        }
        if line.eq_ignore_ascii_case("end") {
            if group_stack.pop().is_some() {
                continue;
            }
            if current_lane.take().is_none() {
                return Err(swimlane_error(
                    line_number,
                    "unexpected end outside a Swimlane",
                ));
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("click ") {
            match parse_swimlane_click(value, line_number)? {
                SwimlaneInteraction::Link(link) => {
                    diagram.links.retain(|existing| existing.node_id != link.node_id);
                    diagram.links.push(link);
                }
                SwimlaneInteraction::Callback(callback) => {
                    diagram.callbacks.retain(|existing| existing.node_id != callback.node_id);
                    diagram.callbacks.push(callback);
                }
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("classDef ") {
            let value = value.strip_suffix(';').unwrap_or(value).trim_end();
            let Some((name, declarations)) = value.trim().split_once(char::is_whitespace) else {
                return Err(swimlane_error(line_number, "Swimlane classDef requires a name and declarations"));
            };
            class_styles.insert(name.to_string(), parse_swimlane_style_declarations(declarations, line_number)?);
            continue;
        }
        if let Some(value) = line.strip_prefix("class ") {
            let value = value.strip_suffix(';').unwrap_or(value).trim_end();
            let Some((node_ids, classes)) = value.trim().split_once(char::is_whitespace) else {
                return Err(swimlane_error(line_number, "Swimlane class requires nodes and a class name"));
            };
            pending_classes.push((
                node_ids.split(',').map(str::trim).filter(|value| !value.is_empty()).map(str::to_string).collect::<Vec<_>>(),
                classes.split(',').map(str::trim).filter(|value| !value.is_empty()).map(str::to_string).collect::<Vec<_>>(),
                line_number,
            ));
            continue;
        }
        if let Some(value) = line.strip_prefix("style ") {
            pending_styles.push(parse_swimlane_style(value, line_number)?);
            continue;
        }
        if let Some(value) = line.strip_prefix("linkStyle ") {
            pending_link_styles.push(parse_swimlane_link_style(value, line_number)?);
            continue;
        }
        if let Some(config) = parse_swimlane_edge_config(line, line_number)? {
            pending_edge_configs.push(config);
            continue;
        }
        if is_edge {
            last_edge_targets = Some(parse_swimlane_edge_chain(
                line,
                line_number,
                current_lane,
                group_stack.last().copied(),
                last_edge_targets.as_deref(),
                &mut diagram,
            )?);
            continue;
        }
        let node = parse_swimlane_node(
            line,
            line_number,
            current_lane.map(|lane| diagram.lanes[lane].id.clone()),
            &mut diagram.icons,
            &mut diagram.icon_nodes,
            &mut diagram.image_nodes,
        )?;
        upsert_swimlane_node(&mut diagram, node, current_lane, group_stack.last().copied());
    }
    if current_lane.is_some() || !group_stack.is_empty() {
        return Err(swimlane_error(
            prepared.lines().count(),
            "unterminated Swimlane subgraph",
        ));
    }
    assign_swimlane_default_lane(&mut diagram);
    if diagram.lanes.is_empty() || diagram.nodes.is_empty() {
        return Err(swimlane_error(
            1,
            "Swimlane diagrams require at least one lane and one node",
        ));
    }
    for link in &diagram.links {
        if !diagram.nodes.iter().any(|node| node.id == link.node_id) {
            return Err(swimlane_error(1, format!("Swimlane click references unknown node {:?}", link.node_id)));
        }
    }
    for callback in &diagram.callbacks {
        if !diagram.nodes.iter().any(|node| node.id == callback.node_id) {
            return Err(swimlane_error(1, format!("Swimlane callback references unknown node {:?}", callback.node_id)));
        }
    }
    for config in pending_edge_configs {
        let mut matched = false;
        for edge in diagram.edges.iter_mut().filter(|edge| edge.id.as_deref() == Some(config.id.as_str())) {
            matched = true;
            if let Some(animate) = config.animate {
                edge.animate = animate;
            }
            if let Some(animation) = config.animation {
                edge.animation = Some(animation);
                if config.animate.is_none() {
                    edge.animate = true;
                }
            }
            if let Some(curve) = config.curve {
                edge.curve = Some(curve);
            }
        }
        if !matched {
            return Err(swimlane_error(config.line, format!("Swimlane edge configuration references unknown edge {:?}", config.id)));
        }
    }
    if let Some(style) = class_styles.get("default") {
        for node in &mut diagram.nodes {
            merge_state_style(&mut node.style, style);
        }
    }
    for (node_ids, classes, line) in pending_classes {
        for class in &classes {
            if !class_styles.contains_key(class) {
                return Err(swimlane_error(line, format!("Swimlane class references unknown class {class:?}")));
            }
        }
        for target_id in node_ids {
            let mut matched = false;
            if let Some(node) = diagram.nodes.iter_mut().find(|node| node.id == target_id) {
                matched = true;
                for class in &classes {
                    if !node.classes.contains(class) {
                        node.classes.push(class.clone());
                    }
                }
            }
            if let Some(lane) = diagram.lanes.iter_mut().find(|lane| lane.id == target_id) {
                matched = true;
                for class in &classes {
                    if !lane.classes.contains(class) {
                        lane.classes.push(class.clone());
                    }
                }
            }
            if let Some(group) = diagram.groups.iter_mut().find(|group| group.id == target_id) {
                matched = true;
                for class in &classes {
                    if !group.classes.contains(class) {
                        group.classes.push(class.clone());
                    }
                }
            }
            for edge in diagram.edges.iter_mut().filter(|edge| edge.id.as_deref() == Some(target_id.as_str())) {
                matched = true;
                for class in &classes {
                    if !edge.classes.contains(class) {
                        edge.classes.push(class.clone());
                    }
                }
            }
            if !matched {
                return Err(swimlane_error(line, format!("Swimlane class references unknown node, edge, or subgraph {target_id:?}")));
            }
        }
    }
    for node in &mut diagram.nodes {
        for class in node.classes.clone() {
            let style = class_styles.get(&class).ok_or_else(|| {
                swimlane_error(1, format!("Swimlane decorator references unknown class {class:?}"))
            })?;
            merge_state_style(&mut node.style, style);
        }
    }
    for edge in &mut diagram.edges {
        for class in edge.classes.clone() {
            let style = class_styles.get(&class).ok_or_else(|| {
                swimlane_error(1, format!("Swimlane edge decorator references unknown class {class:?}"))
            })?;
            merge_state_style(&mut edge.style, style);
        }
    }
    for lane in &mut diagram.lanes {
        for class in lane.classes.clone() {
            let style = class_styles.get(&class).ok_or_else(|| {
                swimlane_error(1, format!("Swimlane lane decorator references unknown class {class:?}"))
            })?;
            merge_state_style(&mut lane.style, style);
        }
    }
    for group in &mut diagram.groups {
        for class in group.classes.clone() {
            let style = class_styles.get(&class).ok_or_else(|| {
                swimlane_error(1, format!("Swimlane group decorator references unknown class {class:?}"))
            })?;
            merge_state_style(&mut group.style, style);
        }
    }
    for (target_id, style, line) in pending_styles {
        let mut matched = false;
        if let Some(node) = diagram.nodes.iter_mut().find(|node| node.id == target_id) {
            matched = true;
            merge_state_style(&mut node.style, &style);
        }
        if let Some(lane) = diagram.lanes.iter_mut().find(|lane| lane.id == target_id) {
            matched = true;
            merge_state_style(&mut lane.style, &style);
        }
        if let Some(group) = diagram.groups.iter_mut().find(|group| group.id == target_id) {
            matched = true;
            merge_state_style(&mut group.style, &style);
        }
        for edge in diagram.edges.iter_mut().filter(|edge| edge.id.as_deref() == Some(target_id.as_str())) {
            matched = true;
            merge_state_style(&mut edge.style, &style);
        }
        if !matched {
            return Err(swimlane_error(line, format!("Swimlane style references unknown node, edge, or subgraph {target_id:?}")));
        }
    }
    for (targets, style, curve, line) in pending_link_styles {
        match targets {
            SwimlaneLinkStyleTargets::Default => {
                for edge in &mut diagram.edges {
                    merge_state_style(&mut edge.style, &style);
                    if let Some(curve) = curve {
                        edge.curve = Some(curve);
                    }
                }
            }
            SwimlaneLinkStyleTargets::Indices(indices) => {
                for index in indices {
                    let edge = diagram.edges.get_mut(index).ok_or_else(|| swimlane_error(
                        line,
                        format!("Swimlane linkStyle references unknown edge index {index}"),
                    ))?;
                    merge_state_style(&mut edge.style, &style);
                    if let Some(curve) = curve {
                        edge.curve = Some(curve);
                    }
                }
            }
        }
    }
    Ok(diagram)
}

fn parse_swimlane_flowchart_config(source: &str) -> Result<diagram_ir::SwimlaneFlowchartConfig, ParseError> {
    let front_matter = mermaid_front_matter_section(source, &["config", "flowchart"]);
    let directive = mermaid_directive_object(source, "flowchart");
    let config_source = directive
        .or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config_source, name).or_else(|| config_source.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        })).filter(|value| !value.is_empty())
    };
    let parse_number = |value: Option<String>, name: &str| -> Result<Option<f64>, ParseError> {
        let Some(value) = value else { return Ok(None); };
        let parsed = value.parse::<f64>().map_err(|_| swimlane_error(
            1, format!("Swimlane flowchart {name} must be a non-negative number"),
        ))?;
        if !parsed.is_finite() || parsed < 0.0 {
            return Err(swimlane_error(1,
                format!("Swimlane flowchart {name} must be a non-negative number")));
        }
        Ok(Some(parsed))
    };
    let parse = |name: &str| parse_number(value(name), name);
    let margin_front_matter = mermaid_front_matter_section(
        source, &["config", "flowchart", "subGraphTitleMargin"],
    );
    let margin_source = directive.and_then(|flowchart|
        mermaid_directive_object(flowchart, "subGraphTitleMargin")
    ).or(margin_front_matter.as_deref()).unwrap_or("");
    let margin_value = |name: &str| {
        quadrant_directive_value(margin_source, name).or_else(|| {
            margin_source.lines().find_map(|line| {
                let (key, value) = line.trim().split_once(':')?;
                (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        }).filter(|value| !value.is_empty())
    };
    Ok(diagram_ir::SwimlaneFlowchartConfig {
        node_spacing: parse("nodeSpacing")?,
        rank_spacing: parse("rankSpacing")?,
        diagram_padding: parse("diagramPadding")?,
        curve: value("curve").map(|value| parse_swimlane_edge_curve(&value, 1)).transpose()?,
        wrapping_width: parse("wrappingWidth")?.filter(|value| *value > 0.0),
        padding: parse("padding")?,
        title_top_margin: parse("titleTopMargin")?,
        subgraph_title_margin_top: parse_number(
            margin_value("top"), "subGraphTitleMargin.top",
        )?,
        subgraph_title_margin_bottom: parse_number(
            margin_value("bottom"), "subGraphTitleMargin.bottom",
        )?,
    })
}

fn parse_swimlane_theme(source: &str) -> diagram_ir::SwimlaneTheme {
    let front_matter = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .or(front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(theme_source, name).or_else(|| theme_source.lines().find_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            (key.trim() == name).then(|| value.trim().trim_matches(['"', '\'']).to_string())
        })).filter(|value| !value.is_empty())
    };
    let defaults = diagram_ir::SwimlaneTheme::default();
    diagram_ir::SwimlaneTheme {
        main_background: value("mainBkg").unwrap_or(defaults.main_background),
        node_border: value("nodeBorder").unwrap_or(defaults.node_border),
        line_color: value("lineColor").unwrap_or(defaults.line_color),
        primary_text_color: value("primaryTextColor").unwrap_or(defaults.primary_text_color),
        font_family: value("fontFamily"),
        font_size: value("fontSize").and_then(parse_mermaid_font_size)
            .filter(|value| value.is_finite() && *value > 0.0),
        text_color: value("textColor").unwrap_or(defaults.text_color),
        edge_label_background: value("edgeLabelBackground"),
        cluster_background: value("clusterBkg"),
        cluster_border: value("clusterBorder"),
        title_color: value("titleColor"),
        node_text_color: value("nodeTextColor"),
        arrowhead_color: value("arrowheadColor"),
        stroke_width: value("strokeWidth").and_then(parse_mermaid_font_size)
            .filter(|value| value.is_finite() && *value >= 0.0),
    }
}

fn parse_swimlane_line_hops(source: &str) -> Result<Option<SwimlaneLineHops>, ParseError> {
    let Some(section) = mermaid_front_matter_section(source, &["config", "swimlane"]) else {
        return Ok(None);
    };
    let Some(value) = section.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case("lineHops").then(||
            value.trim().trim_matches(['\'', '"']).to_ascii_lowercase())
    }) else {
        return Ok(None);
    };
    match value.as_str() {
        "true" | "arc" => Ok(Some(SwimlaneLineHops::Arc)),
        "gap" => Ok(Some(SwimlaneLineHops::Gap)),
        "false" => Ok(None),
        _ => Err(swimlane_error(1, "Swimlane lineHops must be true, false, arc, or gap")),
    }
}

fn parse_swimlane_automatic_lane_ordering(source: &str) -> Result<bool, ParseError> {
    let Some(section) = mermaid_front_matter_section(source, &["config", "swimlane"]) else {
        return Ok(false);
    };
    let Some(value) = section.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case("automaticLaneOrdering").then(||
            value.trim().trim_matches(['\'', '"']).to_ascii_lowercase())
    }) else {
        return Ok(false);
    };
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(swimlane_error(1, "Swimlane automaticLaneOrdering must be true or false")),
    }
}

fn parse_swimlane_ignore_cross_lane_edges(source: &str) -> Result<bool, ParseError> {
    let Some(section) = mermaid_front_matter_section(source, &["config", "swimlane"]) else {
        return Ok(true);
    };
    let Some(value) = section.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case("ignoreCrossLaneEdges").then(||
            value.trim().trim_matches(['\'', '"']).to_ascii_lowercase())
    }) else {
        return Ok(true);
    };
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(swimlane_error(1, "Swimlane ignoreCrossLaneEdges must be true or false")),
    }
}

fn parse_swimlane_optimize_ranks_by_crossings(source: &str) -> Result<bool, ParseError> {
    let Some(section) = mermaid_front_matter_section(source, &["config", "swimlane"]) else {
        return Ok(true);
    };
    let Some(value) = section.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case("optimizeRanksByCrossings").then(||
            value.trim().trim_matches(['\'', '"']).to_ascii_lowercase())
    }) else {
        return Ok(true);
    };
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(swimlane_error(1, "Swimlane optimizeRanksByCrossings must be true or false")),
    }
}

enum SwimlaneInteraction { Link(GraphLink), Callback(GraphCallback) }

struct SwimlaneEdgeConfig {
    id: String,
    animate: Option<bool>,
    animation: Option<SwimlaneEdgeAnimation>,
    curve: Option<SwimlaneEdgeCurve>,
    line: usize,
}

fn parse_swimlane_click(value: &str, line: usize) -> Result<SwimlaneInteraction, ParseError> {
    let Some((node_id, rest)) = value.trim().split_once(char::is_whitespace) else {
        return Err(swimlane_error(line, "Swimlane click requires a node and action"));
    };
    let rest = rest.trim_start();
    if let Some(rest) = rest.strip_prefix("call").map(str::trim_start) {
        let open = rest.find('(').ok_or_else(|| swimlane_error(line, "Swimlane callback requires parentheses"))?;
        let close = rest[open + 1..].find(')').map(|index| open + 1 + index)
            .ok_or_else(|| swimlane_error(line, "unterminated Swimlane callback arguments"))?;
        let name = rest[..open].trim();
        if name.is_empty() || !name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.')) {
            return Err(swimlane_error(line, "invalid Swimlane callback name"));
        }
        let arguments = rest[open + 1..close].trim();
        let trailing = rest[close + 1..].trim_start();
        let (tooltip, trailing) = if trailing.starts_with('"') {
            let (tooltip, trailing) = take_swimlane_quoted_value(trailing, line, "tooltip")?;
            (Some(tooltip), trailing)
        } else {
            (None, trailing)
        };
        if !trailing.trim().is_empty() {
            return Err(swimlane_error(line, "unsupported trailing Swimlane callback syntax"));
        }
        return Ok(SwimlaneInteraction::Callback(GraphCallback {
            node_id: node_id.to_string(), name: name.to_string(),
            arguments: (!arguments.is_empty()).then(|| arguments.to_string()), tooltip,
        }));
    }
    let explicit_href = rest.strip_prefix("href")
        .filter(|trailing| trailing.starts_with(char::is_whitespace))
        .map(str::trim_start);
    if !rest.starts_with('"') && explicit_href.is_none() {
        let (name, trailing) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if name.is_empty() || !name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.')) {
            return Err(swimlane_error(line, "invalid Swimlane callback name"));
        }
        let trailing = trailing.trim_start();
        let (tooltip, trailing) = if trailing.starts_with('"') {
            let (tooltip, trailing) = take_swimlane_quoted_value(trailing, line, "tooltip")?;
            (Some(tooltip), trailing)
        } else {
            (None, trailing)
        };
        if !trailing.trim().is_empty() {
            return Err(swimlane_error(line, "unsupported trailing Swimlane callback syntax"));
        }
        return Ok(SwimlaneInteraction::Callback(GraphCallback {
            node_id: node_id.to_string(), name: name.to_string(), arguments: None, tooltip,
        }));
    }
    let rest = explicit_href.unwrap_or(rest);
    let (url, rest) = take_swimlane_quoted_value(rest, line, "URL")?;
    let rest = rest.trim_start();
    let (tooltip, rest) = if rest.starts_with('"') {
        let (tooltip, rest) = take_swimlane_quoted_value(rest, line, "tooltip")?;
        (Some(tooltip), rest)
    } else {
        (None, rest)
    };
    let target = match rest.trim() {
        "" => None,
        target @ ("_blank" | "_self" | "_parent" | "_top") => Some(target.to_string()),
        _ => return Err(swimlane_error(line, "unsupported Swimlane click link target")),
    };
    Ok(SwimlaneInteraction::Link(GraphLink { node_id: node_id.to_string(), url, tooltip, target }))
}

fn take_swimlane_quoted_value<'a>(value: &'a str, line: usize, kind: &str) -> Result<(String, &'a str), ParseError> {
    if !value.starts_with('"') {
        return Err(swimlane_error(line, format!("Swimlane click {kind} must be quoted")));
    }
    let mut escaped = false;
    for (index, character) in value[1..].char_indices() {
        if character == '"' && !escaped {
            let close = index + 1;
            return Ok((normalize_swimlane_text(&value[..=close]), &value[close + 1..]));
        }
        escaped = character == '\\' && !escaped;
        if character != '\\' {
            escaped = false;
        }
    }
    Err(swimlane_error(line, format!("unterminated Swimlane click {kind}")))
}

fn parse_swimlane_style(value: &str, line: usize) -> Result<(String, DiagramStyle, usize), ParseError> {
    let Some((node_id, declarations)) = value.trim().split_once(char::is_whitespace) else {
        return Err(swimlane_error(line, "Swimlane style requires a node id and declarations"));
    };
    Ok((node_id.to_string(), parse_swimlane_style_declarations(declarations, line)?, line))
}

enum SwimlaneLinkStyleTargets {
    Default,
    Indices(Vec<usize>),
}

fn parse_swimlane_link_style(
    value: &str,
    line: usize,
) -> Result<(SwimlaneLinkStyleTargets, DiagramStyle, Option<SwimlaneEdgeCurve>, usize), ParseError> {
    let value = value.strip_suffix(';').unwrap_or(value).trim_end();
    let value = value.trim();
    let (selector, declarations) = if let Some(declarations) = value.strip_prefix("default") {
        if !declarations.starts_with(char::is_whitespace) {
            return Err(swimlane_error(line, "Swimlane linkStyle requires targets and declarations"));
        }
        ("default", declarations.trim_start())
    } else {
        let Some(declaration_start) = value.find(char::is_alphabetic) else {
            return Err(swimlane_error(line, "Swimlane linkStyle requires targets and declarations"));
        };
        (value[..declaration_start].trim(), value[declaration_start..].trim())
    };
    let targets = if selector.eq_ignore_ascii_case("default") {
        SwimlaneLinkStyleTargets::Default
    } else {
        let indices = selector.split(',').map(str::trim).map(|index| {
            index.parse::<usize>().map_err(|_| swimlane_error(
                line,
                format!("invalid Swimlane linkStyle edge index {index:?}"),
            ))
        }).collect::<Result<Vec<_>, _>>()?;
        if indices.is_empty() {
            return Err(swimlane_error(line, "Swimlane linkStyle requires at least one edge index"));
        }
        SwimlaneLinkStyleTargets::Indices(indices)
    };
    let (style, curve) = if let Some(curve) = declarations.strip_prefix("interpolate") {
        if !curve.starts_with(char::is_whitespace) {
            return Err(swimlane_error(line, "Swimlane linkStyle interpolate requires a curve"));
        }
        (DiagramStyle::default(), Some(parse_swimlane_edge_curve(curve.trim(), line)?))
    } else {
        (parse_swimlane_style_declarations(declarations, line)?, None)
    };
    Ok((targets, style, curve, line))
}

fn parse_swimlane_edge_config(
    value: &str,
    line: usize,
) -> Result<Option<SwimlaneEdgeConfig>, ParseError> {
    let Some((id, attributes)) = value.split_once("@{") else {
        return Ok(None);
    };
    let Some(body) = attributes.strip_suffix('}') else {
        return Err(swimlane_error(line, "unterminated Swimlane edge configuration"));
    };
    let fields = split_mermaid_metadata_fields(body).into_iter().map(|field| {
        let (key, value) = field.split_once(':')
            .ok_or_else(|| swimlane_error(line, "Swimlane edge configuration requires key: value"))?;
        Ok((parse_mermaid_metadata_scalar(key.trim()), parse_mermaid_metadata_scalar(value.trim())))
    }).collect::<Result<Vec<_>, ParseError>>()?;
    if !fields.iter().any(|(key, _)| matches!(key.as_str(), "animate" | "animation" | "curve")) {
        return Ok(None);
    }
    let id = id.trim();
    if id.is_empty() || !id.chars().all(|character|
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
    ) {
        return Err(swimlane_error(line, "invalid Swimlane edge configuration id"));
    }
    let mut animate = None;
    let mut animation = None;
    let mut curve = None;
    for (key, value) in fields {
        match key.as_str() {
            "animate" => animate = Some(match value.to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => return Err(swimlane_error(line, "Swimlane edge animate must be true or false")),
            }),
            "animation" => animation = Some(match value.to_ascii_lowercase().as_str() {
                "slow" => SwimlaneEdgeAnimation::Slow,
                "fast" => SwimlaneEdgeAnimation::Fast,
                _ => return Err(swimlane_error(line, "Swimlane edge animation must be slow or fast")),
            }),
            "curve" => curve = Some(parse_swimlane_edge_curve(&value, line)?),
            other => return Err(swimlane_error(line, format!("unsupported Swimlane edge configuration {other:?}"))),
        }
    }
    Ok(Some(SwimlaneEdgeConfig {
        id: id.to_string(),
        animate,
        animation,
        curve,
        line,
    }))
}

fn parse_swimlane_edge_curve(value: &str, line: usize) -> Result<SwimlaneEdgeCurve, ParseError> {
    match value.to_ascii_lowercase().as_str() {
        "linear" => Ok(SwimlaneEdgeCurve::Linear),
        "basis" => Ok(SwimlaneEdgeCurve::Basis),
        "bumpx" | "bump-x" => Ok(SwimlaneEdgeCurve::BumpX),
        "bumpy" | "bump-y" => Ok(SwimlaneEdgeCurve::BumpY),
        "cardinal" => Ok(SwimlaneEdgeCurve::Cardinal),
        "catmullrom" | "catmull-rom" => Ok(SwimlaneEdgeCurve::CatmullRom),
        "monotonex" | "monotone-x" => Ok(SwimlaneEdgeCurve::MonotoneX),
        "monotoney" | "monotone-y" => Ok(SwimlaneEdgeCurve::MonotoneY),
        "natural" => Ok(SwimlaneEdgeCurve::Natural),
        "rounded" => Ok(SwimlaneEdgeCurve::Rounded),
        "step" => Ok(SwimlaneEdgeCurve::Step),
        "stepbefore" | "step-before" => Ok(SwimlaneEdgeCurve::StepBefore),
        "stepafter" | "step-after" => Ok(SwimlaneEdgeCurve::StepAfter),
        _ => Err(swimlane_error(line, "unsupported Swimlane edge curve")),
    }
}

fn parse_swimlane_style_declarations(value: &str, line: usize) -> Result<DiagramStyle, ParseError> {
    let mut style = DiagramStyle::default();
    let mut corner_radius_x = None;
    let mut corner_radius_y = None;
    for declaration in split_style_declarations(value) {
        let (property, value) = declaration.split_once(':').ok_or_else(|| {
            swimlane_error(line, format!("invalid Swimlane style {declaration:?}"))
        })?;
        let value = value.trim().trim_matches(['\'', '"']);
        match property.trim().to_ascii_lowercase().as_str() {
            "fill" => style.fill = Some(value.into()),
            "stroke" => style.stroke = Some(value.into()),
            "color" => style.text_color = Some(value.into()),
            "stroke-width" => style.stroke_width = Some(parse_swimlane_style_number(value, line)?),
            "stroke-dasharray" => {
                let values = value.split_whitespace()
                    .map(|value| parse_swimlane_style_number(value, line))
                    .collect::<Result<Vec<_>, _>>()?;
                if values.is_empty() || values.iter().any(|value| *value <= 0.0) {
                    return Err(swimlane_error(line, "Swimlane stroke dasharray requires positive lengths"));
                }
                style.stroke_dash = Some(values);
            }
            "font-size" => style.font_size = Some(parse_swimlane_style_number(value, line)?),
            "font-weight" => style.font_weight = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => 400,
                "bold" => 700,
                _ => value.parse::<u16>().ok().filter(|weight| (100..=900).contains(weight))
                    .ok_or_else(|| swimlane_error(line, "Swimlane font weight must be normal, bold, or 100 through 900"))?,
            }),
            "font-style" => style.font_italic = Some(match value.to_ascii_lowercase().as_str() {
                "normal" => false,
                "italic" | "oblique" => true,
                _ => return Err(swimlane_error(line, "Swimlane font style must be normal, italic, or oblique")),
            }),
            "font-family" => {
                if value.is_empty() {
                    return Err(swimlane_error(line, "Swimlane font family must not be empty"));
                }
                style.font_family = Some(value.into());
            }
            "rx" => corner_radius_x = Some(parse_swimlane_style_number(value, line)?),
            "ry" => corner_radius_y = Some(parse_swimlane_style_number(value, line)?),
            property => return Err(swimlane_error(line, format!("unsupported Swimlane style property {property:?}"))),
        }
    }
    style.corner_radius = match (corner_radius_x, corner_radius_y) {
        (Some(x), Some(y)) if (x - y).abs() > f64::EPSILON => {
            return Err(swimlane_error(line, "Swimlane rx and ry must match for backend-neutral corners"));
        }
        (Some(radius), _) | (_, Some(radius)) => Some(radius),
        (None, None) => None,
    };
    Ok(style)
}

fn parse_swimlane_style_number(value: &str, line: usize) -> Result<f64, ParseError> {
    value.strip_suffix("px").unwrap_or(value).trim().parse::<f64>().ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| swimlane_error(line, format!("invalid Swimlane style number {value:?}")))
}

fn parse_swimlane_direction(
    line: &str,
    line_number: usize,
) -> Result<DiagramDirection, ParseError> {
    match line
        .split_whitespace()
        .nth(1)
        .unwrap_or("TB")
        .to_ascii_uppercase()
        .as_str()
    {
        "TB" | "TD" => Ok(DiagramDirection::Tb),
        "BT" => Ok(DiagramDirection::Bt),
        "LR" => Ok(DiagramDirection::Lr),
        "RL" => Ok(DiagramDirection::Rl),
        _ => Err(swimlane_error(
            line_number,
            "unsupported Swimlane direction",
        )),
    }
}

fn parse_swimlane_lane(
    value: &str,
    index: usize,
    line: usize,
) -> Result<(String, DiagramLabel, Vec<String>), ParseError> {
    let (value, classes) = split_swimlane_class_decorators(value.trim());
    if let Some(open) = value.find('[') {
        let Some(label) = value[open + 1..].strip_suffix(']') else {
            return Err(swimlane_error(line, "unterminated Swimlane label"));
        };
        let id = value[..open].trim();
        if id.is_empty() || label.trim().is_empty() {
            return Err(swimlane_error(
                line,
                "Swimlane id and label must not be empty",
            ));
        }
        return Ok((id.to_string(), normalize_swimlane_label(label), classes));
    }
    if value.is_empty() {
        return Err(swimlane_error(line, "Swimlane label must not be empty"));
    }
    let label = normalize_swimlane_label(value);
    let id = if value
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        value.to_string()
    } else {
        format!("swimlane-{index}")
    };
    Ok((id, label, classes))
}

fn parse_swimlane_edge_chain(
    line: &str,
    line_number: usize,
    lane: Option<usize>,
    group: Option<usize>,
    continuation_from: Option<&[String]>,
    diagram: &mut SwimlaneDiagram,
) -> Result<Vec<String>, ParseError> {
    let Some(operator) = next_swimlane_operator(line) else {
        return Err(swimlane_error(line_number, "invalid Swimlane edge"));
    };
    let mut previous = if line[..operator.at].trim().is_empty() {
        continuation_from.map(<[String]>::to_vec).ok_or_else(|| {
            swimlane_error(line_number, "Swimlane edge continuation has no previous endpoint")
        })?
    } else {
        let first = parse_swimlane_node_group(
            &line[..operator.at],
            line_number,
            lane.map(|index| diagram.lanes[index].id.clone()),
            &mut diagram.icons,
            &mut diagram.icon_nodes,
            &mut diagram.image_nodes,
        )?;
        let previous = first.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
        for node in first {
            upsert_swimlane_node(diagram, node, lane, group);
        }
        previous
    };
    let mut remainder = &line[operator.at + operator.len..];
    let mut edge_kind = operator.kind;
    let mut start_marker = operator.start_marker;
    let mut end_marker = operator.end_marker;
    let mut inline_label = operator.label;
    let mut min_length = operator.min_length;
    let mut edge_id = operator.id;
    loop {
        let trimmed = remainder.trim_start();
        let (pipe_label, after_label) = if let Some(label_body) = trimmed.strip_prefix('|') {
            let Some(close) = label_body.find('|') else {
                return Err(swimlane_error(
                    line_number,
                    "unterminated Swimlane edge label",
                ));
            };
            (
                Some(label_body[..close].trim().to_string()),
                &label_body[close + 1..],
            )
        } else {
            (None, trimmed)
        };
        if inline_label.is_some() && pipe_label.is_some() {
            return Err(swimlane_error(line_number, "Swimlane edge has multiple labels"));
        }
        let label = inline_label.take().or(pipe_label)
            .map(|label| normalize_swimlane_label(&label));
        let next = next_swimlane_operator(after_label);
        let node_text = next.as_ref().map_or(after_label, |operator| &after_label[..operator.at]);
        let nodes = parse_swimlane_node_group(
            node_text,
            line_number,
            lane.map(|index| diagram.lanes[index].id.clone()),
            &mut diagram.icons,
            &mut diagram.icon_nodes,
            &mut diagram.image_nodes,
        )?;
        let next_ids = nodes.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
        for from in &previous {
            for to in &next_ids {
                diagram.edges.push(SwimlaneEdge {
                    id: edge_id.clone(),
                    from: from.clone(),
                    to: to.clone(),
                    label: label.clone(),
                    kind: edge_kind,
                    start_marker,
                    end_marker,
                    min_length,
                    classes: Vec::new(),
                    style: DiagramStyle::default(),
                    animate: false,
                    animation: None,
                    curve: None,
                });
            }
        }
        previous = next_ids;
        for node in nodes {
            upsert_swimlane_node(diagram, node, lane, group);
        }
        let Some(next_operator) = next else {
            break;
        };
        remainder = &after_label[next_operator.at + next_operator.len..];
        edge_kind = next_operator.kind;
        start_marker = next_operator.start_marker;
        end_marker = next_operator.end_marker;
        inline_label = next_operator.label;
        min_length = next_operator.min_length;
        edge_id = next_operator.id;
    }
    Ok(previous)
}

fn parse_swimlane_node_group(
    value: &str,
    line: usize,
    lane_id: Option<String>,
    icons: &mut BTreeMap<String, String>,
    icon_nodes: &mut BTreeMap<String, SwimlaneIconNode>,
    image_nodes: &mut BTreeMap<String, SwimlaneImageNode>,
) -> Result<Vec<SwimlaneNode>, ParseError> {
    let mut nodes = Vec::new();
    let mut start = 0;
    let mut depth = 0usize;
    for (index, character) in value.char_indices() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '&' if depth == 0 => {
                nodes.push(parse_swimlane_node(
                    &value[start..index],
                    line,
                    lane_id.clone(),
                    icons,
                    icon_nodes,
                    image_nodes,
                )?);
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    nodes.push(parse_swimlane_node(&value[start..], line, lane_id, icons, icon_nodes, image_nodes)?);
    Ok(nodes)
}

struct SwimlaneOperator {
    at: usize,
    len: usize,
    kind: SwimlaneEdgeKind,
    start_marker: EdgeMarker,
    end_marker: EdgeMarker,
    label: Option<String>,
    min_length: usize,
    id: Option<String>,
}

fn next_swimlane_operator(value: &str) -> Option<SwimlaneOperator> {
    let standard = [
        ("-...->", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::Point),
        ("-..->", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::Point),
        ("-...-", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::None),
        ("-..-", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::None),
        ("====>", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::Point),
        ("===>", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::Point),
        ("=====", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::None),
        ("====", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::None),
        ("---->", SwimlaneEdgeKind::Directed, EdgeMarker::None, EdgeMarker::Point),
        ("--->", SwimlaneEdgeKind::Directed, EdgeMarker::None, EdgeMarker::Point),
        ("-----", SwimlaneEdgeKind::Undirected, EdgeMarker::None, EdgeMarker::None),
        ("----", SwimlaneEdgeKind::Undirected, EdgeMarker::None, EdgeMarker::None),
        ("~~~", SwimlaneEdgeKind::Invisible, EdgeMarker::None, EdgeMarker::None),
        ("<-.->", SwimlaneEdgeKind::Dotted, EdgeMarker::Point, EdgeMarker::Point),
        ("<-->", SwimlaneEdgeKind::Directed, EdgeMarker::Point, EdgeMarker::Point),
        ("<==>", SwimlaneEdgeKind::Thick, EdgeMarker::Point, EdgeMarker::Point),
        ("o-.-o", SwimlaneEdgeKind::Dotted, EdgeMarker::Circle, EdgeMarker::Circle),
        ("x-.-x", SwimlaneEdgeKind::Dotted, EdgeMarker::Cross, EdgeMarker::Cross),
        ("o-.-x", SwimlaneEdgeKind::Dotted, EdgeMarker::Circle, EdgeMarker::Cross),
        ("x-.-o", SwimlaneEdgeKind::Dotted, EdgeMarker::Cross, EdgeMarker::Circle),
        ("o-.->", SwimlaneEdgeKind::Dotted, EdgeMarker::Circle, EdgeMarker::Point),
        ("x-.->", SwimlaneEdgeKind::Dotted, EdgeMarker::Cross, EdgeMarker::Point),
        ("-.-o", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::Circle),
        ("-.-x", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::Cross),
        ("o==o", SwimlaneEdgeKind::Thick, EdgeMarker::Circle, EdgeMarker::Circle),
        ("x==x", SwimlaneEdgeKind::Thick, EdgeMarker::Cross, EdgeMarker::Cross),
        ("o==x", SwimlaneEdgeKind::Thick, EdgeMarker::Circle, EdgeMarker::Cross),
        ("x==o", SwimlaneEdgeKind::Thick, EdgeMarker::Cross, EdgeMarker::Circle),
        ("o==>", SwimlaneEdgeKind::Thick, EdgeMarker::Circle, EdgeMarker::Point),
        ("x==>", SwimlaneEdgeKind::Thick, EdgeMarker::Cross, EdgeMarker::Point),
        ("==o", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::Circle),
        ("==x", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::Cross),
        ("o--o", SwimlaneEdgeKind::Undirected, EdgeMarker::Circle, EdgeMarker::Circle),
        ("x--x", SwimlaneEdgeKind::Undirected, EdgeMarker::Cross, EdgeMarker::Cross),
        ("o--x", SwimlaneEdgeKind::Undirected, EdgeMarker::Circle, EdgeMarker::Cross),
        ("x--o", SwimlaneEdgeKind::Undirected, EdgeMarker::Cross, EdgeMarker::Circle),
        ("o-->", SwimlaneEdgeKind::Directed, EdgeMarker::Circle, EdgeMarker::Point),
        ("x-->", SwimlaneEdgeKind::Directed, EdgeMarker::Cross, EdgeMarker::Point),
        ("-.->", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::Point),
        ("-.-", SwimlaneEdgeKind::Dotted, EdgeMarker::None, EdgeMarker::None),
        ("-->", SwimlaneEdgeKind::Directed, EdgeMarker::None, EdgeMarker::Point),
        ("---", SwimlaneEdgeKind::Undirected, EdgeMarker::None, EdgeMarker::None),
        ("==>", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::Point),
        ("===", SwimlaneEdgeKind::Thick, EdgeMarker::None, EdgeMarker::None),
        ("--o", SwimlaneEdgeKind::Undirected, EdgeMarker::None, EdgeMarker::Circle),
        ("--x", SwimlaneEdgeKind::Undirected, EdgeMarker::None, EdgeMarker::Cross),
    ]
    .into_iter()
    .filter_map(|(operator, kind, start_marker, end_marker)| value.find(operator).map(|at| SwimlaneOperator {
        at,
        len: operator.len(),
        kind,
        start_marker,
        end_marker,
        label: None,
        id: None,
        min_length: match operator {
            "--->" | "----" | "===>" | "====" | "-..->" | "-..-" => 2,
            "---->" | "-----" | "====>" | "=====" | "-...->" | "-...-" => 3,
            _ => 1,
        },
    }))
    .chain(long_swimlane_operator(value))
    .min_by_key(|operator| (operator.at, usize::MAX - operator.len));
    let labeled = [
        labeled_swimlane_operator_family(
            value, &["<--", "o--", "x--", "--"], '-', 2, &[">", "o", "x", ""],
            SwimlaneEdgeKind::Directed,
        ),
        labeled_swimlane_operator_family(
            value, &["<==", "o==", "x==", "=="], '=', 2, &[">", "o", "x", ""],
            SwimlaneEdgeKind::Thick,
        ),
        labeled_swimlane_operator_family(
            value, &["<-.", "o-.", "x-.", "-."], '.', 1, &["->", "-o", "-x", "-"],
            SwimlaneEdgeKind::Dotted,
        ),
    ].into_iter().flatten().min_by_key(|operator| operator.at);
    let operator = match (standard, labeled) {
        (Some(standard), Some(labeled)) if labeled.at < standard.at => Some(labeled),
        (Some(standard), _) => Some(standard),
        (None, labeled) => labeled,
    }?;
    Some(swimlane_operator_with_id(value, operator))
}

fn long_swimlane_operator(value: &str) -> Option<SwimlaneOperator> {
    let bytes = value.as_bytes();
    let mut operators = Vec::new();
    for connector_at in 0..bytes.len() {
        let (at, start_marker) = match connector_at.checked_sub(1).and_then(|index| bytes.get(index)) {
            Some(b'<') => (connector_at - 1, EdgeMarker::Point),
            Some(b'o') => (connector_at - 1, EdgeMarker::Circle),
            Some(b'x') => (connector_at - 1, EdgeMarker::Cross),
            _ => (connector_at, EdgeMarker::None),
        };
        let (repeated, kind) = match bytes[connector_at] {
            b'-' if bytes.get(connector_at + 1) == Some(&b'-') => (b'-', None),
            b'=' => (b'=', Some(SwimlaneEdgeKind::Thick)),
            b'-' if bytes.get(connector_at + 1) == Some(&b'.') => {
                let dots = bytes[connector_at + 1..].iter().take_while(|byte| **byte == b'.').count();
                let terminator = connector_at + dots + 1;
                if dots >= 2 && bytes.get(terminator) == Some(&b'-') {
                    let end_marker = swimlane_operator_marker(bytes.get(terminator + 1));
                    operators.push(SwimlaneOperator {
                        at,
                        len: terminator + 1 - at + usize::from(end_marker != EdgeMarker::None),
                        kind: SwimlaneEdgeKind::Dotted,
                        start_marker,
                        end_marker,
                        label: None,
                        min_length: dots,
                        id: None,
                    });
                }
                continue;
            }
            _ => continue,
        };
        let run = bytes[connector_at..].iter().take_while(|byte| **byte == repeated).count();
        if run < 3 {
            continue;
        }
        let end_marker = swimlane_operator_marker(bytes.get(connector_at + run));
        let marked = start_marker != EdgeMarker::None || end_marker != EdgeMarker::None;
        operators.push(SwimlaneOperator {
            at,
            len: connector_at + run - at + usize::from(end_marker != EdgeMarker::None),
            kind: kind.unwrap_or_else(|| if start_marker == EdgeMarker::Point
                || end_marker == EdgeMarker::Point {
                SwimlaneEdgeKind::Directed
            } else {
                SwimlaneEdgeKind::Undirected
            }),
            start_marker,
            end_marker,
            label: None,
            min_length: run - if marked { 1 } else { 2 },
            id: None,
        });
    }
    operators.into_iter().min_by_key(|operator| (operator.at, usize::MAX - operator.len))
}

fn swimlane_operator_marker(value: Option<&u8>) -> EdgeMarker {
    match value {
        Some(b'>') => EdgeMarker::Point,
        Some(b'o') => EdgeMarker::Circle,
        Some(b'x') => EdgeMarker::Cross,
        _ => EdgeMarker::None,
    }
}

fn swimlane_operator_with_id(value: &str, mut operator: SwimlaneOperator) -> SwimlaneOperator {
    let prefix = &value[..operator.at];
    if !prefix.ends_with('@') {
        return operator;
    }
    let token_start = prefix.rfind(char::is_whitespace).map_or(0, |index| index + 1);
    let id = &prefix[token_start..prefix.len() - 1];
    if id.is_empty() || !id.chars().all(|character|
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
    ) {
        return operator;
    }
    operator.len += operator.at - token_start;
    operator.at = token_start;
    operator.id = Some(id.to_string());
    operator
}

fn labeled_swimlane_operator_family(
    value: &str,
    starts: &[&str],
    repeated: char,
    minimum_run: usize,
    suffixes: &[&str],
    kind: SwimlaneEdgeKind,
) -> Option<SwimlaneOperator> {
    starts.iter().flat_map(|start| suffixes.iter().filter_map(|suffix|
        labeled_swimlane_operator(value, start, repeated, minimum_run, suffix, kind)
    )).min_by_key(|operator| (operator.at, usize::MAX - operator.len))
}

fn labeled_swimlane_operator(
    value: &str,
    start: &str,
    repeated: char,
    minimum_run: usize,
    suffix: &str,
    kind: SwimlaneEdgeKind,
) -> Option<SwimlaneOperator> {
    value.match_indices(start).find_map(|(at, _)| {
        let tail = &value[at + start.len()..];
        let (end_at, run) = tail.char_indices().find_map(|(end_at, character)| {
            if character != repeated {
                return None;
            }
            let run = tail[end_at..].chars().take_while(|candidate| *candidate == repeated).count();
            let suffix_at = end_at + run;
            (run >= minimum_run && tail[suffix_at..].starts_with(suffix)).then_some((end_at, run))
        })?;
        let label = tail[..end_at].trim();
        (!label.is_empty()).then(|| SwimlaneOperator {
            at,
            len: start.len() + end_at + run + suffix.len(),
            kind,
            start_marker: match start.chars().next() {
                Some('<') => EdgeMarker::Point,
                Some('o') => EdgeMarker::Circle,
                Some('x') => EdgeMarker::Cross,
                _ => EdgeMarker::None,
            },
            end_marker: match suffix.chars().last() {
                Some('o') => EdgeMarker::Circle,
                Some('x') => EdgeMarker::Cross,
                Some('>') => EdgeMarker::Point,
                _ => EdgeMarker::None,
            },
            label: Some(label.to_string()),
            min_length: run - minimum_run + 1,
            id: None,
        })
    })
}

fn parse_swimlane_node(
    value: &str,
    line: usize,
    lane_id: Option<String>,
    icons: &mut BTreeMap<String, String>,
    icon_nodes: &mut BTreeMap<String, SwimlaneIconNode>,
    image_nodes: &mut BTreeMap<String, SwimlaneImageNode>,
) -> Result<SwimlaneNode, ParseError> {
    let (value, classes) = split_swimlane_class_decorators(value.trim());
    let id_end = value
        .find(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .unwrap_or(value.len());
    let id = &value[..id_end];
    if id.is_empty() {
        return Err(swimlane_error(line, "invalid Swimlane node id"));
    }
    let suffix = value[id_end..].trim();
    let (label, shape) = if suffix.is_empty() {
        (id.to_string(), DiagramShape::RoundedRect)
    } else if suffix.starts_with("@{") {
        let ParsedSwimlaneShapeAttributes { label, shape, icon, icon_node, image_node } =
            parse_swimlane_shape_attributes(suffix, id, line)?;
        if let Some(icon) = icon {
            icons.insert(id.to_string(), icon);
        }
        if let Some(icon_node) = icon_node {
            icon_nodes.insert(id.to_string(), icon_node);
        }
        if let Some(image_node) = image_node {
            image_nodes.insert(id.to_string(), image_node);
        }
        (label, shape)
    } else if suffix.starts_with("(((") && suffix.ends_with(")))") {
        (
            suffix[3..suffix.len() - 3].to_string(),
            DiagramShape::DoubleCircle,
        )
    } else if suffix.starts_with("((") && suffix.ends_with("))") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Ellipse,
        )
    } else if suffix.starts_with("([") && suffix.ends_with("])") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Stadium,
        )
    } else if suffix.starts_with("[[") && suffix.ends_with("]]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Subroutine,
        )
    } else if suffix.starts_with("[(") && suffix.ends_with(")]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Cylinder,
        )
    } else if suffix.starts_with("[/") && suffix.ends_with("/]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::ParallelogramRight,
        )
    } else if suffix.starts_with("[/") && suffix.ends_with("\\]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Trapezoid,
        )
    } else if suffix.starts_with("[\\") && suffix.ends_with("/]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::InvertedTrapezoid,
        )
    } else if suffix.starts_with("[\\") && suffix.ends_with("\\]") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::ParallelogramLeft,
        )
    } else if suffix.starts_with('>') && suffix.ends_with(']') {
        (
            suffix[1..suffix.len() - 1].to_string(),
            DiagramShape::Asymmetric,
        )
    } else if suffix.starts_with('[') && suffix.ends_with(']') {
        (suffix[1..suffix.len() - 1].to_string(), DiagramShape::Rect)
    } else if suffix.starts_with("{{") && suffix.ends_with("}}") {
        (
            suffix[2..suffix.len() - 2].to_string(),
            DiagramShape::Hexagon,
        )
    } else if suffix.starts_with('{') && suffix.ends_with('}') {
        (
            suffix[1..suffix.len() - 1].to_string(),
            DiagramShape::Diamond,
        )
    } else if suffix.starts_with('(') && suffix.ends_with(')') {
        (
            suffix[1..suffix.len() - 1].to_string(),
            DiagramShape::RoundedRect,
        )
    } else {
        return Err(swimlane_error(
            line,
            format!("unsupported Swimlane node syntax {value:?}"),
        ));
    };
    let label = normalize_swimlane_label(&label);
    if label.trim().is_empty() && !icons.contains_key(id) && !image_nodes.contains_key(id) {
        return Err(swimlane_error(
            line,
            "Swimlane node label must not be empty",
        ));
    }
    Ok(SwimlaneNode {
        id: id.to_string(),
        label,
        lane_id,
        shape,
        classes,
        style: DiagramStyle::default(),
    })
}

struct ParsedSwimlaneShapeAttributes {
    label: String,
    shape: DiagramShape,
    icon: Option<String>,
    icon_node: Option<SwimlaneIconNode>,
    image_node: Option<SwimlaneImageNode>,
}

fn parse_swimlane_shape_attributes(
    suffix: &str,
    default_label: &str,
    line: usize,
) -> Result<ParsedSwimlaneShapeAttributes, ParseError> {
    let body = suffix.strip_prefix("@{").and_then(|value| value.strip_suffix('}'))
        .ok_or_else(|| swimlane_error(line, "unterminated Swimlane shape attributes"))?;
    let mut label = None;
    let mut shape = None;
    let mut icon = None;
    let mut image = None;
    let mut form = None;
    let mut label_position = SwimlaneLabelPosition::Bottom;
    let mut icon_height = 48.0;
    let mut image_width = None;
    let mut preserve_aspect_ratio = false;
    for field in split_mermaid_metadata_fields(body) {
        let (key, value) = field.split_once(':')
            .ok_or_else(|| swimlane_error(line, "Swimlane shape attributes require key: value"))?;
        let key = parse_mermaid_metadata_scalar(key.trim());
        let value = parse_mermaid_metadata_scalar(value.trim());
        match key.as_str() {
            "label" => label = Some(value),
            "icon" => {
                if value.trim().is_empty() {
                    return Err(swimlane_error(line, "Swimlane icon identity must not be empty"));
                }
                icon = Some(value);
            }
            "img" => {
                if value.trim().is_empty() {
                    return Err(swimlane_error(line, "Swimlane image source must not be empty"));
                }
                image = Some(value);
            }
            "form" => form = Some(match value.to_ascii_lowercase().as_str() {
                "square" => SwimlaneIconForm::Square,
                "circle" => SwimlaneIconForm::Circle,
                "rounded" => SwimlaneIconForm::Rounded,
                other => return Err(swimlane_error(line, format!("unsupported Swimlane icon form {other:?}"))),
            }),
            "pos" => label_position = match value.to_ascii_lowercase().as_str() {
                "t" => SwimlaneLabelPosition::Top,
                "b" => SwimlaneLabelPosition::Bottom,
                other => return Err(swimlane_error(line, format!("unsupported Swimlane icon label position {other:?}"))),
            },
            "h" => {
                icon_height = value.parse::<f64>().map_err(|_| swimlane_error(line, "Swimlane icon height must be a number"))?;
                if !icon_height.is_finite() || icon_height <= 0.0 {
                    return Err(swimlane_error(line, "Swimlane icon height must be positive and finite"));
                }
            }
            "w" => {
                let width = value.parse::<f64>().map_err(|_| swimlane_error(line, "Swimlane image width must be a number"))?;
                if !width.is_finite() || width <= 0.0 {
                    return Err(swimlane_error(line, "Swimlane image width must be positive and finite"));
                }
                image_width = Some(width);
            }
            "constraint" => preserve_aspect_ratio = match value.to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                other => return Err(swimlane_error(line, format!("unsupported Swimlane image constraint {other:?}"))),
            },
            "shape" => {
                shape = Some(match value.to_ascii_lowercase().as_str() {
                    "rect" | "proc" | "process" | "rectangle" | "squarerect" => DiagramShape::Rect,
                    "rounded" | "event" | "state" | "roundedrect" | "kanbanitem"
                    | "defaultmindmapnode" => DiagramShape::RoundedRect,
                    "circle" | "circ" | "mindmapcircle" => DiagramShape::Ellipse,
                    "choice" | "diam" | "decision" | "diamond" | "question" => DiagramShape::Diamond,
                    "hex" | "hexagon" | "prepare" => DiagramShape::Hexagon,
                    "hourglass" | "collate" => DiagramShape::Hourglass,
                    "tri" | "extract" | "triangle" => DiagramShape::Triangle,
                    "flip-tri" | "flipped-triangle" | "manual-file" => DiagramShape::InvertedTriangle,
                    "notch-rect" | "card" | "notched-rectangle" => DiagramShape::NotchedRect,
                    "lin-rect" | "lined-rectangle" | "lined-process" | "lin-proc" | "shaded-process" => DiagramShape::LinedRect,
                    "text" | "labelrect" => DiagramShape::TextBlock,
                    "sm-circ" | "start" | "small-circle" | "statestart" => DiagramShape::SmallCircle,
                    "fr-circ" | "stop" | "framed-circle" | "stateend" => DiagramShape::FramedCircle,
                    "fork" | "join" | "forkjoin" => DiagramShape::ForkJoin,
                    "bolt" | "com-link" | "lightning-bolt" => DiagramShape::LightningBolt,
                    "brace" | "comment" | "brace-l" => DiagramShape::CurlyBraceLeft,
                    "brace-r" => DiagramShape::CurlyBraceRight,
                    "braces" => DiagramShape::CurlyBraces,
                    "doc" | "document" => DiagramShape::Document,
                    "delay" | "half-rounded-rectangle" => DiagramShape::Delay,
                    "h-cyl" | "das" | "horizontal-cylinder" => DiagramShape::HorizontalCylinder,
                    "lin-cyl" | "disk" | "lined-cylinder" => DiagramShape::LinedCylinder,
                    "curv-trap" | "curved-trapezoid" | "display" => DiagramShape::Display,
                    "div-rect" | "div-proc" | "divided-rectangle" | "divided-process" => DiagramShape::DividedRect,
                    "rectwithtitle" | "classbox" | "erbox" | "requirementbox" => DiagramShape::TitledRect,
                    "win-pane" | "internal-storage" | "window-pane" => DiagramShape::WindowPane,
                    "f-circ" | "junction" | "filled-circle" => DiagramShape::FilledCircle,
                    "anchor" => DiagramShape::Anchor,
                    "notch-pent" | "loop-limit" | "notched-pentagon" => DiagramShape::LoopLimit,
                    "sl-rect" | "manual-input" | "sloped-rectangle" => DiagramShape::ManualInput,
                    "docs" | "documents" | "st-doc" | "stacked-document" => DiagramShape::MultiDocument,
                    "st-rect" | "procs" | "processes" | "stacked-rectangle" => DiagramShape::MultiProcess,
                    "bow-rect" | "stored-data" | "bow-tie-rectangle" => DiagramShape::StoredData,
                    "cross-circ" | "summary" | "crossed-circle" => DiagramShape::Summary,
                    "tag-doc" | "tagged-document" => DiagramShape::TaggedDocument,
                    "tag-rect" | "tagged-rectangle" | "tag-proc" | "tagged-process" => DiagramShape::TaggedProcess,
                    "flag" | "paper-tape" => DiagramShape::PaperTape,
                    "lin-doc" | "lined-document" => DiagramShape::LinedDocument,
                    "datastore" | "data-store" => DiagramShape::DataStore,
                    "cloud" => DiagramShape::Cloud,
                    "bang" => DiagramShape::Bang,
                    "stadium" | "pill" | "terminal" => DiagramShape::Stadium,
                    "lean-r" | "in-out" | "lean-right" => DiagramShape::ParallelogramRight,
                    "lean-l" | "lean-left" | "out-in" => DiagramShape::ParallelogramLeft,
                    "trap-b" | "priority" | "trapezoid" | "trapezoid-bottom" => DiagramShape::Trapezoid,
                    "trap-t" | "inv-trapezoid" | "inv_trapezoid" | "manual" | "trapezoid-top" => DiagramShape::InvertedTrapezoid,
                    "fr-rect" | "framed-rectangle" | "subproc" | "subprocess" | "subroutine" => DiagramShape::Subroutine,
                    "cyl" | "cylinder" | "database" | "db" => DiagramShape::Cylinder,
                    "dbl-circ" | "double-circle" | "doublecircle" => DiagramShape::DoubleCircle,
                    "odd" | "rect_left_inv_arrow" => DiagramShape::Asymmetric,
                    "note" => DiagramShape::Note,
                    other => return Err(swimlane_error(line, format!("unsupported Swimlane attribute shape {other:?}"))),
                });
            }
            other => return Err(swimlane_error(line, format!("unsupported Swimlane shape attribute {other:?}"))),
        }
    }
    if icon.is_some() && image.is_some() {
        return Err(swimlane_error(line, "Swimlane node cannot contain both icon and img"));
    }
    if icon.is_none() && image.is_none() && (form.is_some() || label_position != SwimlaneLabelPosition::Bottom || icon_height != 48.0 || image_width.is_some() || preserve_aspect_ratio) {
        return Err(swimlane_error(line, "Swimlane asset form, pos, w, h, and constraint require icon or img"));
    }
    if image.is_some() && form.is_some() {
        return Err(swimlane_error(line, "Swimlane image nodes do not support icon form"));
    }
    let shape = shape.or_else(|| icon.as_ref().or(image.as_ref()).map(|_| DiagramShape::RoundedRect))
        .ok_or_else(|| swimlane_error(line, "Swimlane shape attributes require shape"))?;
    let icon_node = icon.as_ref().map(|_| SwimlaneIconNode { form, label_position, height: icon_height.max(48.0) });
    let image_node = image.map(|source| SwimlaneImageNode {
        source, width: image_width, height: (icon_height != 48.0).then_some(icon_height),
        preserve_aspect_ratio, label_position,
    });
    let label = label.unwrap_or_else(|| if icon.is_some() || image_node.is_some() { String::new() } else { default_label.to_string() });
    Ok(ParsedSwimlaneShapeAttributes { label, shape, icon, icon_node, image_node })
}

fn split_swimlane_class_decorators(value: &str) -> (&str, Vec<String>) {
    let mut source = value;
    let mut classes = Vec::new();
    while let Some((head, class)) = source.rsplit_once(":::") {
        if class.is_empty() || !class.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
        }) {
            break;
        }
        classes.push(class.to_string());
        source = head;
    }
    classes.reverse();
    (source.trim_end(), classes)
}

fn collapse_swimlane_markdown_lines(source: &str) -> Result<String, ParseError> {
    let mut output = Vec::new();
    let mut pending: Option<String> = None;
    let mut start_line = 0;

    for (index, line) in source.lines().enumerate() {
        if let Some(current) = &mut pending {
            current.push_str("\\n");
            current.push_str(line.trim());
            if line.contains("`\"") {
                output.push(pending.take().expect("pending Markdown line exists"));
            }
        } else if line.contains("\"`") && !line.contains("`\"") {
            pending = Some(line.to_string());
            start_line = index + 1;
        } else {
            output.push(line.to_string());
        }
    }

    if pending.is_some() {
        return Err(ParseError {
            message: "unterminated Swimlane Markdown string".into(),
            line: start_line,
            col: 1,
        });
    }
    Ok(output.join("\n"))
}

fn normalize_swimlane_text(value: &str) -> String {
    let value = value.trim();
    let normalized = if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        value[1..value.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        value.to_string()
    };
    commonmark_parser::entities::decode_entities(&normalized)
}

fn normalize_swimlane_label(value: &str) -> DiagramLabel {
    let mut label = parse_mermaid_label(value);
    label.text = commonmark_parser::entities::decode_entities(&label.text);
    if let Some(markdown) = &mut label.markdown {
        *markdown = commonmark_parser::entities::decode_entities(markdown);
    }
    for span in &mut label.spans {
        span.text = commonmark_parser::entities::decode_entities(&span.text);
    }
    label
}

fn upsert_swimlane_node(
    diagram: &mut SwimlaneDiagram, node: SwimlaneNode, lane: Option<usize>, group: Option<usize>,
) {
    if let Some(existing) = diagram
        .nodes
        .iter_mut()
        .find(|existing| existing.id == node.id)
    {
        if existing.label.text == existing.id && node.label.text != node.id {
            existing.label = node.label;
            existing.shape = node.shape;
        }
        if existing.lane_id.is_none() {
            existing.lane_id = node.lane_id;
        }
        for class in &node.classes {
            if !existing.classes.contains(class) {
                existing.classes.push(class.clone());
            }
        }
    } else {
        diagram.nodes.push(node.clone());
    }
    if let Some(lane) = lane {
        if !diagram.lanes[lane].node_ids.contains(&node.id) {
            diagram.lanes[lane].node_ids.push(node.id.clone());
        }
    }
    if let Some(group) = group {
        if !diagram.groups[group].node_ids.contains(&node.id) {
            diagram.groups[group].node_ids.push(node.id);
        }
    }
}

fn assign_swimlane_default_lane(diagram: &mut SwimlaneDiagram) {
    const DEFAULT_LANE_ID: &str = "__swimlane_default__";

    let loose_node_ids = diagram.nodes.iter()
        .filter(|node| node.lane_id.is_none())
        .map(|node| node.id.clone())
        .collect::<Vec<_>>();
    if loose_node_ids.is_empty() {
        return;
    }
    let lane_index = diagram.lanes.iter().position(|lane| lane.id == DEFAULT_LANE_ID)
        .unwrap_or_else(|| {
            diagram.lanes.push(SwimlaneLane {
                id: DEFAULT_LANE_ID.into(),
                label: DiagramLabel::new(""),
                node_ids: Vec::new(),
                classes: Vec::new(),
                style: DiagramStyle::default(),
            });
            diagram.lanes.len() - 1
        });
    for node_id in loose_node_ids {
        if !diagram.lanes[lane_index].node_ids.contains(&node_id) {
            diagram.lanes[lane_index].node_ids.push(node_id.clone());
        }
        if let Some(node) = diagram.nodes.iter_mut().find(|node| node.id == node_id) {
            node.lane_id = Some(DEFAULT_LANE_ID.into());
        }
    }
}

fn swimlane_error(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        message: message.into(),
        line,
        col: 1,
    }
}
/// Parse Mermaid's explicit Railroad IR constructor notation.
pub fn parse_railroad(source: &str) -> Result<RailroadDiagram, ParseError> {
    let family = detect_mermaid_type(source)?;
    let config = parse_railroad_config(source)?;
    let prepared = prepare_line_grammar_source(source)?;
    if prepared.trim_start().starts_with("railroad-ebnf-beta") {
        let mut diagram = parse_railroad_ebnf_prepared(&prepared)?;
        diagram.config = config;
        return Ok(diagram);
    }
    if prepared.trim_start().starts_with("railroad-abnf-beta") {
        let mut diagram = parse_railroad_abnf_prepared(&prepared)?;
        diagram.config = config;
        return Ok(diagram);
    }
    if prepared.trim_start().starts_with("railroad-peg-beta") {
        let mut diagram = parse_railroad_peg_prepared(&prepared)?;
        diagram.config = config;
        return Ok(diagram);
    }
    if !prepared.trim_start().starts_with("railroad-beta") {
        return Err(ParseError { message: format!("Mermaid {} Railroad {:?} notation is recognized but not implemented", MERMAID_COMPATIBILITY_BASELINE, family.canonical_id()), line: 1, col: 1 });
    }
    let tokens = try_tokenize_mermaid_railroad(&prepared).map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(RAILROAD_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse railroad.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar).with_max_depth(MAX_RULE_DEPTH).parse()
        .map_err(|error| ParseError { message: error.message, line: error.token.line, col: error.token.column })?;
    let mut cursor = RailroadCursor { tokens: &tokens, index: 1 };
    let mut diagram = RailroadDiagram { title: None, accessibility_title: None, accessibility_description: None, config, rules: Vec::new() };
    while !cursor.at("EOF") {
        match cursor.name() {
            "TITLE" => diagram.title = Some(cursor.take_value()["title".len()..].trim().trim_matches('"').to_string()),
            "ACC_TITLE" => diagram.accessibility_title = Some(cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string()),
            "ACC_DESCR" => diagram.accessibility_description = Some(cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string()),
            "IDENT" => {
                let name = cursor.take_value(); cursor.expect("EQUAL")?;
                let definition = parse_railroad_expression(&mut cursor)?; cursor.expect("SEMICOLON")?;
                if diagram.rules.iter().any(|rule| rule.name == name) { return Err(cursor.error(format!("duplicate Railroad rule {name:?}"))); }
                diagram.rules.push(RailroadRule { name, definition });
            }
            other => return Err(cursor.error(format!("unexpected Railroad token {other}"))),
        }
    }
    if diagram.rules.is_empty() { return Err(ParseError { message: "Railroad diagrams require at least one rule".into(), line: 1, col: 1 }); }
    Ok(diagram)
}

fn parse_railroad_config(source: &str) -> Result<RailroadConfig, ParseError> {
    let front_matter = mermaid_front_matter_section(source, &["config", "railroad"]);
    let config_source = mermaid_directive_object(source, "railroad")
        .or(front_matter.as_deref()).unwrap_or("");
    let theme_front_matter = mermaid_front_matter_section(source, &["themeVariables"])
        .or_else(|| mermaid_front_matter_section(source, &["config", "themeVariables"]));
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .or(theme_front_matter.as_deref()).unwrap_or("");
    let value = |name: &str| {
        quadrant_directive_value(config_source, name).or_else(|| {
            config_source.lines().find_map(|line| {
                let (key, value) = line.trim().split_once(':')?;
                (key.trim() == name).then(|| value.trim().trim_matches(['\"', '\'']).to_string())
            })
        }).filter(|value| !value.is_empty())
    };
    let theme_value = |name: &str| {
        quadrant_directive_value(theme_source, name).or_else(|| {
            theme_source.lines().find_map(|line| {
                let (key, value) = line.trim().split_once(':')?;
                (key.trim() == name).then(|| value.trim().trim_matches(['\"', '\'']).to_string())
            })
        }).filter(|value| !value.is_empty())
    };
    let parse = |name: &str, default: f64| -> Result<f64, ParseError> {
        let Some(value) = value(name) else { return Ok(default); };
        let parsed = value.parse::<f64>().map_err(|_| ParseError {
            message: format!("Mermaid Railroad {name} must be a non-negative number"), line: 1, col: 1,
        })?;
        if !parsed.is_finite() || parsed < 0.0 {
            return Err(ParseError {
                message: format!("Mermaid Railroad {name} must be a non-negative number"), line: 1, col: 1,
            });
        }
        Ok(parsed)
    };
    let defaults = RailroadConfig::default();
    let parse_bool = |name: &str, default: bool| -> Result<bool, ParseError> {
        let Some(value) = value(name) else { return Ok(default); };
        match value.to_ascii_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(ParseError {
                message: format!("Mermaid Railroad {name} must be true or false"), line: 1, col: 1,
            }),
        }
    };
    let theme_string = |primary: &str, secondary: Option<&str>, default: &str| {
        theme_value(primary)
            .or_else(|| secondary.and_then(theme_value))
            .unwrap_or_else(|| default.to_string())
    };
    let theme_font_size = theme_value("fontSize")
        .and_then(|value| value.trim_end_matches("px").parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(defaults.font_size);
    let font_size = parse("fontSize", theme_font_size)?;
    if font_size <= 0.0 {
        return Err(ParseError {
            message: "Mermaid Railroad fontSize must be a positive number".into(), line: 1, col: 1,
        });
    }
    let theme_font_family = sanitize_railroad_font_family(
        Some(&theme_string("fontFamily", None, &defaults.font_family)), &defaults.font_family);
    let theme_terminal_fill = sanitize_railroad_color(
        Some(&theme_string("secondBkg", Some("secondaryColor"), &defaults.terminal_fill)), &defaults.terminal_fill);
    let theme_terminal_stroke = sanitize_railroad_color(
        Some(&theme_string("secondaryBorderColor", Some("lineColor"), &defaults.terminal_stroke)), &defaults.terminal_stroke);
    let theme_terminal_text = sanitize_railroad_color(
        Some(&theme_string("secondaryTextColor", Some("textColor"), &defaults.terminal_text_color)), &defaults.terminal_text_color);
    let theme_non_terminal_fill = sanitize_railroad_color(
        Some(&theme_string("mainBkg", Some("background"), &defaults.non_terminal_fill)), &defaults.non_terminal_fill);
    let theme_non_terminal_stroke = sanitize_railroad_color(
        Some(&theme_string("primaryBorderColor", Some("lineColor"), &defaults.non_terminal_stroke)), &defaults.non_terminal_stroke);
    let theme_non_terminal_text = sanitize_railroad_color(
        Some(&theme_string("primaryTextColor", Some("textColor"), &defaults.non_terminal_text_color)), &defaults.non_terminal_text_color);
    let theme_line = sanitize_railroad_color(
        Some(&theme_string("lineColor", None, &defaults.line_color)), &defaults.line_color);
    let theme_special_fill = sanitize_railroad_color(
        Some(&theme_string("tertiaryColor", Some("secondaryColor"), &defaults.special_fill)), &defaults.special_fill);
    let theme_special_stroke = sanitize_railroad_color(
        Some(&theme_string("tertiaryBorderColor", Some("secondaryBorderColor"), &defaults.special_stroke)), &defaults.special_stroke);
    let theme_rule_name = sanitize_railroad_color(
        Some(&theme_string("titleColor", Some("textColor"), &defaults.rule_name_color)), &defaults.rule_name_color);
    Ok(RailroadConfig {
        compact_mode: parse_bool("compactMode", defaults.compact_mode)?,
        padding: parse("padding", 10.0)?,
        vertical_separation: parse("verticalSeparation", 8.0)?,
        horizontal_separation: parse("horizontalSeparation", 10.0)?,
        arc_radius: parse("arcRadius", defaults.arc_radius)?,
        font_size,
        font_family: sanitize_railroad_font_family(value("fontFamily").as_deref(), &theme_font_family),
        terminal_fill: sanitize_railroad_color(value("terminalFill").as_deref(), &theme_terminal_fill),
        terminal_stroke: sanitize_railroad_color(value("terminalStroke").as_deref(), &theme_terminal_stroke),
        terminal_text_color: sanitize_railroad_color(value("terminalTextColor").as_deref(), &theme_terminal_text),
        non_terminal_fill: sanitize_railroad_color(value("nonTerminalFill").as_deref(), &theme_non_terminal_fill),
        non_terminal_stroke: sanitize_railroad_color(value("nonTerminalStroke").as_deref(), &theme_non_terminal_stroke),
        non_terminal_text_color: sanitize_railroad_color(value("nonTerminalTextColor").as_deref(), &theme_non_terminal_text),
        line_color: sanitize_railroad_color(value("lineColor").as_deref(), &theme_line),
        stroke_width: parse("strokeWidth", defaults.stroke_width)?,
        marker_fill: sanitize_railroad_color(value("markerFill").as_deref(), &theme_line),
        special_fill: sanitize_railroad_color(value("specialFill").as_deref(), &theme_special_fill),
        special_stroke: sanitize_railroad_color(value("specialStroke").as_deref(), &theme_special_stroke),
        rule_name_color: sanitize_railroad_color(value("ruleNameColor").as_deref(), &theme_rule_name),
        show_markers: parse_bool("showMarkers", defaults.show_markers)?,
        marker_radius: parse("markerRadius", defaults.marker_radius)?,
    })
}

fn sanitize_railroad_color(value: Option<&str>, fallback: &str) -> String {
    let Some(value) = value.map(str::trim) else { return fallback.to_string(); };
    let hex = value.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 3 | 4 | 6 | 8) && digits.chars().all(|character| character.is_ascii_hexdigit())
    });
    let named = !value.is_empty() && value.chars().all(|character| character.is_ascii_alphabetic());
    let lowercase = value.to_ascii_lowercase();
    let function = ["rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch"]
        .iter().any(|name| lowercase.strip_prefix(name).and_then(|inner| inner.strip_prefix('('))
            .and_then(|inner| inner.strip_suffix(')')).is_some_and(|inner| !inner.is_empty()
                && inner.chars().all(|character| character.is_ascii_digit()
                    || character.is_ascii_whitespace() || "%+,./-".contains(character))));
    if hex || named || function { value.to_string() } else { fallback.to_string() }
}

fn sanitize_railroad_font_family(value: Option<&str>, fallback: &str) -> String {
    let Some(value) = value.map(str::trim) else { return fallback.to_string(); };
    if !value.is_empty() && value.chars().all(|character| character.is_ascii_alphanumeric()
        || character == '_' || " \"',.-".contains(character)) {
        value.to_string()
    } else {
        fallback.to_string()
    }
}

fn parse_railroad_ebnf_prepared(source: &str) -> Result<RailroadDiagram, ParseError> {
    let tokens = try_tokenize_mermaid_railroad_ebnf(source)
        .map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(RAILROAD_EBNF_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse railroad-ebnf.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;
    let mut cursor = RailroadCursor { tokens: &tokens, index: 1 };
    let mut diagram = RailroadDiagram {
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        config: RailroadConfig::default(),
        rules: Vec::new(),
    };
    while !cursor.at("EOF") {
        match cursor.name() {
            "TITLE" => {
                let value = cursor.take_value();
                diagram.title = Some(unquote_railroad_string(value["title".len()..].trim()));
            }
            "ACC_TITLE" => {
                diagram.accessibility_title = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR" => {
                diagram.accessibility_description = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.take_value();
                let description = value
                    .split_once('{')
                    .and_then(|(_, body)| body.rsplit_once('}').map(|(body, _)| body))
                    .unwrap_or("")
                    .trim();
                diagram.accessibility_description = Some(description.to_string());
            }
            "IDENT" => {
                let name = cursor.take_value();
                if cursor.at("EQUAL") || cursor.at("DEFINE") {
                    cursor.index += 1;
                } else {
                    return Err(cursor.error("expected EBNF rule assignment"));
                }
                let definition = parse_railroad_ebnf_choice(&mut cursor)?;
                cursor.expect("SEMICOLON")?;
                if diagram.rules.iter().any(|rule| rule.name == name) {
                    return Err(cursor.error(format!("duplicate Railroad rule {name:?}")));
                }
                diagram.rules.push(RailroadRule { name, definition });
            }
            other => return Err(cursor.error(format!("unexpected Railroad EBNF token {other}"))),
        }
    }
    if diagram.rules.is_empty() {
        return Err(ParseError {
            message: "Railroad diagrams require at least one rule".into(),
            line: 1,
            col: 1,
        });
    }
    Ok(diagram)
}

fn parse_railroad_ebnf_choice(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut alternatives = vec![parse_railroad_ebnf_sequence(cursor)?];
    while cursor.at("PIPE") {
        cursor.index += 1;
        alternatives.push(parse_railroad_ebnf_sequence(cursor)?);
    }
    if alternatives.len() == 1 {
        Ok(alternatives.remove(0))
    } else {
        Ok(RailroadExpression::Choice(alternatives))
    }
}

fn parse_railroad_ebnf_sequence(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut elements = vec![parse_railroad_ebnf_term(cursor)?];
    while cursor.at("COMMA") || railroad_ebnf_primary_starts(cursor.name()) {
        if cursor.at("COMMA") {
            cursor.index += 1;
        }
        elements.push(parse_railroad_ebnf_term(cursor)?);
    }
    if elements.len() == 1 {
        Ok(elements.remove(0))
    } else {
        Ok(RailroadExpression::Sequence(elements))
    }
}

fn parse_railroad_ebnf_term(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut expression = parse_railroad_ebnf_primary(cursor)?;
    loop {
        expression = match cursor.name() {
            "QUESTION" => {
                cursor.index += 1;
                RailroadExpression::Optional(Box::new(expression))
            }
            "STAR" => {
                cursor.index += 1;
                RailroadExpression::Repetition { element: Box::new(expression), min: 0, max: None }
            }
            "PLUS" => {
                cursor.index += 1;
                RailroadExpression::Repetition { element: Box::new(expression), min: 1, max: None }
            }
            "MINUS" => {
                cursor.index += 1;
                let except = parse_railroad_ebnf_primary(cursor)?;
                RailroadExpression::Sequence(vec![
                    expression,
                    RailroadExpression::Terminal("-".into()),
                    except,
                ])
            }
            _ => break,
        };
    }
    Ok(expression)
}

fn parse_railroad_ebnf_primary(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    match cursor.name() {
        "STRING" => Ok(RailroadExpression::Terminal(unquote_railroad_string(&cursor.take_value()))),
        "IDENT" => Ok(RailroadExpression::NonTerminal(cursor.take_value())),
        "SPECIAL" => {
            let value = cursor.take_value();
            Ok(RailroadExpression::Special(value[1..value.len() - 1].trim().to_string()))
        }
        "LPAREN" | "LBRACKET" | "LBRACE" => {
            let (close, kind) = match cursor.name() {
                "LPAREN" => ("RPAREN", 0),
                "LBRACKET" => ("RBRACKET", 1),
                _ => ("RBRACE", 2),
            };
            cursor.index += 1;
            let expression = parse_railroad_ebnf_choice(cursor)?;
            cursor.expect(close)?;
            Ok(match kind {
                1 => RailroadExpression::Optional(Box::new(expression)),
                2 => RailroadExpression::Repetition { element: Box::new(expression), min: 0, max: None },
                _ => expression,
            })
        }
        _ => Err(cursor.error("expected Railroad EBNF expression")),
    }
}

fn railroad_ebnf_primary_starts(name: &str) -> bool {
    matches!(name, "STRING" | "IDENT" | "SPECIAL" | "LPAREN" | "LBRACKET" | "LBRACE")
}

fn unquote_railroad_string(raw: &str) -> String {
    let inner = raw
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(raw);
    unquote_mermaid_string(inner)
}

fn parse_railroad_abnf_prepared(source: &str) -> Result<RailroadDiagram, ParseError> {
    let tokens = try_tokenize_mermaid_railroad_abnf(source)
        .map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(RAILROAD_ABNF_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse railroad-abnf.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;
    let mut cursor = RailroadCursor { tokens: &tokens, index: 1 };
    let mut diagram = RailroadDiagram {
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        config: RailroadConfig::default(),
        rules: Vec::new(),
    };
    while !cursor.at("EOF") {
        match cursor.name() {
            "TITLE" => {
                let value = cursor.take_value();
                diagram.title = Some(unquote_railroad_string(value["title".len()..].trim()));
            }
            "ACC_TITLE" => {
                diagram.accessibility_title = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR" => {
                diagram.accessibility_description = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.take_value();
                let description = value
                    .split_once('{')
                    .and_then(|(_, body)| body.rsplit_once('}').map(|(body, _)| body))
                    .unwrap_or("")
                    .trim();
                diagram.accessibility_description = Some(description.to_string());
            }
            "RULENAME" => {
                let name = cursor.take_value();
                cursor.expect("EQUAL")?;
                let definition = parse_railroad_abnf_alternation(&mut cursor)?;
                cursor.expect("SEMICOLON")?;
                if diagram.rules.iter().any(|rule| rule.name == name) {
                    return Err(cursor.error(format!("duplicate Railroad rule {name:?}")));
                }
                diagram.rules.push(RailroadRule { name, definition });
            }
            other => return Err(cursor.error(format!("unexpected Railroad ABNF token {other}"))),
        }
    }
    if diagram.rules.is_empty() {
        return Err(ParseError {
            message: "Railroad diagrams require at least one rule".into(),
            line: 1,
            col: 1,
        });
    }
    Ok(diagram)
}

fn parse_railroad_abnf_alternation(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut alternatives = vec![parse_railroad_abnf_concatenation(cursor)?];
    while cursor.at("SLASH") {
        cursor.index += 1;
        alternatives.push(parse_railroad_abnf_concatenation(cursor)?);
    }
    if alternatives.len() == 1 {
        Ok(alternatives.remove(0))
    } else {
        Ok(RailroadExpression::Choice(alternatives))
    }
}

fn parse_railroad_abnf_concatenation(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut elements = vec![parse_railroad_abnf_element(cursor)?];
    while railroad_abnf_element_starts(cursor.name()) {
        elements.push(parse_railroad_abnf_element(cursor)?);
    }
    if elements.len() == 1 {
        Ok(elements.remove(0))
    } else {
        Ok(RailroadExpression::Sequence(elements))
    }
}

fn parse_railroad_abnf_element(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let repeat = if matches!(cursor.name(), "REPEAT" | "STAR" | "EXACT_REPEAT") {
        Some(cursor.take_value())
    } else {
        None
    };
    let expression = parse_railroad_abnf_primary(cursor)?;
    let Some(repeat) = repeat else { return Ok(expression); };
    let (min, max) = parse_railroad_abnf_repeat(&repeat, cursor)?;
    if min == 0 && max == Some(1) {
        Ok(RailroadExpression::Optional(Box::new(expression)))
    } else {
        Ok(RailroadExpression::Repetition { element: Box::new(expression), min, max })
    }
}

fn parse_railroad_abnf_repeat(
    repeat: &str,
    cursor: &RailroadCursor<'_>,
) -> Result<(usize, Option<usize>), ParseError> {
    if let Some((minimum, maximum)) = repeat.split_once('*') {
        let min = if minimum.is_empty() {
            0
        } else {
            minimum.parse().map_err(|_| cursor.error("invalid ABNF repeat minimum"))?
        };
        let max = if maximum.is_empty() {
            None
        } else {
            Some(maximum.parse().map_err(|_| cursor.error("invalid ABNF repeat maximum"))?)
        };
        if max.is_some_and(|max| min > max) {
            return Err(cursor.error("ABNF repeat minimum exceeds maximum"));
        }
        Ok((min, max))
    } else {
        let exact = repeat.parse().map_err(|_| cursor.error("invalid exact ABNF repeat"))?;
        Ok((exact, Some(exact)))
    }
}

fn parse_railroad_abnf_primary(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    match cursor.name() {
        "STRING" => Ok(RailroadExpression::Terminal(unquote_railroad_string(&cursor.take_value()))),
        "NUMVAL" => Ok(RailroadExpression::Terminal(cursor.take_value())),
        "RULENAME" => Ok(RailroadExpression::NonTerminal(cursor.take_value())),
        "LPAREN" | "LBRACKET" => {
            let optional = cursor.at("LBRACKET");
            let close = if optional { "RBRACKET" } else { "RPAREN" };
            cursor.index += 1;
            let expression = parse_railroad_abnf_alternation(cursor)?;
            cursor.expect(close)?;
            if optional {
                Ok(RailroadExpression::Optional(Box::new(expression)))
            } else {
                Ok(expression)
            }
        }
        _ => Err(cursor.error("expected Railroad ABNF expression")),
    }
}

fn railroad_abnf_element_starts(name: &str) -> bool {
    matches!(
        name,
        "REPEAT" | "STAR" | "EXACT_REPEAT" | "STRING" | "NUMVAL" | "RULENAME" | "LPAREN" | "LBRACKET"
    )
}

fn parse_railroad_peg_prepared(source: &str) -> Result<RailroadDiagram, ParseError> {
    let tokens = try_tokenize_mermaid_railroad_peg(source)
        .map_err(|message| ParseError { message, line: 1, col: 1 })?;
    let grammar = parse_parser_grammar(RAILROAD_PEG_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse railroad-peg.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;
    let mut cursor = RailroadCursor { tokens: &tokens, index: 1 };
    let mut diagram = RailroadDiagram {
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        config: RailroadConfig::default(),
        rules: Vec::new(),
    };
    while !cursor.at("EOF") {
        match cursor.name() {
            "TITLE" => {
                let value = cursor.take_value();
                diagram.title = Some(unquote_railroad_string(value["title".len()..].trim()));
            }
            "ACC_TITLE" => {
                diagram.accessibility_title = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR" => {
                diagram.accessibility_description = Some(
                    cursor.take_value().split_once(':').map_or("", |(_, value)| value).trim().to_string(),
                );
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.take_value();
                let description = value
                    .split_once('{')
                    .and_then(|(_, body)| body.rsplit_once('}').map(|(body, _)| body))
                    .unwrap_or("")
                    .trim();
                diagram.accessibility_description = Some(description.to_string());
            }
            "IDENT" => {
                let name = cursor.take_value();
                cursor.expect("ASSIGN")?;
                let definition = parse_railroad_peg_choice(&mut cursor)?;
                cursor.expect("SEMICOLON")?;
                if diagram.rules.iter().any(|rule| rule.name == name) {
                    return Err(cursor.error(format!("duplicate Railroad rule {name:?}")));
                }
                diagram.rules.push(RailroadRule { name, definition });
            }
            other => return Err(cursor.error(format!("unexpected Railroad PEG token {other}"))),
        }
    }
    if diagram.rules.is_empty() {
        return Err(ParseError {
            message: "Railroad diagrams require at least one rule".into(),
            line: 1,
            col: 1,
        });
    }
    Ok(diagram)
}

fn parse_railroad_peg_choice(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut alternatives = vec![parse_railroad_peg_sequence(cursor)?];
    while cursor.at("SLASH") {
        cursor.index += 1;
        alternatives.push(parse_railroad_peg_sequence(cursor)?);
    }
    if alternatives.len() == 1 {
        Ok(alternatives.remove(0))
    } else {
        Ok(RailroadExpression::Choice(alternatives))
    }
}

fn parse_railroad_peg_sequence(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let mut elements = vec![parse_railroad_peg_prefix(cursor)?];
    while railroad_peg_prefix_starts(cursor.name()) {
        elements.push(parse_railroad_peg_prefix(cursor)?);
    }
    if elements.len() == 1 {
        Ok(elements.remove(0))
    } else {
        Ok(RailroadExpression::Sequence(elements))
    }
}

fn parse_railroad_peg_prefix(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let operator = if cursor.at("AND") || cursor.at("NOT") {
        Some(cursor.take_value())
    } else {
        None
    };
    let expression = parse_railroad_peg_suffix(cursor)?;
    if let Some(operator) = operator {
        Ok(RailroadExpression::Special(format!(
            "{operator}{}",
            railroad_peg_expression_label(&expression)
        )))
    } else {
        Ok(expression)
    }
}

fn parse_railroad_peg_suffix(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    let expression = parse_railroad_peg_primary(cursor)?;
    match cursor.name() {
        "QUESTION" => {
            cursor.index += 1;
            Ok(RailroadExpression::Optional(Box::new(expression)))
        }
        "STAR" | "PLUS" => {
            let min = usize::from(cursor.at("PLUS"));
            cursor.index += 1;
            Ok(RailroadExpression::Repetition {
                element: Box::new(expression),
                min,
                max: None,
            })
        }
        _ => Ok(expression),
    }
}

fn parse_railroad_peg_primary(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    match cursor.name() {
        "STRING" => Ok(RailroadExpression::Terminal(unquote_railroad_string(&cursor.take_value()))),
        "IDENT" => Ok(RailroadExpression::NonTerminal(cursor.take_value())),
        "DOT" => {
            cursor.index += 1;
            Ok(RailroadExpression::Special(".".into()))
        }
        "LPAREN" => {
            cursor.index += 1;
            let expression = parse_railroad_peg_choice(cursor)?;
            cursor.expect("RPAREN")?;
            Ok(expression)
        }
        _ => Err(cursor.error("expected Railroad PEG expression")),
    }
}

fn railroad_peg_prefix_starts(name: &str) -> bool {
    matches!(name, "AND" | "NOT" | "STRING" | "IDENT" | "DOT" | "LPAREN")
}

fn railroad_peg_expression_label(expression: &RailroadExpression) -> String {
    match expression {
        RailroadExpression::Terminal(value) => format!("\"{value}\""),
        RailroadExpression::NonTerminal(name) => name.clone(),
        RailroadExpression::Special(text) => text.clone(),
        _ => "(...)".into(),
    }
}

struct RailroadCursor<'a> { tokens: &'a [Token], index: usize }
impl RailroadCursor<'_> {
    fn token(&self) -> &Token { &self.tokens[self.index.min(self.tokens.len() - 1)] }
    fn name(&self) -> &str { token_name(self.token()) }
    fn at(&self, name: &str) -> bool { self.name() == name }
    fn take_value(&mut self) -> String { let value = self.token().value.clone(); self.index += 1; value }
    fn expect(&mut self, name: &str) -> Result<(), ParseError> { if self.at(name) { self.index += 1; Ok(()) } else { Err(self.error(format!("expected {name}, found {}", self.name()))) } }
    fn error(&self, message: impl Into<String>) -> ParseError { ParseError { message: message.into(), line: self.token().line, col: self.token().column } }
}

fn parse_railroad_expression(cursor: &mut RailroadCursor<'_>) -> Result<RailroadExpression, ParseError> {
    if !cursor.at("IDENT") { return Err(cursor.error("expected Railroad constructor")); }
    let constructor = cursor.take_value(); cursor.expect("LPAREN")?;
    if matches!(constructor.as_str(), "terminal" | "nonterminal" | "special") {
        if !cursor.at("STRING") { return Err(cursor.error(format!("{constructor} requires one string argument"))); }
        let value = unquote_railroad_string(&cursor.take_value()); cursor.expect("RPAREN")?;
        return Ok(match constructor.as_str() { "terminal" => RailroadExpression::Terminal(value),
            "nonterminal" => RailroadExpression::NonTerminal(value), "special" => RailroadExpression::Special(value), _ => unreachable!() });
    }
    let mut arguments = Vec::new();
    if !cursor.at("RPAREN") { loop { arguments.push(parse_railroad_expression(cursor)?); if cursor.at("COMMA") { cursor.index += 1; } else { break; } } }
    cursor.expect("RPAREN")?;
    match constructor.as_str() {
        "sequence" if !arguments.is_empty() => Ok(RailroadExpression::Sequence(arguments)),
        "choice" if arguments.len() >= 2 => Ok(RailroadExpression::Choice(arguments)),
        "optional" if arguments.len() == 1 => Ok(RailroadExpression::Optional(Box::new(arguments.remove(0)))),
        "zeroOrMore" if arguments.len() == 1 => Ok(RailroadExpression::Repetition { element: Box::new(arguments.remove(0)), min: 0, max: None }),
        "oneOrMore" if arguments.len() == 1 => Ok(RailroadExpression::Repetition { element: Box::new(arguments.remove(0)), min: 1, max: None }),
        _ => Err(cursor.error(format!("invalid or unsupported Railroad constructor {constructor:?}"))),
    }
}

fn parse_radar_labeled_id(raw: &str, token: &Token) -> Result<(String, String), ParseError> {
    let raw = raw.trim();
    let (id, label) = if let Some(open) = raw.find('[') {
        let close = raw
            .rfind(']')
            .ok_or_else(|| token_error(token, "unterminated radar label"))?;
        if !raw[close + 1..].trim().is_empty() {
            return Err(token_error(token, "unexpected text after radar label"));
        }
        (
            raw[..open].trim(),
            unquote_mermaid_string(raw[open + 1..close].trim()),
        )
    } else {
        (raw, raw.to_string())
    };
    if id.is_empty()
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
    {
        return Err(token_error(
            token,
            format!("invalid radar identifier {id:?}"),
        ));
    }
    Ok((id.to_string(), label))
}

fn parse_radar_number(raw: &str, token: &Token) -> Result<f64, ParseError> {
    let value = raw
        .trim()
        .parse::<f64>()
        .map_err(|_| token_error(token, format!("invalid radar value {raw:?}")))?;
    if !value.is_finite() {
        return Err(token_error(token, "radar values must be finite"));
    }
    Ok(value)
}

fn parse_radar_config(source: &str) -> RadarConfig {
    let front_matter = mermaid_front_matter_section(source, &["config", "radar"]);
    let radar_source = mermaid_directive_object(source, "radar")
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = |key| {
        quadrant_directive_value(radar_source, key).or_else(|| {
            radar_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key).then(|| value.trim().to_string())
            })
        })
    };
    let positive = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let non_negative = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    let finite = |key| {
        value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    let theme_root_front = mermaid_front_matter_section(source, &["themeVariables"]);
    let theme_root = mermaid_directive_object(source, "themeVariables")
        .or(theme_root_front.as_deref())
        .unwrap_or("");
    let theme_front = mermaid_front_matter_section(source, &["themeVariables", "radar"]);
    let theme_source = mermaid_directive_object(theme_root, "radar")
        .or(theme_front.as_deref())
        .unwrap_or("");
    let theme_value = |key: &str| {
        quadrant_directive_value(theme_source, key).or_else(|| {
            theme_source.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key)
                    .then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    let theme_number = |key| {
        theme_value(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    let opacity = |key| theme_number(key).filter(|value| *value <= 1.0);
    let root_value = |key: &str| {
        quadrant_directive_value(theme_root, key).or_else(|| {
            theme_root.lines().find_map(|line| {
                let (name, value) = line.trim().split_once(':')?;
                (name.trim() == key)
                    .then(|| value.trim().trim_matches(['"', '\'']).to_string())
            })
        })
    };
    RadarConfig {
        width: positive("width"),
        height: positive("height"),
        margin_top: non_negative("marginTop"),
        margin_bottom: non_negative("marginBottom"),
        margin_left: non_negative("marginLeft"),
        margin_right: non_negative("marginRight"),
        axis_scale_factor: positive("axisScaleFactor"),
        axis_label_factor: positive("axisLabelFactor"),
        curve_tension: finite("curveTension"),
        axis_color: theme_value("axisColor"),
        axis_stroke_width: theme_number("axisStrokeWidth"),
        axis_label_font_size: theme_number("axisLabelFontSize"),
        curve_opacity: opacity("curveOpacity"),
        curve_stroke_width: theme_number("curveStrokeWidth"),
        graticule_color: theme_value("graticuleColor"),
        graticule_stroke_width: theme_number("graticuleStrokeWidth"),
        graticule_opacity: opacity("graticuleOpacity"),
        legend_font_size: theme_number("legendFontSize"),
        series_colors: {
            let colors = (0..12)
                .map(|index| root_value(&format!("cScale{index}")))
                .collect::<Vec<_>>();
            colors
                .iter()
                .rposition(Option::is_some)
                .map_or_else(Vec::new, |last| {
                    colors[..=last]
                        .iter()
                        .map(|color| color.clone().unwrap_or_default())
                        .collect()
                })
        },
        ..RadarConfig::default()
    }
}

fn parse_radar_curve_specs<'a>(
    raw: &'a str,
    token: &Token,
) -> Result<Vec<(&'a str, &'a str)>, ParseError> {
    let mut remainder = raw["curve".len()..].trim();
    let mut curves = Vec::new();
    loop {
        let open = remainder
            .find('{')
            .ok_or_else(|| token_error(token, "radar curve requires entries"))?;
        let close = remainder[open + 1..]
            .find('}')
            .map(|index| open + 1 + index)
            .ok_or_else(|| token_error(token, "unterminated radar curve entries"))?;
        curves.push((
            remainder[..open].trim(),
            remainder[open + 1..close].trim(),
        ));
        remainder = remainder[close + 1..].trim();
        if remainder.is_empty() {
            return Ok(curves);
        }
        remainder = remainder
            .strip_prefix(',')
            .ok_or_else(|| token_error(token, "expected ',' between radar curves"))?
            .trim_start();
    }
}

fn parse_radar_curve(
    curve: &str,
    body: &str,
    axis_ids: &[String],
    token: &Token,
) -> Result<ChartSeries, ParseError> {
    let (id, label) = parse_radar_labeled_id(curve, token)?;
    let entries = body
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>();
    if entries.is_empty() {
        return Err(token_error(token, "radar curves require entries"));
    }
    let detailed = entries
        .iter()
        .any(|entry| entry.contains(':') || entry.split_whitespace().count() == 2);
    let values = if detailed {
        let mut by_axis = HashMap::<String, f64>::new();
        for entry in entries {
            let parts = entry
                .split_once(':')
                .map(|(axis, value)| (axis.trim(), value.trim()))
                .or_else(|| {
                    let mut parts = entry.split_whitespace();
                    Some((parts.next()?, parts.next()?))
                })
                .ok_or_else(|| {
                    token_error(token, "cannot mix positional and keyed radar entries")
                })?;
            if !axis_ids.iter().any(|axis| axis == parts.0) {
                return Err(token_error(
                    token,
                    format!("unknown radar axis {:?}", parts.0),
                ));
            }
            if by_axis
                .insert(parts.0.to_string(), parse_radar_number(parts.1, token)?)
                .is_some()
            {
                return Err(token_error(
                    token,
                    format!("duplicate radar entry for {:?}", parts.0),
                ));
            }
        }
        axis_ids
            .iter()
            .map(|axis| {
                by_axis.get(axis).copied().ok_or_else(|| {
                    token_error(token, format!("missing radar entry for {axis:?}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        entries
            .iter()
            .map(|entry| parse_radar_number(entry, token))
            .collect::<Result<Vec<_>, _>>()?
    };
    if values.len() != axis_ids.len() {
        return Err(token_error(
            token,
            format!(
                "radar curve {id:?} has {} values for {} axes",
                values.len(),
                axis_ids.len()
            ),
        ));
    }
    Ok(ChartSeries {
        kind: SeriesKind::Line,
        label: Some(label),
        data: values
            .into_iter()
            .map(|value| ChartDataPoint { value, label: None })
            .collect(),
    })
}

/// Parse the Mermaid 11.16.1 radar axes-and-curves subset into chart IR.
pub fn parse_radar(source: &str) -> Result<ChartDiagram, ParseError> {
    let prepared = prepare_line_grammar_source(source)?;
    let tokens = try_tokenize_mermaid_radar(&prepared).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let grammar = parse_parser_grammar(RADAR_PARSER_GRAMMAR_SOURCE)
        .unwrap_or_else(|error| panic!("Failed to parse radar.grammar: {error}"));
    GrammarParser::new(tokens.clone(), grammar)
        .with_max_depth(MAX_RULE_DEPTH)
        .parse()
        .map_err(|error| ParseError {
            message: error.message,
            line: error.token.line,
            col: error.token.column,
        })?;

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut axis_ids = Vec::<String>::new();
    let mut axis_labels = Vec::<String>::new();
    let mut series = Vec::<ChartSeries>::new();
    let mut radar_config = parse_radar_config(source);

    for token in &tokens {
        match token_name(token) {
            "TITLE_STATEMENT" => {
                title = Some(unquote_mermaid_string(token.value["title".len()..].trim()));
            }
            "ACC_TITLE_STATEMENT" => {
                accessibility_title = Some(xychart_metadata_value(token));
            }
            "ACC_DESCR_STATEMENT" => {
                accessibility_description = Some(xychart_metadata_value(token));
            }
            "ACC_DESCR_BLOCK" => {
                let open = token.value.find('{').expect("grammar requires '{'");
                let close = token.value.rfind('}').expect("grammar requires '}'");
                accessibility_description = Some(token.value[open + 1..close].trim().to_string());
            }
            "AXIS_STATEMENT" => {
                for axis in token.value["axis".len()..].split(',') {
                    let (id, label) = parse_radar_labeled_id(axis, token)?;
                    if axis_ids.contains(&id) {
                        return Err(token_error(token, format!("duplicate radar axis {id:?}")));
                    }
                    axis_ids.push(id);
                    axis_labels.push(label);
                }
            }
            "CURVE_STATEMENT" => {
                if axis_ids.is_empty() {
                    return Err(token_error(token, "radar curves require declared axes"));
                }
                for (curve, body) in parse_radar_curve_specs(&token.value, token)? {
                    series.push(parse_radar_curve(curve, body, &axis_ids, token)?);
                }
            }
            "OPTION_STATEMENT" => {
                for option in token.value.split(',') {
                    let mut parts = option.split_whitespace();
                    let name = parts.next().expect("grammar requires option name");
                    let value = parts.next().expect("grammar requires option value");
                    match name.to_ascii_lowercase().as_str() {
                        "showlegend" => {
                            radar_config.show_legend = value.eq_ignore_ascii_case("true")
                        }
                        "ticks" => {
                            let parsed = parse_radar_number(value, token)?;
                            if parsed <= 0.0 {
                                return Err(token_error(token, "radar ticks must be positive"));
                            }
                            radar_config.ticks = parsed;
                        }
                        "min" => radar_config.min = parse_radar_number(value, token)?,
                        "max" => radar_config.max = Some(parse_radar_number(value, token)?),
                        "graticule" => {
                            radar_config.graticule = if value.eq_ignore_ascii_case("polygon") {
                                RadarGraticule::Polygon
                            } else {
                                RadarGraticule::Circle
                            };
                        }
                        _ => unreachable!("grammar restricts radar option names"),
                    }
                }
            }
            _ => {}
        }
    }

    if axis_ids.is_empty() {
        return Err(ParseError {
            message: "radar diagrams require at least one axis".into(),
            line: 1,
            col: 1,
        });
    }
    let maximum = series
        .iter()
        .flat_map(|plot| plot.data.iter().map(|point| point.value))
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let resolved_maximum = radar_config.max.unwrap_or(maximum);
    if resolved_maximum <= radar_config.min {
        return Err(ParseError {
            message: "radar max must be greater than min".into(),
            line: 1,
            col: 1,
        });
    }
    Ok(ChartDiagram {
        title,
        accessibility_title,
        accessibility_description,
        kind: ChartKind::Radar,
        show_data: false,
        x_axis: Some(Axis {
            kind: AxisKind::Categorical,
            title: None,
            categories: axis_labels,
            min: 0.0,
            max: axis_ids.len() as f64,
        }),
        y_axis: Some(Axis {
            kind: AxisKind::Numeric,
            title: None,
            categories: Vec::new(),
            min: radar_config.min,
            max: resolved_maximum,
        }),
        series,
        slices: vec![],
        sankey_nodes: vec![],
        flows: vec![],
        quadrant_labels: [None, None, None, None],
        quadrant_points: vec![],
        quadrant_config: QuadrantConfig::default(),
        xy_config: XyChartConfig::default(),
        radar_config,
        orientation: ChartOrientation::Vertical,
    })
}


// ── xychart-beta parser ───────────────────────────────────────────────────

/// Parse a Mermaid `xychart-beta` block into a `ChartDiagram`.
///
/// Handles:
/// ```text
/// xychart-beta
///   title "Q1 Sales"
///   x-axis [Jan, Feb, Mar]
///   y-axis 0 --> 100
///   bar [40, 60, 45]
///   line [35, 55, 48]
/// ```
pub fn parse_xychart(source: &str) -> Result<ChartDiagram, ParseError> {
    parse_mermaid_xychart_ast(source)?;
    let xy_config = parse_xychart_config(source);
    let tokens = try_tokenize_mermaid_xychart(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let mut cursor = TokenCursor::new(tokens);
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected xychart header"))?;

    let mut title: Option<String> = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut orientation = xy_config
        .chart_orientation
        .clone()
        .unwrap_or(ChartOrientation::Vertical);
    if let Some(token) = cursor.consume_if("ORIENTATION") {
        orientation = if token.value.eq_ignore_ascii_case("horizontal") {
            ChartOrientation::Horizontal
        } else {
            ChartOrientation::Vertical
        };
    }
    cursor.skip_terminators();

    let mut x_axis = None;
    let mut y_axis = None;
    let mut series: Vec<ChartSeries> = Vec::new();

    while !cursor.at_eof() {
        let token = cursor.advance().clone();
        match token_name(&token) {
            "ACC_TITLE_STATEMENT" => {
                accessibility_title = Some(xychart_metadata_value(&token));
            }
            "ACC_DESCR_STATEMENT" => {
                accessibility_description = Some(xychart_metadata_value(&token));
            }
            "ACC_DESCR_BLOCK" => {
                let open = token.value.find('{').expect("grammar requires '{'");
                let close = token.value.rfind('}').expect("grammar requires '}'");
                accessibility_description = Some(token.value[open + 1..close].trim().to_string());
            }
            "TITLE_STATEMENT" => {
                title = Some(unquote_mermaid_string(token.value["title".len()..].trim()));
            }
            "X_AXIS_STATEMENT" => {
                x_axis = Some(parse_xychart_axis(&token, true)?);
            }
            "Y_AXIS_STATEMENT" => {
                y_axis = Some(parse_xychart_axis(&token, false)?);
            }
            "BAR_STATEMENT" => series.push(parse_xychart_series(&token, SeriesKind::Bar)?),
            "LINE_STATEMENT" => series.push(parse_xychart_series(&token, SeriesKind::Line)?),
            "NEWLINE" | "SEMICOLON" => {}
            other => {
                return Err(token_error(
                    &token,
                    format!("unexpected XY-chart token {other}"),
                ))
            }
        }
    }

    let point_count = series
        .iter()
        .map(|series| series.data.len())
        .max()
        .unwrap_or(0);
    match x_axis.as_mut() {
        Some(axis) if axis.kind == AxisKind::Categorical && !axis.categories.is_empty() => {
            for plot in &mut series {
                plot.data.truncate(axis.categories.len());
            }
        }
        Some(axis) if axis.kind == AxisKind::Categorical && point_count > 0 => {
            axis.kind = AxisKind::Numeric;
            axis.min = 1.0;
            axis.max = point_count as f64;
        }
        None if point_count > 0 => {
            x_axis = Some(Axis {
                kind: AxisKind::Numeric,
                title: None,
                categories: vec![],
                min: 1.0,
                max: point_count as f64,
            });
        }
        _ => {}
    }

    if y_axis.is_none() {
        y_axis = Some(Axis {
            kind: AxisKind::Numeric,
            title: None,
            categories: vec![],
            min: 0.0,
            max: 0.0,
        });
    }

    Ok(ChartDiagram {
        title,
        accessibility_title,
        accessibility_description,
        kind: ChartKind::Xy,
        show_data: false,
        x_axis,
        y_axis,
        series,
        slices: vec![],
        sankey_nodes: vec![],
        flows: vec![],
        quadrant_labels: [None, None, None, None],
        quadrant_points: vec![],
        quadrant_config: QuadrantConfig::default(),
        xy_config,
        radar_config: RadarConfig::default(),
        orientation,
    })
}

fn xychart_metadata_value(token: &Token) -> String {
    token
        .value
        .split_once(':')
        .expect("metadata token requires ':'")
        .1
        .trim()
        .to_string()
}

fn parse_xychart_config(source: &str) -> XyChartConfig {
    let chart_source = mermaid_directive_object(source, "xyChart").unwrap_or(source);
    let theme_source = mermaid_directive_object(source, "themeVariables")
        .and_then(|theme| mermaid_directive_object(theme, "xyChart"))
        .unwrap_or(source);
    let positive_number = |key| {
        quadrant_directive_value(chart_source, key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| *value > 0.0)
    };
    let non_negative_number = |key| {
        quadrant_directive_value(chart_source, key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| *value >= 0.0)
    };
    let boolean = |key| {
        quadrant_directive_value(chart_source, key).and_then(|value| {
            match value.to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }
        })
    };

    let mut config = XyChartConfig {
        background_color: quadrant_directive_value(theme_source, "backgroundColor"),
        title_color: quadrant_directive_value(theme_source, "titleColor"),
        plot_color_palette: quadrant_directive_value(theme_source, "plotColorPalette").and_then(
            |palette| {
                let colors: Vec<String> = palette
                    .split(',')
                    .map(str::trim)
                    .filter(|color| !color.is_empty())
                    .map(str::to_string)
                    .collect();
                (!colors.is_empty()).then_some(colors)
            },
        ),
        width: positive_number("width"),
        height: positive_number("height"),
        chart_orientation: quadrant_directive_value(chart_source, "chartOrientation").and_then(
            |value| match value.to_ascii_lowercase().as_str() {
                "horizontal" => Some(ChartOrientation::Horizontal),
                "vertical" => Some(ChartOrientation::Vertical),
                _ => None,
            },
        ),
        plot_reserved_space_percent: positive_number("plotReservedSpacePercent")
            .filter(|value| *value >= 30.0),
        title_font_size: positive_number("titleFontSize"),
        title_padding: non_negative_number("titlePadding"),
        show_title: boolean("showTitle"),
        show_legend: boolean("showLegend"),
        legend_font_size: positive_number("legendFontSize"),
        legend_padding: non_negative_number("legendPadding"),
        show_data_label: boolean("showDataLabel"),
        show_data_label_outside_bar: boolean("showDataLabelOutsideBar"),
        data_label_color: quadrant_directive_value(theme_source, "dataLabelColor"),
        x_axis: parse_xychart_axis_config(chart_source, "xAxis"),
        y_axis: parse_xychart_axis_config(chart_source, "yAxis"),
    };
    config.x_axis.label_color = quadrant_directive_value(theme_source, "xAxisLabelColor");
    config.x_axis.title_color = quadrant_directive_value(theme_source, "xAxisTitleColor");
    config.x_axis.tick_color = quadrant_directive_value(theme_source, "xAxisTickColor");
    config.x_axis.axis_line_color = quadrant_directive_value(theme_source, "xAxisLineColor");
    config.y_axis.label_color = quadrant_directive_value(theme_source, "yAxisLabelColor");
    config.y_axis.title_color = quadrant_directive_value(theme_source, "yAxisTitleColor");
    config.y_axis.tick_color = quadrant_directive_value(theme_source, "yAxisTickColor");
    config.y_axis.axis_line_color = quadrant_directive_value(theme_source, "yAxisLineColor");
    config
}

fn parse_xychart_axis_config(source: &str, key: &str) -> XyAxisConfig {
    let Some(axis_source) = mermaid_directive_object(source, key) else {
        return XyAxisConfig::default();
    };
    let number = |key| {
        quadrant_directive_value(axis_source, key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| *value >= 0.0)
    };
    let boolean = |key| {
        quadrant_directive_value(axis_source, key).and_then(|value| {
            match value.to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            }
        })
    };
    XyAxisConfig {
        show_label: boolean("showLabel"),
        label_font_size: number("labelFontSize").filter(|value| *value > 0.0),
        label_padding: number("labelPadding"),
        label_rotation: quadrant_directive_value(axis_source, "labelRotation")
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| (-90.0..=90.0).contains(value)),
        label_color: None,
        show_title: boolean("showTitle"),
        title_font_size: number("titleFontSize").filter(|value| *value > 0.0),
        title_padding: number("titlePadding"),
        title_color: None,
        show_tick: boolean("showTick"),
        tick_length: number("tickLength"),
        tick_width: number("tickWidth").filter(|value| *value > 0.0),
        tick_color: None,
        show_axis_line: boolean("showAxisLine"),
        axis_line_width: number("axisLineWidth").filter(|value| *value > 0.0),
        axis_line_color: None,
    }
}

fn parse_xychart_axis(token: &Token, is_x: bool) -> Result<Axis, ParseError> {
    let keyword_len = "x-axis".len();
    let rest = token.value[keyword_len..].trim();
    if let Some((open, close)) = xychart_bracket_bounds(token, rest)? {
        if !is_x {
            return Err(token_error(
                token,
                "Mermaid XY y-axis cannot be categorical",
            ));
        }
        if !rest[close + 1..].trim().is_empty() {
            return Err(token_error(
                token,
                "unexpected content after axis categories",
            ));
        }
        let categories = parse_bracket_list(&rest[open..=close]);
        if categories.is_empty() {
            return Err(token_error(token, "XY-chart categories cannot be empty"));
        }
        return Ok(Axis {
            kind: AxisKind::Categorical,
            title: xychart_optional_text(&rest[..open]),
            categories,
            min: 0.0,
            max: 0.0,
        });
    }

    if let Some((left, right)) = rest.split_once("-->") {
        let (title, min_text) = xychart_title_and_number(left);
        let max_text = right.trim();
        let min = min_text
            .parse::<f64>()
            .map_err(|_| token_error(token, "invalid XY-chart axis minimum"))?;
        let max = max_text
            .parse::<f64>()
            .map_err(|_| token_error(token, "invalid XY-chart axis maximum"))?;
        return Ok(Axis {
            kind: AxisKind::Numeric,
            title,
            categories: vec![],
            min,
            max,
        });
    }

    Ok(Axis {
        kind: if is_x {
            AxisKind::Categorical
        } else {
            AxisKind::Numeric
        },
        title: xychart_optional_text(rest),
        categories: vec![],
        min: 0.0,
        max: 0.0,
    })
}

fn xychart_title_and_number(value: &str) -> (Option<String>, &str) {
    let value = value.trim();
    let Some(split) = value.rfind(char::is_whitespace) else {
        return (None, value);
    };
    let title = xychart_optional_text(&value[..split]);
    (title, value[split..].trim())
}

fn xychart_optional_text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| unquote_mermaid_string(value))
}

fn parse_xychart_series(token: &Token, kind: SeriesKind) -> Result<ChartSeries, ParseError> {
    let keyword_len = match kind {
        SeriesKind::Bar => "bar".len(),
        SeriesKind::Line => "line".len(),
    };
    let rest = token.value[keyword_len..].trim();
    let (open, close) =
        xychart_bracket_bounds(token, rest)?.ok_or_else(|| token_error(token, "expected '['"))?;
    if !rest[close + 1..].trim().is_empty() {
        return Err(token_error(token, "unexpected content after XY-chart data"));
    }
    let data = parse_xychart_data_points(token, &rest[open + 1..close])?;
    if data.is_empty() {
        return Err(token_error(token, "XY-chart series cannot be empty"));
    }
    Ok(ChartSeries {
        kind,
        label: xychart_optional_text(&rest[..open]),
        data,
    })
}

fn xychart_bracket_bounds(
    token: &Token,
    source: &str,
) -> Result<Option<(usize, usize)>, ParseError> {
    let mut quoted = false;
    let mut open = None;
    let mut close = None;
    for (index, ch) in source.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '[' if !quoted && open.is_some() => {
                return Err(token_error(token, "unexpected '['"));
            }
            '[' if !quoted => open = Some(index),
            ']' if !quoted && close.is_some() => {
                return Err(token_error(token, "unexpected ']'"));
            }
            ']' if !quoted => close = Some(index),
            _ => {}
        }
    }
    if quoted {
        return Err(token_error(token, "unterminated XY-chart string"));
    }
    match (open, close) {
        (None, None) => Ok(None),
        (Some(_), None) => Err(token_error(token, "expected ']'")),
        (None, Some(_)) => Err(token_error(token, "unexpected ']'")),
        (Some(open), Some(close)) if open < close => Ok(Some((open, close))),
        _ => Err(token_error(token, "unexpected ']' before '['")),
    }
}

fn parse_xychart_data_points(
    token: &Token,
    source: &str,
) -> Result<Vec<ChartDataPoint>, ParseError> {
    let mut points = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (index, ch) in source.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                points.push(parse_xychart_data_point(token, &source[start..index])?);
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    if quoted {
        return Err(token_error(token, "unterminated XY-chart point label"));
    }
    points.push(parse_xychart_data_point(token, &source[start..])?);
    Ok(points)
}

fn parse_xychart_data_point(token: &Token, source: &str) -> Result<ChartDataPoint, ParseError> {
    let source = source.trim();
    if source.is_empty() {
        return Err(token_error(token, "XY-chart data point cannot be empty"));
    }
    let number_end = source
        .find(|ch: char| ch.is_whitespace() || ch == '"')
        .unwrap_or(source.len());
    let number = &source[..number_end];
    let value = number
        .parse::<f64>()
        .map_err(|_| token_error(token, format!("invalid XY-chart data point {number:?}")))?;
    let remainder = source[number_end..].trim();
    let label = if remainder.is_empty() {
        None
    } else if let Some(quoted_label) = remainder.strip_prefix('"') {
        let close = quoted_label
            .find('"')
            .ok_or_else(|| token_error(token, "unterminated XY-chart point label"))?;
        if !quoted_label[close + 1..].trim().is_empty() {
            return Err(token_error(
                token,
                "unexpected content after XY-chart point label",
            ));
        }
        Some(quoted_label[..close].to_string())
    } else {
        return Err(token_error(token, "invalid XY-chart point label"));
    };
    Ok(ChartDataPoint { value, label })
}

/// Parse the grammar-backed native subset of Mermaid `quadrantChart`.
#[derive(Clone, Debug, Default)]
struct QuadrantPointStyle {
    radius: Option<f64>,
    color: Option<String>,
    stroke_color: Option<String>,
    stroke_width: Option<f64>,
}

impl QuadrantPointStyle {
    fn overlay(&mut self, other: &Self) {
        if other.radius.is_some() {
            self.radius = other.radius;
        }
        if other.color.is_some() {
            self.color.clone_from(&other.color);
        }
        if other.stroke_color.is_some() {
            self.stroke_color.clone_from(&other.stroke_color);
        }
        if other.stroke_width.is_some() {
            self.stroke_width = other.stroke_width;
        }
    }
}

fn parse_quadrant_point_style(raw: &str, token: &Token) -> Result<QuadrantPointStyle, ParseError> {
    let mut style = QuadrantPointStyle::default();
    for declaration in raw
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let (property, value) = declaration.split_once(':').ok_or_else(|| {
            token_error(
                token,
                format!("invalid quadrant point style {declaration:?}"),
            )
        })?;
        let property = property.trim();
        let value = value.trim();
        let digits = |raw: &str| !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit());
        let hex_color = |raw: &str| {
            let digits = raw.strip_prefix('#').unwrap_or(raw);
            matches!(digits.len(), 3 | 6) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
        };
        match property {
            "radius" => {
                if !digits(value) {
                    return Err(token_error(token, "invalid quadrant point radius"));
                }
                style.radius = Some(value.parse().expect("validated decimal radius"));
            }
            "color" => {
                if !hex_color(value) {
                    return Err(token_error(token, "invalid quadrant point color"));
                }
                style.color = Some(value.to_string());
            }
            "stroke-color" => {
                if !hex_color(value) {
                    return Err(token_error(token, "invalid quadrant point stroke color"));
                }
                style.stroke_color = Some(value.to_string());
            }
            "stroke-width" => {
                let Some(pixels) = value.strip_suffix("px") else {
                    return Err(token_error(token, "invalid quadrant point stroke width"));
                };
                if !digits(pixels) {
                    return Err(token_error(token, "invalid quadrant point stroke width"));
                }
                style.stroke_width = Some(pixels.parse().expect("validated pixel width"));
            }
            _ => {
                return Err(token_error(
                    token,
                    format!("unsupported quadrant point style {property:?}"),
                ))
            }
        }
    }
    Ok(style)
}

pub fn parse_quadrant_chart(source: &str) -> Result<ChartDiagram, ParseError> {
    let quadrant_config = parse_quadrant_config(source);
    let preprocessed = preprocess_mermaid_source(source)?;
    let source = preprocessed.source.as_str();
    parse_mermaid_quadrant_ast(source)?;

    let tokens = try_tokenize_mermaid_quadrant(source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let mut cursor = TokenCursor::new(tokens);
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected quadrantChart header"))?;
    cursor.skip_terminators();

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut x_labels = Vec::new();
    let mut y_labels = Vec::new();
    let mut quadrant_labels: [Option<String>; 4] = [None, None, None, None];
    let mut point_classes: HashMap<String, QuadrantPointStyle> = HashMap::new();
    let mut pending_points = Vec::new();

    while !cursor.at_eof() {
        let token = cursor.advance().clone();
        match token_name(&token) {
            "ACC_TITLE_STATEMENT" => {
                accessibility_title = Some(
                    token
                        .value
                        .split_once(':')
                        .expect("token grammar requires ':'")
                        .1
                        .trim()
                        .to_string(),
                );
            }
            "ACC_DESCR_STATEMENT" => {
                accessibility_description = Some(
                    token
                        .value
                        .split_once(':')
                        .expect("token grammar requires ':'")
                        .1
                        .trim()
                        .to_string(),
                );
            }
            "ACC_DESCR_BLOCK" => {
                let open = token.value.find('{').expect("token grammar requires '{'");
                let close = token.value.rfind('}').expect("token grammar requires '}'");
                accessibility_description = Some(token.value[open + 1..close].trim().to_string());
            }
            "TITLE_STATEMENT" => {
                title = Some(token.value["title".len()..].trim().to_string());
            }
            "AXIS_STATEMENT" => {
                let is_x = token.value[..6].eq_ignore_ascii_case("x-axis");
                let value = token.value[6..].trim();
                let has_dangling_arrow = quadrant_axis_has_dangling_arrow(value);
                let mut labels = split_quadrant_axis_labels(value)
                    .into_iter()
                    .map(|part| unquote_mermaid_string(part.trim()))
                    .collect::<Vec<_>>();
                labels.retain(|label| !label.is_empty());
                if has_dangling_arrow {
                    if let Some(label) = labels.first_mut() {
                        label.push_str(" ⟶ ");
                    }
                }
                if is_x {
                    x_labels = labels;
                } else {
                    y_labels = labels;
                }
            }
            "QUADRANT_STATEMENT" => {
                let index = token.value.as_bytes()[9] as usize - b'1' as usize;
                let label = token.value[10..].trim();
                quadrant_labels[index] = Some(unquote_mermaid_string(label));
            }
            "CLASSDEF_STATEMENT" => {
                let rest = token.value["classDef".len()..].trim();
                let (name, declarations) =
                    rest.split_once(char::is_whitespace).ok_or_else(|| {
                        token_error(&token, "expected class name and quadrant point styles")
                    })?;
                point_classes.insert(
                    name.to_string(),
                    parse_quadrant_point_style(declarations, &token)?,
                );
            }
            "POINT_STATEMENT" => {
                let open = token.value.rfind('[').ok_or_else(|| {
                    token_error(&token, "expected '[' before quadrant point coordinates")
                })?;
                let close = token.value.rfind(']').ok_or_else(|| {
                    token_error(&token, "expected ']' after quadrant point coordinates")
                })?;
                let point_ref = token.value[..open]
                    .trim()
                    .strip_suffix(':')
                    .map(str::trim)
                    .ok_or_else(|| token_error(&token, "expected ':' before quadrant point"))?;
                let (label, class_name) = point_ref
                    .split_once(":::")
                    .map(|(label, class_name)| (label.trim(), Some(class_name.trim().to_string())))
                    .unwrap_or((point_ref, None));
                let coordinates = token.value[open + 1..close]
                    .split(',')
                    .map(str::trim)
                    .collect::<Vec<_>>();
                let [x, y] = coordinates.as_slice() else {
                    return Err(token_error(
                        &token,
                        "expected two quadrant point coordinates",
                    ));
                };
                let inline_style = parse_quadrant_point_style(&token.value[close + 1..], &token)?;
                pending_points.push((
                    unquote_mermaid_string(label),
                    class_name,
                    x.parse()
                        .map_err(|_| token_error(&token, "invalid quadrant x value"))?,
                    y.parse()
                        .map_err(|_| token_error(&token, "invalid quadrant y value"))?,
                    inline_style,
                ));
            }
            _ => return Err(token_error(&token, "unsupported quadrant-chart statement")),
        }
        cursor.skip_terminators();
    }

    let axis = |categories: Vec<String>| {
        (!categories.is_empty()).then_some(Axis {
            kind: AxisKind::Numeric,
            title: None,
            categories,
            min: 0.0,
            max: 1.0,
        })
    };
    let quadrant_points = pending_points
        .into_iter()
        .map(|(label, class_name, x, y, inline_style)| {
            let mut style = class_name
                .as_ref()
                .and_then(|name| point_classes.get(name))
                .cloned()
                .unwrap_or_default();
            style.overlay(&inline_style);
            QuadrantPoint {
                label,
                x,
                y,
                radius: style.radius,
                color: style.color,
                stroke_color: style.stroke_color,
                stroke_width: style.stroke_width,
            }
        })
        .collect();

    Ok(ChartDiagram {
        title,
        accessibility_title,
        accessibility_description,
        kind: ChartKind::Quadrant,
        show_data: false,
        x_axis: axis(x_labels),
        y_axis: axis(y_labels),
        series: vec![],
        slices: vec![],
        sankey_nodes: vec![],
        flows: vec![],
        quadrant_labels,
        quadrant_points,
        quadrant_config,
        xy_config: XyChartConfig::default(),
        radar_config: RadarConfig::default(),
        orientation: ChartOrientation::Vertical,
    })
}

fn parse_quadrant_config(source: &str) -> QuadrantConfig {
    let number = |key| quadrant_directive_value(source, key).and_then(|value| value.parse().ok());
    QuadrantConfig {
        chart_width: number("chartWidth"),
        chart_height: number("chartHeight"),
        x_axis_position: quadrant_directive_value(source, "xAxisPosition"),
        y_axis_position: quadrant_directive_value(source, "yAxisPosition"),
        point_radius: number("pointRadius"),
        quadrant_padding: number("quadrantPadding"),
        internal_border_width: number("quadrantInternalBorderStrokeWidth"),
        external_border_width: number("quadrantExternalBorderStrokeWidth"),
        title_font_size: number("titleFontSize"),
        title_padding: number("titlePadding"),
        x_axis_label_font_size: number("xAxisLabelFontSize"),
        x_axis_label_padding: number("xAxisLabelPadding"),
        y_axis_label_font_size: number("yAxisLabelFontSize"),
        y_axis_label_padding: number("yAxisLabelPadding"),
        quadrant_label_font_size: number("quadrantLabelFontSize"),
        quadrant_text_top_padding: number("quadrantTextTopPadding"),
        point_label_font_size: number("pointLabelFontSize"),
        point_text_padding: number("pointTextPadding"),
        quadrant_fills: std::array::from_fn(|index| {
            quadrant_directive_value(source, &format!("quadrant{}Fill", index + 1))
        }),
        quadrant_text_fills: std::array::from_fn(|index| {
            quadrant_directive_value(source, &format!("quadrant{}TextFill", index + 1))
        }),
        point_fill: quadrant_directive_value(source, "quadrantPointFill"),
        point_text_fill: quadrant_directive_value(source, "quadrantPointTextFill"),
        x_axis_text_fill: quadrant_directive_value(source, "quadrantXAxisTextFill"),
        y_axis_text_fill: quadrant_directive_value(source, "quadrantYAxisTextFill"),
        internal_border_stroke_fill: quadrant_directive_value(
            source,
            "quadrantInternalBorderStrokeFill",
        ),
        external_border_stroke_fill: quadrant_directive_value(
            source,
            "quadrantExternalBorderStrokeFill",
        ),
        title_fill: quadrant_directive_value(source, "quadrantTitleFill"),
    }
}

fn quadrant_directive_value(source: &str, key: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{quote}{key}{quote}");
        let Some(after_key) = source
            .find(&needle)
            .map(|index| &source[index + needle.len()..])
        else {
            continue;
        };
        let after_colon = after_key.split_once(':')?.1.trim_start();
        if let Some(value) = after_colon.strip_prefix(['"', '\'']) {
            return value.find(['"', '\'']).map(|end| value[..end].to_string());
        }
        let end = after_colon
            .find([',', '}', ' '])
            .unwrap_or(after_colon.len());
        return Some(after_colon[..end].trim().to_string());
    }
    None
}

fn mermaid_directive_object<'a>(source: &'a str, key: &str) -> Option<&'a str> {
    let key_start = ['"', '\'']
        .into_iter()
        .find_map(|quote| source.find(&format!("{quote}{key}{quote}")))?;
    let after_key = &source[key_start + key.len() + 2..];
    let object_start = after_key.find('{')?;
    let object = &after_key[object_start..];
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in object.char_indices() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == active_quote {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&object[1..index]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_bracket_list(s: &str) -> Vec<String> {
    let s = s.trim();
    let inner = if let (Some(l), Some(r)) = (s.find('['), s.rfind(']')) {
        &s[l + 1..r]
    } else {
        s
    };
    inner
        .split(',')
        .map(|x| x.trim().trim_matches('"').to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

// ── state parser ─────────────────────────────────────────────────────────

/// Parse the graph-compatible core of Mermaid state diagrams.
///
/// The supported state slice lowers flat declarations, transitions,
/// pseudostates, composite groups, notes, metadata, and styles into graph IR.
pub fn parse_state_diagram(source: &str) -> Result<GraphDiagram, ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    parse_mermaid_state_ast(&preprocessed.source)?;
    let mut cursor = TokenCursor::new(tokenize_mermaid_state(&preprocessed.source));
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected stateDiagram header"))?;
    cursor.skip_terminators();

    let mut direction = DiagramDirection::Tb;
    let mut requested_width = None;
    let mut hide_empty_descriptions = false;
    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut nodes = Vec::new();
    let mut node_indices = HashMap::new();
    let mut edges = Vec::new();
    let mut links = Vec::new();
    let mut groups = Vec::new();
    let mut group_stack: Vec<String> = Vec::new();
    let mut pseudo_index = 0;
    let mut note_index = 0;
    let mut class_styles: HashMap<String, DiagramStyle> = HashMap::new();
    let mut pending_classes: Vec<(Vec<String>, String)> = Vec::new();
    let mut membership_cursor = 0;

    while !cursor.at_eof() {
        record_new_state_group_members(&group_stack, &mut groups, &nodes, membership_cursor);
        membership_cursor = nodes.len();
        if cursor.consume_if("RBRACE").is_some() {
            let group_id = group_stack.pop().ok_or_else(|| {
                token_error(cursor.current(), "unexpected composite state closing brace")
            })?;
            let group = groups
                .iter()
                .find(|group| group.id == group_id)
                .expect("open composite group must exist");
            if group.regions.len() > 1 && group.regions.last().is_some_and(Vec::is_empty) {
                return Err(token_error(
                    cursor.current(),
                    "concurrent state region cannot be empty",
                ));
            }
            cursor.skip_terminators();
            continue;
        }
        if cursor.consume_if("CONCURRENT").is_some() {
            let group_id = group_stack.last().ok_or_else(|| {
                token_error(
                    cursor.current(),
                    "concurrent state divider requires a composite state",
                )
            })?;
            let group = groups
                .iter_mut()
                .find(|group| &group.id == group_id)
                .expect("open composite group must exist");
            if group.regions.last().is_none_or(Vec::is_empty) {
                return Err(token_error(
                    cursor.current(),
                    "concurrent state region cannot be empty",
                ));
            }
            group.regions.push(Vec::new());
            cursor.skip_terminators();
            continue;
        } else if cursor.consume_if("HIDE_EMPTY").is_some() {
            hide_empty_descriptions = true;
        } else if cursor.current().value.eq_ignore_ascii_case("scale") {
            cursor.advance();
            let width =
                cursor.advance().value.parse::<f64>().map_err(|_| {
                    token_error(cursor.current(), "expected numeric state scale width")
                })?;
            if width <= 0.0 {
                return Err(token_error(
                    cursor.current(),
                    "state scale width must be positive",
                ));
            }
            if !cursor.current().value.eq_ignore_ascii_case("width") {
                return Err(token_error(
                    cursor.current(),
                    "expected width after state scale value",
                ));
            }
            cursor.advance();
            requested_width = Some(width);
        } else if cursor.current().value.eq_ignore_ascii_case("title") {
            cursor.advance();
            cursor.consume_if("COLON");
            title = Some(take_state_text(&mut cursor));
        } else if token_name(cursor.current()) == "ACC_TITLE" {
            cursor.advance();
            accessibility_title = Some(take_state_text(&mut cursor));
        } else if token_name(cursor.current()) == "ACC_DESCR" {
            cursor.advance();
            accessibility_description = Some(take_state_text(&mut cursor));
        } else if token_name(cursor.current()) == "ACC_DESCR_START" {
            cursor.advance();
            cursor.consume_if("NEWLINE").ok_or_else(|| {
                token_error(
                    cursor.current(),
                    "expected newline before multiline accessibility description",
                )
            })?;
            accessibility_description = Some(take_state_multiline_accessibility_text(&mut cursor)?);
        } else if cursor.current().value.eq_ignore_ascii_case("direction") {
            cursor.advance();
            let token = cursor
                .consume_if("DIRECTION")
                .ok_or_else(|| token_error(cursor.current(), "expected state direction"))?;
            let parsed_direction = match token.value.to_ascii_uppercase().as_str() {
                "TB" => DiagramDirection::Tb,
                "BT" => DiagramDirection::Bt,
                "LR" => DiagramDirection::Lr,
                "RL" => DiagramDirection::Rl,
                _ => unreachable!("state.tokens restricts direction values"),
            };
            if let Some(group_id) = group_stack.last() {
                groups
                    .iter_mut()
                    .find(|group| &group.id == group_id)
                    .expect("open composite group must exist")
                    .direction = Some(parsed_direction);
            } else {
                direction = parsed_direction;
            }
        } else if cursor.current().value.eq_ignore_ascii_case("click") {
            cursor.advance();
            let node_id = take_state_ref(&mut cursor)?;
            if cursor.current().value.eq_ignore_ascii_case("href") {
                cursor.advance();
            }
            if token_name(cursor.current()) != "STRING" {
                return Err(token_error(cursor.current(), "expected state click URL"));
            }
            let url = strip_state_string(&cursor.advance().value);
            let tooltip = if token_name(cursor.current()) == "STRING" {
                Some(strip_state_string(&cursor.advance().value))
            } else {
                None
            };
            if !node_indices.contains_key(&node_id) {
                upsert_state_node(
                    &mut nodes,
                    &mut node_indices,
                    node_id.clone(),
                    node_id.clone(),
                );
            }
            links.retain(|link: &GraphLink| link.node_id != node_id);
            links.push(GraphLink {
                node_id,
                url,
                tooltip,
                target: None,
            });
        } else if cursor.current().value.eq_ignore_ascii_case("classDef") {
            cursor.advance();
            let class_name = take_state_ref(&mut cursor)?;
            let mut style = DiagramStyle::default();
            parse_state_style_assignments(&mut cursor, &mut style)?;
            class_styles.insert(class_name, style);
        } else if cursor.current().value.eq_ignore_ascii_case("class") {
            cursor.advance();
            let mut ids = vec![take_state_ref(&mut cursor)?];
            while cursor.consume_if("COMMA").is_some() {
                ids.push(take_state_ref(&mut cursor)?);
            }
            let mut class_names = vec![take_state_ref(&mut cursor)?];
            while matches!(token_name(cursor.current()), "ID" | "WORD") {
                class_names.push(take_state_ref(&mut cursor)?);
            }
            for id in &ids {
                if !node_indices.contains_key(id) && !groups.iter().any(|group| &group.id == id) {
                    upsert_state_node(&mut nodes, &mut node_indices, id.clone(), id.clone());
                }
            }
            for id in ids {
                for class_name in &class_names {
                    apply_or_defer_state_class(
                        &id,
                        class_name.clone(),
                        &mut nodes,
                        &node_indices,
                        &mut groups,
                        &class_styles,
                        &mut pending_classes,
                    );
                }
            }
        } else if cursor.current().value.eq_ignore_ascii_case("note") {
            cursor.advance();
            if token_name(cursor.current()) == "STRING" {
                let text = strip_state_string(&cursor.advance().value);
                if !cursor.current().value.eq_ignore_ascii_case("as") {
                    return Err(token_error(
                        cursor.current(),
                        "expected as before floating state note identifier",
                    ));
                }
                cursor.advance();
                let note_id = take_state_ref(&mut cursor)?;
                upsert_state_note_node(&mut nodes, &mut node_indices, note_id, text);
                cursor.skip_terminators();
                continue;
            }
            let note_is_left = if cursor.current().value.eq_ignore_ascii_case("left") {
                cursor.advance();
                true
            } else if cursor.current().value.eq_ignore_ascii_case("right") {
                cursor.advance();
                false
            } else {
                return Err(token_error(
                    cursor.current(),
                    "expected left or right state note placement",
                ));
            };
            if !cursor.current().value.eq_ignore_ascii_case("of") {
                return Err(token_error(
                    cursor.current(),
                    "expected of after note placement",
                ));
            }
            cursor.advance();
            let state_id = take_state_ref(&mut cursor)?;
            let text = if cursor.consume_if("COLON").is_some() {
                take_state_text(&mut cursor)
            } else {
                cursor.consume_if("NEWLINE").ok_or_else(|| {
                    token_error(
                        cursor.current(),
                        "expected ':' or newline before state note text",
                    )
                })?;
                take_state_multiline_note_text(&mut cursor)?
            };
            if !node_indices.contains_key(&state_id)
                && !groups.iter().any(|group| group.id == state_id)
            {
                upsert_state_node(
                    &mut nodes,
                    &mut node_indices,
                    state_id.clone(),
                    state_id.clone(),
                );
            }
            let note_id = format!("__state_note_{note_index}");
            note_index += 1;
            upsert_state_note_node(&mut nodes, &mut node_indices, note_id.clone(), text);
            let (from, to) = if note_is_left {
                (note_id, state_id)
            } else {
                (state_id, note_id)
            };
            edges.push(GraphEdge {
                id: None,
                from,
                to,
                label: None,
                kind: EdgeKind::NoteAssociation,
                style: Some(DiagramStyle {
                    stroke: Some("#a16207".into()),
                    stroke_width: Some(1.5),
                    ..Default::default()
                }),
            });
        } else if cursor.current().value.eq_ignore_ascii_case("style") {
            cursor.advance();
            let mut ids = vec![take_state_ref(&mut cursor)?];
            while token_name(cursor.current()) == "COMMA"
                && !state_comma_starts_style_assignment(&cursor)
            {
                cursor.advance();
                ids.push(take_state_ref(&mut cursor)?);
            }
            let mut style = DiagramStyle::default();
            parse_state_style_assignments(&mut cursor, &mut style)?;
            for id in ids {
                if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
                    merge_state_style(group.style.get_or_insert_default(), &style);
                    continue;
                }
                if !node_indices.contains_key(&id) {
                    upsert_state_node(&mut nodes, &mut node_indices, id.clone(), id.clone());
                }
                merge_state_style(
                    nodes[node_indices[&id]].style.get_or_insert_default(),
                    &style,
                );
            }
        } else if cursor.current().value.eq_ignore_ascii_case("state") {
            cursor.advance();
            let (id, label) = if token_name(cursor.current()) == "STRING" {
                let mut label = strip_state_string(&cursor.advance().value);
                if !cursor.current().value.eq_ignore_ascii_case("as") {
                    return Err(token_error(
                        cursor.current(),
                        "expected state alias keyword as",
                    ));
                }
                cursor.advance();
                let id = take_state_ref(&mut cursor)?;
                if cursor.consume_if("COLON").is_some() {
                    label.push('\n');
                    label.push_str(&take_state_text(&mut cursor));
                }
                (id, label)
            } else {
                let id = take_state_ref(&mut cursor)?;
                if cursor.consume_if("LBRACE").is_some() {
                    groups.push(GraphGroup {
                        id: id.clone(),
                        label: DiagramLabel::new(id.clone()),
                        parent_id: group_stack.last().cloned(),
                        node_ids: Vec::new(),
                        regions: vec![Vec::new()],
                        direction: None,
                        style: None,
                    });
                    group_stack.push(id);
                    cursor.skip_terminators();
                    continue;
                }
                if cursor.consume_if("CHOICE").is_some() {
                    upsert_state_node(&mut nodes, &mut node_indices, id.clone(), String::new());
                    let node = &mut nodes[node_indices[&id]];
                    node.label = DiagramLabel::new("");
                    node.shape = Some(DiagramShape::Diamond);
                    cursor.skip_terminators();
                    continue;
                }
                if cursor.consume_if("FORK_JOIN").is_some() {
                    upsert_state_node(&mut nodes, &mut node_indices, id.clone(), String::new());
                    let node = &mut nodes[node_indices[&id]];
                    node.label = DiagramLabel::new("");
                    node.shape = Some(DiagramShape::Bar);
                    node.style = Some(DiagramStyle {
                        fill: Some("#111827".into()),
                        stroke: Some("#111827".into()),
                        ..Default::default()
                    });
                    cursor.skip_terminators();
                    continue;
                }
                let label = if cursor.consume_if("COLON").is_some() {
                    take_state_text(&mut cursor)
                } else {
                    id.clone()
                };
                (id, label)
            };
            if cursor.consume_if("LBRACE").is_some() {
                groups.push(GraphGroup {
                    id: id.clone(),
                    label: DiagramLabel::new(label),
                    parent_id: group_stack.last().cloned(),
                    node_ids: Vec::new(),
                    regions: vec![Vec::new()],
                    direction: None,
                    style: None,
                });
                group_stack.push(id);
                cursor.skip_terminators();
                continue;
            }
            upsert_state_node(&mut nodes, &mut node_indices, id, label);
        } else {
            let from_is_edge_state = token_name(cursor.current()) == "EDGE_STATE";
            let from = take_state_endpoint(
                &mut cursor,
                true,
                &mut pseudo_index,
                &mut nodes,
                &mut node_indices,
            )?;
            let from_class = take_state_class_suffix(&mut cursor)?;
            if !from_is_edge_state && from_class.is_none() && cursor.consume_if("COLON").is_some() {
                let label = take_state_text(&mut cursor);
                append_state_description(&mut nodes, &mut node_indices, from, label);
                cursor.skip_terminators();
                continue;
            }
            if let Some(class_name) = from_class {
                apply_or_defer_state_class(
                    &from,
                    class_name,
                    &mut nodes,
                    &node_indices,
                    &mut groups,
                    &class_styles,
                    &mut pending_classes,
                );
                if matches!(
                    token_name(cursor.current()),
                    "NEWLINE" | "SEMICOLON" | "EOF"
                ) {
                    cursor.skip_terminators();
                    continue;
                }
            }
            if !from_is_edge_state
                && matches!(
                    token_name(cursor.current()),
                    "NEWLINE" | "SEMICOLON" | "EOF" | "RBRACE"
                )
            {
                cursor.skip_terminators();
                continue;
            }
            if !from_is_edge_state && matches!(token_name(cursor.current()), "ID" | "WORD") {
                continue;
            }
            cursor
                .consume_if("ARROW")
                .ok_or_else(|| token_error(cursor.current(), "expected state transition arrow"))?;
            let to = take_state_endpoint(
                &mut cursor,
                false,
                &mut pseudo_index,
                &mut nodes,
                &mut node_indices,
            )?;
            if let Some(class_name) = take_state_class_suffix(&mut cursor)? {
                apply_or_defer_state_class(
                    &to,
                    class_name,
                    &mut nodes,
                    &node_indices,
                    &mut groups,
                    &class_styles,
                    &mut pending_classes,
                );
            }
            let label = cursor
                .consume_if("COLON")
                .map(|_| DiagramLabel::new(take_state_text(&mut cursor)));
            edges.push(GraphEdge {
                id: None,
                from,
                to,
                label,
                kind: EdgeKind::Directed,
                style: None,
            });
        }
        cursor.skip_terminators();
    }

    record_new_state_group_members(&group_stack, &mut groups, &nodes, membership_cursor);
    if !group_stack.is_empty() {
        return Err(token_error(
            cursor.current(),
            "unterminated composite state group",
        ));
    }

    let group_ids: std::collections::HashSet<_> =
        groups.iter().map(|group| group.id.as_str()).collect();
    nodes.retain(|node| !group_ids.contains(node.id.as_str()));
    node_indices = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.clone(), index))
        .collect();

    for (ids, class_name) in pending_classes {
        let class_style = class_styles.get(&class_name).ok_or_else(|| ParseError {
            message: format!("unknown state style class {class_name:?}"),
            line: 1,
            col: 1,
        })?;
        for id in ids {
            if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
                merge_state_style(group.style.get_or_insert_default(), class_style);
            } else {
                merge_state_style(
                    nodes[node_indices[&id]].style.get_or_insert_default(),
                    class_style,
                );
            }
        }
    }

    Ok(GraphDiagram {
        direction,
        requested_width,
        hide_empty_descriptions,
        title,
        accessibility_title,
        accessibility_description,
        links,
        groups,
        nodes,
        edges,
    })
}

fn take_state_ref(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    if matches!(token_name(cursor.current()), "ID" | "WORD") {
        Ok(cursor.advance().value.clone())
    } else {
        Err(token_error(cursor.current(), "expected state identifier"))
    }
}

fn take_state_class_suffix(cursor: &mut TokenCursor) -> Result<Option<String>, ParseError> {
    if cursor.consume_if("STYLE_SEPARATOR").is_some() {
        take_state_ref(cursor).map(Some)
    } else {
        Ok(None)
    }
}

fn take_state_endpoint(
    cursor: &mut TokenCursor,
    source: bool,
    pseudo_index: &mut usize,
    nodes: &mut Vec<GraphNode>,
    node_indices: &mut HashMap<String, usize>,
) -> Result<String, ParseError> {
    if cursor.consume_if("EDGE_STATE").is_some() {
        let role = if source { "start" } else { "end" };
        let id = format!("__state_{role}_{}", *pseudo_index);
        *pseudo_index += 1;
        upsert_state_node(nodes, node_indices, id.clone(), String::new());
        nodes[node_indices[&id]].shape = Some(DiagramShape::Ellipse);
        Ok(id)
    } else {
        let id = take_state_ref(cursor)?;
        if !node_indices.contains_key(&id) {
            upsert_state_node(nodes, node_indices, id.clone(), id.clone());
        }
        Ok(id)
    }
}

fn upsert_state_node(
    nodes: &mut Vec<GraphNode>,
    node_indices: &mut HashMap<String, usize>,
    id: String,
    label: String,
) {
    if let Some(&index) = node_indices.get(&id) {
        if !label.is_empty() {
            nodes[index].label = DiagramLabel::new(label);
        }
        return;
    }
    node_indices.insert(id.clone(), nodes.len());
    nodes.push(GraphNode {
        id,
        label: DiagramLabel::new(label),
        shape: Some(DiagramShape::RoundedRect),
        style: None,
        classes: Vec::new(),
        icon: None,
    });
}

fn append_state_description(
    nodes: &mut Vec<GraphNode>,
    node_indices: &mut HashMap<String, usize>,
    id: String,
    description: String,
) {
    if let Some(&index) = node_indices.get(&id) {
        let label = &mut nodes[index].label.text;
        if label == &id {
            label.clear();
        }
        if !label.is_empty() {
            label.push('\n');
        }
        label.push_str(&description);
    } else {
        upsert_state_node(nodes, node_indices, id, description);
    }
}

fn record_new_state_group_members(
    group_stack: &[String],
    groups: &mut [GraphGroup],
    nodes: &[GraphNode],
    node_count_before: usize,
) {
    let Some(group_id) = group_stack.last() else {
        return;
    };
    let Some(group) = groups.iter_mut().find(|group| &group.id == group_id) else {
        return;
    };
    for node in &nodes[node_count_before..] {
        if !group.node_ids.contains(&node.id) {
            group.node_ids.push(node.id.clone());
        }
        let region = group
            .regions
            .last_mut()
            .expect("composite groups always have a current region");
        if !region.contains(&node.id) {
            region.push(node.id.clone());
        }
    }
}

fn upsert_state_note_node(
    nodes: &mut Vec<GraphNode>,
    node_indices: &mut HashMap<String, usize>,
    id: String,
    text: String,
) {
    upsert_state_node(nodes, node_indices, id.clone(), text);
    let note = &mut nodes[node_indices[&id]];
    note.shape = Some(DiagramShape::Note);
    note.style = Some(DiagramStyle {
        fill: Some("#fff7cc".into()),
        stroke: Some("#a16207".into()),
        text_color: Some("#713f12".into()),
        corner_radius: Some(0.0),
        ..Default::default()
    });
}

fn apply_state_style(
    style: &mut DiagramStyle,
    property: &str,
    values: &[Token],
) -> Result<(), ParseError> {
    let value = &values[0];
    let property = property.to_ascii_lowercase();
    if !matches!(property.as_str(), "border" | "font-family") && values.len() != 1 {
        return Err(token_error(
            value,
            format!("state style property {property:?} requires one value"),
        ));
    }
    match property.as_str() {
        "fill" | "background" => style.fill = Some(value.value.clone()),
        "stroke" => style.stroke = Some(value.value.clone()),
        "border" => {
            if values.len() != 3 || !values[1].value.eq_ignore_ascii_case("solid") {
                return Err(token_error(
                    value,
                    "state border must be '<width> solid <color>'",
                ));
            }
            let width = value
                .value
                .strip_suffix("px")
                .unwrap_or(&value.value)
                .parse::<f64>()
                .map_err(|_| token_error(value, "invalid state border width"))?;
            if width <= 0.0 {
                return Err(token_error(value, "state border width must be positive"));
            }
            style.stroke_width = Some(width);
            style.stroke = Some(values[2].value.clone());
        }
        "color" => style.text_color = Some(value.value.clone()),
        "stroke-width" => {
            let width = value
                .value
                .strip_suffix("px")
                .unwrap_or(&value.value)
                .parse::<f64>()
                .map_err(|_| token_error(value, "invalid state stroke width"))?;
            style.stroke_width = Some(width);
        }
        "font-size" => {
            let size = value
                .value
                .strip_suffix("px")
                .unwrap_or(&value.value)
                .parse::<f64>()
                .map_err(|_| token_error(value, "invalid state font size"))?;
            if size <= 0.0 {
                return Err(token_error(value, "state font size must be positive"));
            }
            style.font_size = Some(size);
        }
        "font-weight" => {
            let weight = match value.value.to_ascii_lowercase().as_str() {
                "normal" => 400,
                "bold" => 700,
                numeric => numeric
                    .parse::<u16>()
                    .map_err(|_| token_error(value, "invalid state font weight"))?,
            };
            if !(100..=900).contains(&weight) || weight % 100 != 0 {
                return Err(token_error(
                    value,
                    "state font weight must be normal, bold, or 100 through 900",
                ));
            }
            style.font_weight = Some(weight);
        }
        "font-style" => {
            style.font_italic = Some(match value.value.to_ascii_lowercase().as_str() {
                "normal" => false,
                "italic" => true,
                _ => {
                    return Err(token_error(
                        value,
                        "state font style must be normal or italic",
                    ))
                }
            });
        }
        "font-family" => {
            let family = values
                .iter()
                .map(|token| strip_state_string(&token.value))
                .collect::<Vec<_>>()
                .join(" ");
            if family.trim().is_empty() {
                return Err(token_error(value, "state font family cannot be empty"));
            }
            style.font_family = Some(family);
        }
        _ => {
            return Err(token_error(
                value,
                format!("unsupported state style property {property:?}"),
            ))
        }
    }
    Ok(())
}

fn parse_state_style_assignments(
    cursor: &mut TokenCursor,
    style: &mut DiagramStyle,
) -> Result<(), ParseError> {
    loop {
        let property = take_state_ref(cursor)?;
        cursor.consume_if("COLON").ok_or_else(|| {
            token_error(cursor.current(), "expected ':' in state style assignment")
        })?;
        let mut values = Vec::new();
        while !cursor.at_eof()
            && !matches!(
                token_name(cursor.current()),
                "COMMA" | "NEWLINE" | "SEMICOLON"
            )
        {
            let value = cursor.advance().clone();
            if !matches!(token_name(&value), "HASH_COLOR" | "ID" | "WORD" | "STRING") {
                return Err(token_error(&value, "expected state style value"));
            }
            values.push(value);
        }
        if values.is_empty() {
            return Err(token_error(cursor.current(), "expected state style value"));
        }
        apply_state_style(style, &property, &values)?;
        if cursor.consume_if("COMMA").is_none() {
            return Ok(());
        }
    }
}

fn state_comma_starts_style_assignment(cursor: &TokenCursor) -> bool {
    cursor
        .tokens
        .get(cursor.index + 2)
        .is_some_and(|token| token_name(token) == "COLON")
}

fn merge_state_style(target: &mut DiagramStyle, source: &DiagramStyle) {
    if source.fill.is_some() {
        target.fill.clone_from(&source.fill);
    }
    if source.stroke.is_some() {
        target.stroke.clone_from(&source.stroke);
    }
    if source.stroke_width.is_some() {
        target.stroke_width = source.stroke_width;
    }
    if source.stroke_dash.is_some() {
        target.stroke_dash.clone_from(&source.stroke_dash);
    }
    if source.text_color.is_some() {
        target.text_color.clone_from(&source.text_color);
    }
    if source.font_size.is_some() {
        target.font_size = source.font_size;
    }
    if source.font_weight.is_some() {
        target.font_weight = source.font_weight;
    }
    if source.font_italic.is_some() {
        target.font_italic = source.font_italic;
    }
    if source.font_family.is_some() {
        target.font_family.clone_from(&source.font_family);
    }
    if source.corner_radius.is_some() {
        target.corner_radius = source.corner_radius;
    }
}

fn apply_or_defer_state_class(
    id: &str,
    class_name: String,
    nodes: &mut [GraphNode],
    node_indices: &HashMap<String, usize>,
    groups: &mut [GraphGroup],
    class_styles: &HashMap<String, DiagramStyle>,
    pending_classes: &mut Vec<(Vec<String>, String)>,
) {
    if let Some(class_style) = class_styles.get(&class_name) {
        if let Some(group) = groups.iter_mut().find(|group| group.id == id) {
            merge_state_style(group.style.get_or_insert_default(), class_style);
        } else {
            merge_state_style(
                nodes[node_indices[id]].style.get_or_insert_default(),
                class_style,
            );
        }
    } else {
        pending_classes.push((vec![id.to_string()], class_name));
    }
}

fn take_state_text(cursor: &mut TokenCursor) -> String {
    let mut text = String::new();
    while !cursor.at_eof() && !matches!(token_name(cursor.current()), "NEWLINE" | "SEMICOLON") {
        let token = cursor.advance();
        let value = if token_name(token) == "STRING" {
            strip_state_string(&token.value)
        } else if token_name(token) == "ENTITY" {
            decode_mermaid_entity(&token.value)
        } else if token_name(token) == "LINE_BREAK" {
            "\n".to_string()
        } else {
            token.value.clone()
        };
        if token_name(token) == "COMMA" {
            text.push(',');
        } else if token_name(token) == "COLON" {
            text.push(':');
        } else {
            if !text.is_empty() && !text.ends_with(',') {
                text.push(' ');
            }
            text.push_str(&value);
        }
    }
    decode_mermaid_line_breaks(text)
}

fn decode_mermaid_entity(value: &str) -> String {
    let inner = value.trim_start_matches('#').trim_end_matches(';');
    let html_entity = if inner.chars().all(|character| character.is_ascii_digit()) {
        format!("&#{inner};")
    } else {
        format!("&{inner};")
    };
    commonmark_parser::entities::decode_entity(&html_entity)
}

fn decode_mermaid_line_breaks(text: String) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut remaining = text.as_str();
    while let Some(start) = remaining.find('<') {
        decoded.push_str(&remaining[..start]);
        let candidate = &remaining[start..];
        let Some(end) = candidate.find('>') else {
            decoded.push_str(candidate);
            remaining = "";
            break;
        };
        let inner = candidate[1..end].trim();
        let tag_name = inner.strip_suffix('/').unwrap_or(inner).trim();
        if tag_name.eq_ignore_ascii_case("br") {
            decoded.push('\n');
            remaining = &candidate[end + 1..];
        } else {
            decoded.push('<');
            remaining = &candidate[1..];
        }
    }
    decoded.push_str(remaining);
    decoded
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
}

fn take_state_multiline_note_text(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let mut lines = Vec::new();
    while !cursor.at_eof() && token_name(cursor.current()) != "END_NOTE" {
        if cursor.consume_if("NEWLINE").is_some() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        while !cursor.at_eof() && !matches!(token_name(cursor.current()), "NEWLINE" | "END_NOTE") {
            let token = cursor.advance();
            let value = if token_name(token) == "STRING" {
                strip_state_string(&token.value)
            } else if token_name(token) == "ENTITY" {
                decode_mermaid_entity(&token.value)
            } else if token_name(token) == "LINE_BREAK" {
                "\n".to_string()
            } else {
                token.value.clone()
            };
            if token_name(token) == "COMMA" {
                line.push(',');
            } else {
                if !line.is_empty() && !line.ends_with(',') {
                    line.push(' ');
                }
                line.push_str(&value);
            }
        }
        lines.push(decode_mermaid_line_breaks(line));
        cursor.consume_if("NEWLINE");
    }
    cursor
        .consume_if("END_NOTE")
        .ok_or_else(|| token_error(cursor.current(), "expected end note terminator"))?;
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    Ok(lines.join("\n"))
}

fn take_state_multiline_accessibility_text(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let mut lines = Vec::new();
    while !cursor.at_eof() && token_name(cursor.current()) != "RBRACE" {
        if cursor.consume_if("NEWLINE").is_some() {
            lines.push(String::new());
            continue;
        }
        let line = take_state_text(cursor);
        lines.push(line);
        cursor.consume_if("NEWLINE");
    }
    cursor.consume_if("RBRACE").ok_or_else(|| {
        token_error(
            cursor.current(),
            "expected '}' after accessibility description",
        )
    })?;
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    Ok(lines.join("\n"))
}

fn strip_state_string(value: &str) -> String {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(value)
        .to_string()
}

// ── sequence parser ──────────────────────────────────────────────────────

/// Parse the grammar-backed core of Mermaid sequence diagrams into the
/// shared sequence IR. Unsupported control blocks fail grammar validation
/// instead of being silently discarded.
pub fn parse_sequence_diagram(source: &str) -> Result<SequenceDiagram, ParseError> {
    let preprocessed = preprocess_mermaid_source(source)?;
    parse_mermaid_sequence_ast(&preprocessed.source)?;

    let mut cursor = TokenCursor::new(tokenize_mermaid_sequence(&preprocessed.source));
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected sequenceDiagram header"))?;
    cursor.skip_terminators();

    let mut diagram = SequenceDiagram {
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        auto_number: false,
        auto_number_start: 1.0,
        auto_number_step: 1.0,
        participants: Vec::new(),
        participant_groups: Vec::new(),
        events: Vec::new(),
    };
    let mut participant_indices: HashMap<String, usize> = HashMap::new();

    parse_sequence_body(&mut cursor, &mut diagram, &mut participant_indices, &[])?;
    bind_sequence_lifecycle_events(&mut diagram, cursor.current())?;
    validate_sequence_activation_balance(&diagram, cursor.current())?;
    if preprocessed.wrap == Some(true) {
        apply_sequence_default_wrap(&mut diagram);
    }

    Ok(diagram)
}

struct PreprocessedMermaid {
    source: String,
    wrap: Option<bool>,
    display_mode: Option<String>,
}

fn preprocess_mermaid_source(source: &str) -> Result<PreprocessedMermaid, ParseError> {
    let display_mode = mermaid_front_matter_scalar(source, "displayMode");
    let mut cleaned = blank_mermaid_front_matter(source)?;
    let cleaned_source =
        String::from_utf8(cleaned.clone()).expect("front matter blanking preserves UTF-8");
    let mut search_from = 0;
    let mut wrap = None;
    while let Some(relative_start) = cleaned_source[search_from..].find("%%{") {
        let start = search_from + relative_start;
        let content_start = start + 3;
        let Some(relative_end) = cleaned_source[content_start..].find("}%%") else {
            let line = cleaned_source[..start]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count()
                + 1;
            return Err(ParseError {
                message: "unterminated Mermaid directive".into(),
                line,
                col: 1,
            });
        };
        let end = content_start + relative_end;
        let directive = cleaned_source[content_start..end].trim();
        if directive.eq_ignore_ascii_case("wrap") {
            wrap = Some(true);
        } else if directive.eq_ignore_ascii_case("nowrap") {
            wrap = Some(false);
        }
        for byte in &mut cleaned[start..end + 3] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
        search_from = end + 3;
    }
    Ok(PreprocessedMermaid {
        source: String::from_utf8(cleaned).expect("directive blanking preserves UTF-8"),
        wrap,
        display_mode,
    })
}

fn mermaid_front_matter_value(source: &str, key: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|line| line.trim().is_empty());
    if lines.next()?.trim() != "---" { return None; }
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" { break; }
        let Some((name, value)) = trimmed.split_once(':') else { continue };
        if name.trim() == key {
            return Some(value.trim().trim_matches(['\'', '"']).to_string());
        }
    }
    None
}

fn mermaid_front_matter_scalar(source: &str, key: &str) -> Option<String> {
    mermaid_front_matter_value(source, key).map(|value| value.to_ascii_lowercase())
}

fn blank_mermaid_front_matter(source: &str) -> Result<Vec<u8>, ParseError> {
    let mut cleaned = source.as_bytes().to_vec();
    let mut offset = 0;
    let mut opening = None;

    for (line_index, line) in source.split_inclusive('\n').enumerate() {
        let trimmed = line.trim();
        if let Some((start, _)) = opening {
            if trimmed == "---" {
                for byte in &mut cleaned[start..offset + line.len()] {
                    if !matches!(*byte, b'\r' | b'\n') {
                        *byte = b' ';
                    }
                }
                return Ok(cleaned);
            }
        } else {
            if trimmed.is_empty() {
                offset += line.len();
                continue;
            }
            if trimmed != "---" {
                return Ok(cleaned);
            }
            opening = Some((offset, line_index + 1));
        }
        offset += line.len();
    }

    if let Some((_, line)) = opening {
        return Err(ParseError {
            message: "unterminated Mermaid YAML front matter".into(),
            line,
            col: 1,
        });
    }
    Ok(cleaned)
}

fn apply_sequence_default_wrap(diagram: &mut SequenceDiagram) {
    for participant in &mut diagram.participants {
        if participant.label_wrap == SequenceTextWrap::Default {
            participant.label_wrap = SequenceTextWrap::Wrap;
        }
    }
    for group in &mut diagram.participant_groups {
        if group.label_wrap == SequenceTextWrap::Default {
            group.label_wrap = SequenceTextWrap::Wrap;
        }
    }
    for event in &mut diagram.events {
        let wrap = match event {
            SequenceEvent::Message { wrap, .. }
            | SequenceEvent::Note { wrap, .. }
            | SequenceEvent::BlockStart { wrap, .. }
            | SequenceEvent::BlockBranch { wrap, .. } => Some(wrap),
            _ => None,
        };
        if let Some(wrap) = wrap {
            if *wrap == SequenceTextWrap::Default {
                *wrap = SequenceTextWrap::Wrap;
            }
        }
    }
}

fn validate_sequence_activation_balance(
    diagram: &SequenceDiagram,
    eof: &Token,
) -> Result<(), ParseError> {
    let mut active: HashMap<&str, usize> = HashMap::new();
    for event in &diagram.events {
        match event {
            SequenceEvent::Message {
                from,
                to,
                activate,
                deactivate,
                central_connection,
                ..
            } => {
                if *deactivate {
                    deactivate_sequence_participant(&mut active, from, eof)?;
                }
                match central_connection {
                    SequenceCentralConnection::Source => {
                        *active.entry(from).or_default() += 1;
                    }
                    SequenceCentralConnection::Destination => {
                        *active.entry(to).or_default() += 1;
                    }
                    SequenceCentralConnection::Both => {
                        *active.entry(from).or_default() += 1;
                        *active.entry(to).or_default() += 1;
                    }
                    SequenceCentralConnection::None => {}
                }
                if *activate {
                    *active.entry(to).or_default() += 1;
                }
            }
            SequenceEvent::Activation {
                participant,
                active: true,
            } => *active.entry(participant).or_default() += 1,
            SequenceEvent::Activation {
                participant,
                active: false,
            } => deactivate_sequence_participant(&mut active, participant, eof)?,
            _ => {}
        }
    }
    Ok(())
}

fn deactivate_sequence_participant<'a>(
    active: &mut HashMap<&'a str, usize>,
    participant: &'a str,
    token: &Token,
) -> Result<(), ParseError> {
    let count = active.entry(participant).or_default();
    if *count == 0 {
        return Err(token_error(
            token,
            format!("trying to deactivate inactive sequence participant {participant:?}"),
        ));
    }
    *count -= 1;
    Ok(())
}

fn bind_sequence_lifecycle_events(
    diagram: &mut SequenceDiagram,
    eof: &Token,
) -> Result<(), ParseError> {
    let mut bound = Vec::with_capacity(diagram.events.len());
    let mut pending: Option<SequenceEvent> = None;
    for event in diagram.events.drain(..) {
        match &event {
            SequenceEvent::ParticipantCreated { .. }
            | SequenceEvent::ParticipantDestroyed { .. } => {
                if pending.is_some() {
                    return Err(token_error(
                        eof,
                        "sequence lifecycle declaration requires an associated message",
                    ));
                }
                pending = Some(event);
            }
            SequenceEvent::Message { from, to, .. } => match pending.take() {
                Some(SequenceEvent::ParticipantCreated { participant }) => {
                    if to != &participant {
                        return Err(token_error(
                            eof,
                            format!(
                                "created participant {participant:?} must receive the next message"
                            ),
                        ));
                    }
                    bound.push(SequenceEvent::ParticipantCreated { participant });
                    bound.push(event);
                }
                Some(SequenceEvent::ParticipantDestroyed { participant }) => {
                    if from != &participant && to != &participant {
                        return Err(token_error(
                            eof,
                            format!(
                                "destroyed participant {participant:?} must be part of the next message"
                            ),
                        ));
                    }
                    bound.push(event);
                    bound.push(SequenceEvent::ParticipantDestroyed { participant });
                }
                None => bound.push(event),
                Some(_) => unreachable!("pending lifecycle event has a constrained variant"),
            },
            _ => bound.push(event),
        }
    }
    if pending.is_some() {
        return Err(token_error(
            eof,
            "sequence lifecycle declaration requires an associated message",
        ));
    }
    diagram.events = bound;
    Ok(())
}

fn parse_sequence_body(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
    terminators: &[&str],
) -> Result<(), ParseError> {
    cursor.skip_terminators();
    while !cursor.at_eof() && !terminators.contains(&cursor.current().value.as_str()) {
        if token_name(cursor.current()) == "ACC_DESCR_BLOCK" {
            let token = cursor.advance().clone();
            let open = token.value.find('{').expect("token grammar requires '{'");
            let close = token.value.rfind('}').expect("token grammar requires '}'");
            diagram.accessibility_description = Some(token.value[open + 1..close].trim().into());
            cursor.skip_terminators();
            continue;
        }
        match cursor.current().value.as_str() {
            "participant" | "actor" => {
                parse_sequence_participant(cursor, diagram, participant_indices, false)?;
            }
            "create" => {
                cursor.advance();
                parse_sequence_participant(cursor, diagram, participant_indices, true)?;
            }
            "box" => parse_sequence_participant_box(cursor, diagram, participant_indices)?,
            "destroy" => {
                cursor.advance();
                let participant = take_sequence_actor_ref(cursor)?;
                ensure_sequence_participant(diagram, participant_indices, &participant);
                diagram
                    .events
                    .push(SequenceEvent::ParticipantDestroyed { participant });
            }
            "activate" | "deactivate" => {
                let active = cursor.advance().value == "activate";
                let participant = take_sequence_actor_ref(cursor)?;
                ensure_sequence_participant(diagram, participant_indices, &participant);
                diagram.events.push(SequenceEvent::Activation {
                    participant,
                    active,
                });
            }
            "note" => parse_sequence_note(cursor, diagram, participant_indices)?,
            "link" | "links" => parse_sequence_links(cursor, diagram, participant_indices)?,
            "properties" => parse_sequence_properties(cursor, diagram, participant_indices)?,
            "details" => parse_sequence_details(cursor, diagram, participant_indices)?,
            "accTitle" | "accDescr" => {
                let kind = cursor.advance().value.clone();
                cursor.consume_if("COLON").ok_or_else(|| {
                    token_error(cursor.current(), "expected ':' before accessibility text")
                })?;
                let text = take_sequence_line_text(cursor);
                if kind == "accTitle" {
                    diagram.accessibility_title = Some(text);
                } else {
                    diagram.accessibility_description = Some(text);
                }
            }
            "title" => {
                cursor.advance();
                cursor.consume_if("COLON");
                diagram.title = Some(take_sequence_line_text(cursor));
            }
            "autonumber" => {
                cursor.advance();
                if cursor.current().value == "off" {
                    diagram.auto_number = false;
                    cursor.advance();
                    diagram.events.push(SequenceEvent::AutoNumber {
                        visible: false,
                        start: None,
                        step: None,
                    });
                } else {
                    diagram.auto_number = true;
                    let start = take_sequence_number(cursor)?;
                    let step = take_sequence_number(cursor)?.or(start.map(|_| 1.0));
                    diagram.auto_number_start = start.unwrap_or(1.0);
                    diagram.auto_number_step = step.unwrap_or(1.0);
                    diagram.events.push(SequenceEvent::AutoNumber {
                        visible: true,
                        start,
                        step,
                    });
                }
            }
            "loop" | "rect" | "opt" | "alt" | "par" | "par_over" | "critical" | "break" => {
                parse_sequence_control_block(cursor, diagram, participant_indices)?
            }
            _ => parse_sequence_message(cursor, diagram, participant_indices)?,
        }
        cursor.skip_terminators();
    }
    Ok(())
}

fn take_sequence_number(cursor: &mut TokenCursor) -> Result<Option<f64>, ParseError> {
    if cursor.at_eof() || matches!(token_name(cursor.current()), "NEWLINE" | "SEMICOLON") {
        return Ok(None);
    }
    let token = cursor.advance().clone();
    if let Some(next) = cursor.tokens.get(cursor.index) {
        let token_end_column = token.column + token.value.chars().count();
        if token.line == next.line
            && token_end_column == next.column
            && token_name(next) == "NUMBER"
        {
            return Err(token_error(
                &token,
                "autonumber decimals support at most two fractional digits and values require whitespace separation",
            ));
        }
    }
    let value = token
        .value
        .parse::<f64>()
        .map_err(|_| token_error(&token, "expected an autonumber decimal value"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(token_error(
            &token,
            "autonumber values must be finite and non-negative",
        ));
    }
    Ok(Some(value))
}

fn parse_sequence_links(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    let plural = cursor.advance().value == "links";
    let participant = take_sequence_actor_ref(cursor)?;
    ensure_sequence_participant(diagram, participant_indices, &participant);
    cursor
        .consume_if("COLON")
        .ok_or_else(|| token_error(cursor.current(), "expected ':' before actor links"))?;
    let links = if plural {
        let token = cursor.advance().clone();
        if token_name(&token) != "JSON_OBJECT" {
            return Err(token_error(&token, "expected a JSON object of actor links"));
        }
        serde_json::from_str::<HashMap<String, String>>(&token.value)
            .map_err(|error| token_error(&token, format!("invalid actor links JSON: {error}")))?
            .into_iter()
            .map(|(label, url)| SequenceLink { label, url })
            .collect()
    } else {
        let mut label = Vec::new();
        while !cursor.at_eof() && token_name(cursor.current()) != "AT" {
            label.push(cursor.advance().value.clone());
        }
        cursor
            .consume_if("AT")
            .ok_or_else(|| token_error(cursor.current(), "expected '@' before actor link URL"))?;
        let url = cursor
            .consume_if("URL")
            .ok_or_else(|| token_error(cursor.current(), "expected an http(s) actor link URL"))?;
        vec![SequenceLink {
            label: label.join(" "),
            url: url.value,
        }]
    };
    let index = participant_indices[&participant];
    diagram.participants[index].links.extend(links);
    Ok(())
}

fn parse_sequence_properties(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    cursor.advance();
    let participant = take_sequence_actor_ref(cursor)?;
    ensure_sequence_participant(diagram, participant_indices, &participant);
    cursor
        .consume_if("COLON")
        .ok_or_else(|| token_error(cursor.current(), "expected ':' before actor properties"))?;
    let token = cursor.advance().clone();
    if token_name(&token) != "JSON_OBJECT" {
        return Err(token_error(
            &token,
            "expected a JSON object of actor properties",
        ));
    }
    let properties = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(
        &token.value,
    )
    .map_err(|error| token_error(&token, format!("invalid actor properties JSON: {error}")))?;
    let target = &mut diagram.participants[participant_indices[&participant]].properties;
    for (name, value) in properties {
        let property = SequenceProperty {
            name,
            value_json: value.to_string(),
        };
        if let Some(existing) = target
            .iter_mut()
            .find(|existing| existing.name == property.name)
        {
            *existing = property;
        } else {
            target.push(property);
        }
    }
    Ok(())
}

fn parse_sequence_details(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    cursor.advance();
    let participant = take_sequence_actor_ref(cursor)?;
    ensure_sequence_participant(diagram, participant_indices, &participant);
    cursor
        .consume_if("COLON")
        .ok_or_else(|| token_error(cursor.current(), "expected ':' before actor details"))?;
    let mut reference = String::new();
    while !cursor.at_eof() && !matches!(token_name(cursor.current()), "NEWLINE" | "SEMICOLON") {
        reference.push_str(&cursor.advance().value);
    }
    if reference.is_empty() {
        return Err(token_error(
            cursor.current(),
            "expected a host document element ID for actor details",
        ));
    }
    diagram.participants[participant_indices[&participant]].details_reference = Some(reference);
    Ok(())
}

fn parse_sequence_participant(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
    created: bool,
) -> Result<String, ParseError> {
    let declaration = cursor.advance().clone();
    let mut kind = match declaration.value.as_str() {
        "actor" => SequenceParticipantKind::Actor,
        "participant" => SequenceParticipantKind::Participant,
        other => {
            return Err(token_error(
                &declaration,
                format!("expected participant or actor after create, got {other:?}"),
            ))
        }
    };
    let id = take_sequence_actor_ref(cursor)?;
    if created && participant_indices.contains_key(&id) {
        return Err(token_error(
            &declaration,
            format!("cannot create duplicate sequence participant {id:?}"),
        ));
    }
    let mut inline_alias = None;
    if token_name(cursor.current()) == "CONFIG" {
        let config = cursor.advance().clone();
        let parsed = parse_sequence_participant_config(&config)?;
        if let Some(config_kind) = parsed.0 {
            kind = config_kind;
        }
        inline_alias = parsed.1;
    }
    let (label, label_wrap) = if cursor.current().value == "as" {
        cursor.advance();
        take_sequence_wrapped_text(cursor)
    } else {
        (
            inline_alias.unwrap_or_else(|| id.clone()),
            SequenceTextWrap::Default,
        )
    };
    upsert_sequence_participant(
        diagram,
        participant_indices,
        id.clone(),
        label,
        label_wrap,
        kind,
    );
    if created {
        diagram.events.push(SequenceEvent::ParticipantCreated {
            participant: id.clone(),
        });
    }
    Ok(id)
}

fn parse_sequence_participant_config(
    token: &Token,
) -> Result<(Option<SequenceParticipantKind>, Option<String>), ParseError> {
    let inner = token
        .value
        .strip_prefix("@{")
        .and_then(|value| value.strip_suffix('}'))
        .ok_or_else(|| token_error(token, "invalid sequence participant configuration"))?;
    let mut kind = None;
    let mut alias = None;
    for field in split_sequence_config_fields(inner) {
        let field = field.trim();
        if field.is_empty() {
            continue;
        }
        let (key, value) = field.split_once(':').ok_or_else(|| {
            token_error(token, "participant configuration fields require key: value")
        })?;
        let key = parse_sequence_config_scalar(token, key)?;
        let value = parse_sequence_config_scalar(token, value)?;
        match key.as_str() {
            "type" => {
                kind = Some(match value.to_ascii_lowercase().as_str() {
                    "participant" => SequenceParticipantKind::Participant,
                    "actor" => SequenceParticipantKind::Actor,
                    "boundary" => SequenceParticipantKind::Boundary,
                    "control" => SequenceParticipantKind::Control,
                    "entity" => SequenceParticipantKind::Entity,
                    "database" => SequenceParticipantKind::Database,
                    "collections" => SequenceParticipantKind::Collections,
                    "queue" => SequenceParticipantKind::Queue,
                    other => {
                        return Err(token_error(
                            token,
                            format!("unsupported sequence participant type {other:?}"),
                        ))
                    }
                });
            }
            "alias" => alias = Some(value),
            _ => {}
        }
    }
    Ok((kind, alias))
}

fn split_sequence_config_fields(input: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0_u32;
    for (index, character) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote.is_some() && character == '\\' {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                fields.push(&input[start..index]);
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    fields.push(&input[start..]);
    fields
}

fn parse_sequence_config_scalar(token: &Token, value: &str) -> Result<String, ParseError> {
    let value = value.trim();
    if value.starts_with('"') {
        return serde_json::from_str(value).map_err(|error| {
            token_error(
                token,
                format!("invalid double-quoted participant configuration value: {error}"),
            )
        });
    }
    if let Some(inner) = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
    {
        return Ok(inner.replace("''", "'"));
    }
    if value.starts_with('\'') || value.ends_with('\'') {
        return Err(token_error(
            token,
            "invalid single-quoted participant configuration value",
        ));
    }
    Ok(value.to_string())
}

fn parse_sequence_participant_box(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    cursor.advance();
    let (fill, label, label_wrap) = parse_sequence_box_header(&take_sequence_line_text(cursor));
    let group_id = format!("box-{}", diagram.participant_groups.len() + 1);
    diagram.participant_groups.push(SequenceParticipantGroup {
        id: group_id.clone(),
        label,
        label_wrap,
        fill,
    });
    cursor.skip_terminators();
    while !cursor.at_eof() && cursor.current().value != "end" {
        if !matches!(cursor.current().value.as_str(), "participant" | "actor") {
            return Err(token_error(
                cursor.current(),
                "sequence box may only contain participant declarations",
            ));
        }
        let id = parse_sequence_participant(cursor, diagram, participant_indices, false)?;
        let index = participant_indices[&id];
        if let Some(existing_group) = diagram.participants[index].group_id.as_deref() {
            if existing_group != group_id {
                return Err(token_error(
                    cursor.current(),
                    format!("sequence participant {id:?} cannot belong to multiple boxes"),
                ));
            }
        }
        diagram.participants[index].group_id = Some(group_id.clone());
        cursor.skip_terminators();
    }
    if cursor.at_eof() {
        return Err(token_error(cursor.current(), "unterminated sequence box"));
    }
    cursor.advance();
    Ok(())
}

fn parse_sequence_box_header(raw: &str) -> (Option<String>, Option<String>, SequenceTextWrap) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (None, None, SequenceTextWrap::Default);
    }
    let lower = raw.to_ascii_lowercase();
    let function_color = ["rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .any(|prefix| lower.starts_with(prefix));
    let split = if function_color {
        raw.find(')').map_or(raw.len(), |index| index + 1)
    } else {
        raw.find(char::is_whitespace).unwrap_or(raw.len())
    };
    let first = &raw[..split];
    let is_named_color = matches!(
        first.to_ascii_lowercase().as_str(),
        "aqua"
            | "black"
            | "blue"
            | "fuchsia"
            | "gray"
            | "grey"
            | "green"
            | "lime"
            | "maroon"
            | "navy"
            | "olive"
            | "orange"
            | "purple"
            | "red"
            | "silver"
            | "teal"
            | "transparent"
            | "white"
            | "yellow"
    );
    if function_color || is_named_color {
        let (label, wrap) = split_sequence_wrap_directive(raw[split..].trim());
        let fill =
            (!first.eq_ignore_ascii_case("transparent")).then(|| normalize_sequence_color(first));
        (fill, (!label.is_empty()).then(|| label.to_string()), wrap)
    } else {
        let (label, wrap) = split_sequence_wrap_directive(raw);
        (None, (!label.is_empty()).then(|| label.to_string()), wrap)
    }
}

fn split_sequence_wrap_directive(raw: &str) -> (&str, SequenceTextWrap) {
    if let Some(label) = raw.strip_prefix("nowrap:") {
        (label.trim(), SequenceTextWrap::NoWrap)
    } else if let Some(label) = raw.strip_prefix("wrap:") {
        (label.trim(), SequenceTextWrap::Wrap)
    } else {
        (raw, SequenceTextWrap::Default)
    }
}

fn normalize_sequence_color(color: &str) -> String {
    let lower = color.to_ascii_lowercase();
    let Some((has_alpha, inner)) = lower
        .strip_prefix("hsla(")
        .and_then(|value| value.strip_suffix(')'))
        .map(|inner| (true, inner))
        .or_else(|| {
            lower
                .strip_prefix("hsl(")
                .and_then(|value| value.strip_suffix(')'))
                .map(|inner| (false, inner))
        })
    else {
        return color.to_string();
    };
    let parts: Vec<_> = inner.split(',').map(str::trim).collect();
    if parts.len() != if has_alpha { 4 } else { 3 } {
        return color.to_string();
    }
    let Some(hue) = parts[0].parse::<f64>().ok() else {
        return color.to_string();
    };
    let Some(saturation) = parts[1]
        .strip_suffix('%')
        .and_then(|value| value.parse::<f64>().ok())
    else {
        return color.to_string();
    };
    let Some(lightness) = parts[2]
        .strip_suffix('%')
        .and_then(|value| value.parse::<f64>().ok())
    else {
        return color.to_string();
    };
    if !hue.is_finite() || !saturation.is_finite() || !lightness.is_finite() {
        return color.to_string();
    }
    let saturation = (saturation / 100.0).clamp(0.0, 1.0);
    let lightness = (lightness / 100.0).clamp(0.0, 1.0);
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u8 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let channel = |value: f64| ((value + m) * 255.0).round() as u8;
    if has_alpha {
        let Ok(alpha) = parts[3].parse::<f64>() else {
            return color.to_string();
        };
        if !alpha.is_finite() {
            return color.to_string();
        }
        let alpha = alpha.clamp(0.0, 1.0);
        format!(
            "rgba({}, {}, {}, {alpha})",
            channel(r),
            channel(g),
            channel(b)
        )
    } else {
        format!("rgb({}, {}, {})", channel(r), channel(g), channel(b))
    }
}

fn parse_sequence_control_block(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    let start = cursor.advance().clone();
    let (kind, branch_keyword) = match start.value.as_str() {
        "loop" => (SequenceBlockKind::Loop, None),
        "rect" => (SequenceBlockKind::Rect, None),
        "opt" => (SequenceBlockKind::Opt, None),
        "alt" => (SequenceBlockKind::Alt, Some("else")),
        "par" => (SequenceBlockKind::Par, Some("and")),
        "par_over" => (SequenceBlockKind::ParOver, Some("and")),
        "critical" => (SequenceBlockKind::Critical, Some("option")),
        "break" => (SequenceBlockKind::Break, None),
        other => {
            return Err(token_error(
                &start,
                format!("unsupported sequence control block {other:?}"),
            ))
        }
    };
    let (label, wrap, fill) = if kind == SequenceBlockKind::Rect {
        let color = take_sequence_line_text(cursor);
        (
            String::new(),
            SequenceTextWrap::Default,
            (!color.is_empty()).then(|| normalize_sequence_color(&color)),
        )
    } else {
        let (label, wrap) = take_sequence_wrapped_text(cursor);
        (label, wrap, None)
    };
    diagram.events.push(SequenceEvent::BlockStart {
        kind: kind.clone(),
        label,
        wrap,
        fill,
    });
    cursor.skip_terminators();

    loop {
        let terminators = match branch_keyword {
            Some(branch) => vec![branch, "end"],
            None => vec!["end"],
        };
        parse_sequence_body(cursor, diagram, participant_indices, &terminators)?;
        if cursor.at_eof() {
            return Err(token_error(
                cursor.current(),
                format!("unterminated {:?} sequence block", kind),
            ));
        }
        if cursor.current().value == "end" {
            cursor.advance();
            diagram.events.push(SequenceEvent::BlockEnd { kind });
            return Ok(());
        }

        let branch = cursor.advance().clone();
        if Some(branch.value.as_str()) != branch_keyword {
            return Err(token_error(
                &branch,
                format!("unexpected sequence block branch {:?}", branch.value),
            ));
        }
        let (label, wrap) = take_sequence_wrapped_text(cursor);
        diagram
            .events
            .push(SequenceEvent::BlockBranch { label, wrap });
        cursor.skip_terminators();
    }
}

fn parse_sequence_message(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    let from = take_sequence_actor_ref(cursor)?;
    let central_source = cursor.consume_if("CENTRAL").is_some();
    let arrow = cursor.advance().clone();
    let (line_style, arrowhead, bidirectional) = match token_name(&arrow) {
        "SOLID_OPEN_ARROW" => (SequenceLineStyle::Solid, SequenceArrowhead::Open, false),
        "DOTTED_OPEN_ARROW" => (SequenceLineStyle::Dotted, SequenceArrowhead::Open, false),
        "SOLID_FILLED_ARROW" => (SequenceLineStyle::Solid, SequenceArrowhead::Filled, false),
        "DOTTED_FILLED_ARROW" => (SequenceLineStyle::Dotted, SequenceArrowhead::Filled, false),
        "BIDIRECTIONAL_SOLID" => (SequenceLineStyle::Solid, SequenceArrowhead::Filled, true),
        "BIDIRECTIONAL_DOTTED" => (SequenceLineStyle::Dotted, SequenceArrowhead::Filled, true),
        "SOLID_CROSS_ARROW" => (SequenceLineStyle::Solid, SequenceArrowhead::Cross, false),
        "DOTTED_CROSS_ARROW" => (SequenceLineStyle::Dotted, SequenceArrowhead::Cross, false),
        "SOLID_POINT_ARROW" => (SequenceLineStyle::Solid, SequenceArrowhead::Point, false),
        "DOTTED_POINT_ARROW" => (SequenceLineStyle::Dotted, SequenceArrowhead::Point, false),
        "SOLID_FILLED_TOP" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::FilledTop,
            false,
        ),
        "SOLID_FILLED_BOTTOM" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::FilledBottom,
            false,
        ),
        "SOLID_STICK_TOP" => (SequenceLineStyle::Solid, SequenceArrowhead::StickTop, false),
        "SOLID_STICK_BOTTOM" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::StickBottom,
            false,
        ),
        "DOTTED_FILLED_TOP" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::FilledTop,
            false,
        ),
        "DOTTED_FILLED_BOTTOM" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::FilledBottom,
            false,
        ),
        "DOTTED_STICK_TOP" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::StickTop,
            false,
        ),
        "DOTTED_STICK_BOTTOM" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::StickBottom,
            false,
        ),
        "SOLID_REVERSE_FILLED_TOP" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::ReverseFilledTop,
            false,
        ),
        "SOLID_REVERSE_FILLED_BOTTOM" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::ReverseFilledBottom,
            false,
        ),
        "SOLID_REVERSE_STICK_TOP" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::ReverseStickTop,
            false,
        ),
        "SOLID_REVERSE_STICK_BOTTOM" => (
            SequenceLineStyle::Solid,
            SequenceArrowhead::ReverseStickBottom,
            false,
        ),
        "DOTTED_REVERSE_FILLED_TOP" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::ReverseFilledTop,
            false,
        ),
        "DOTTED_REVERSE_FILLED_BOTTOM" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::ReverseFilledBottom,
            false,
        ),
        "DOTTED_REVERSE_STICK_TOP" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::ReverseStickTop,
            false,
        ),
        "DOTTED_REVERSE_STICK_BOTTOM" => (
            SequenceLineStyle::Dotted,
            SequenceArrowhead::ReverseStickBottom,
            false,
        ),
        other => {
            return Err(token_error(
                &arrow,
                format!("unsupported sequence arrow {other}"),
            ))
        }
    };
    let central_destination = cursor.consume_if("CENTRAL").is_some();
    let central_connection = match (central_source, central_destination) {
        (false, false) => SequenceCentralConnection::None,
        (true, false) => SequenceCentralConnection::Source,
        (false, true) => SequenceCentralConnection::Destination,
        (true, true) => SequenceCentralConnection::Both,
    };
    let activate = cursor.consume_if("PLUS").is_some();
    let deactivate = if activate {
        false
    } else {
        cursor.consume_if("MINUS").is_some()
    };
    let to = take_sequence_actor_ref(cursor)?;
    cursor
        .consume_if("COLON")
        .ok_or_else(|| token_error(cursor.current(), "expected ':' before sequence message"))?;
    let (label, wrap) = take_sequence_wrapped_text(cursor);
    ensure_sequence_participant(diagram, participant_indices, &from);
    ensure_sequence_participant(diagram, participant_indices, &to);
    diagram.events.push(SequenceEvent::Message {
        from,
        to,
        label,
        wrap,
        line_style,
        arrowhead,
        bidirectional,
        central_connection,
        activate,
        deactivate,
    });
    Ok(())
}

fn parse_sequence_note(
    cursor: &mut TokenCursor,
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
) -> Result<(), ParseError> {
    cursor.advance();
    let placement_token = cursor.advance().clone();
    let placement = match placement_token.value.as_str() {
        "left" => {
            consume_sequence_word(cursor, "of")?;
            SequenceNotePlacement::LeftOf
        }
        "right" => {
            consume_sequence_word(cursor, "of")?;
            SequenceNotePlacement::RightOf
        }
        "over" => SequenceNotePlacement::Over,
        other => {
            return Err(token_error(
                &placement_token,
                format!("invalid note placement {other:?}"),
            ))
        }
    };
    let mut participants = vec![take_sequence_actor_ref(cursor)?];
    if cursor.consume_if("COMMA").is_some() {
        participants.push(take_sequence_actor_ref(cursor)?);
    }
    cursor
        .consume_if("COLON")
        .ok_or_else(|| token_error(cursor.current(), "expected ':' before note text"))?;
    let (text, wrap) = take_sequence_wrapped_text(cursor);
    for participant in &participants {
        ensure_sequence_participant(diagram, participant_indices, participant);
    }
    diagram.events.push(SequenceEvent::Note {
        participants,
        placement,
        text,
        wrap,
    });
    Ok(())
}

fn consume_sequence_word(cursor: &mut TokenCursor, expected: &str) -> Result<(), ParseError> {
    if cursor.current().value == expected {
        cursor.advance();
        Ok(())
    } else {
        Err(token_error(
            cursor.current(),
            format!("expected sequence word {expected:?}"),
        ))
    }
}

fn take_sequence_actor_ref(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let start = cursor.current().clone();
    let mut actor = String::new();
    loop {
        if matches!(
            token_name(cursor.current()),
            "IDENTIFIER" | "WORD" | "NUMBER"
        ) && cursor.current().value != "as"
        {
            if !actor.is_empty() && !actor.ends_with(['-', '=']) {
                actor.push(' ');
            }
            actor.push_str(&cursor.advance().value);
            continue;
        }
        let hyphen_continues_actor = token_name(cursor.current()) == "MINUS"
            && cursor
                .tokens
                .get(cursor.index + 1)
                .is_some_and(|next| matches!(token_name(next), "IDENTIFIER" | "WORD" | "NUMBER"));
        if !actor.is_empty() && hyphen_continues_actor {
            actor.push('-');
            cursor.advance();
            continue;
        }
        let equals_continues_actor = token_name(cursor.current()) == "EQUAL"
            && cursor
                .tokens
                .get(cursor.index + 1)
                .is_some_and(|next| matches!(token_name(next), "IDENTIFIER" | "WORD" | "NUMBER"));
        if !actor.is_empty() && equals_continues_actor {
            actor.push('=');
            cursor.advance();
            continue;
        }
        break;
    }
    if actor.is_empty() {
        return Err(token_error(
            &start,
            "expected sequence participant identifier",
        ));
    }
    Ok(actor)
}

fn take_sequence_line_text(cursor: &mut TokenCursor) -> String {
    let mut text = String::new();
    let mut previous_end_column = None;
    while !cursor.at_eof() && !matches!(token_name(cursor.current()), "NEWLINE" | "SEMICOLON") {
        let token = cursor.advance();
        if let Some(previous_end) = previous_end_column {
            let gap = token.column.saturating_sub(previous_end);
            text.extend(std::iter::repeat_n(' ', gap));
        }
        let value = if token_name(token) == "ENTITY" {
            let inner = token.value.trim_start_matches('#').trim_end_matches(';');
            let html_entity = if inner.chars().all(|character| character.is_ascii_digit()) {
                format!("&#{inner};")
            } else {
                format!("&{inner};")
            };
            commonmark_parser::entities::decode_entity(&html_entity)
        } else {
            token.value.clone()
        };
        text.push_str(&value);
        previous_end_column = Some(token.column + token.value.chars().count());
    }
    decode_mermaid_line_breaks(text)
}

fn take_sequence_wrapped_text(cursor: &mut TokenCursor) -> (String, SequenceTextWrap) {
    let wrap = if token_name(cursor.current()) == "WRAP_DIRECTIVE" {
        let directive = cursor.advance().value.trim_start_matches(':');
        if directive.starts_with("nowrap:") {
            SequenceTextWrap::NoWrap
        } else {
            SequenceTextWrap::Wrap
        }
    } else {
        SequenceTextWrap::Default
    };
    (take_sequence_line_text(cursor), wrap)
}

fn ensure_sequence_participant(
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
    id: &str,
) {
    if !participant_indices.contains_key(id) {
        upsert_sequence_participant(
            diagram,
            participant_indices,
            id.to_string(),
            id.to_string(),
            SequenceTextWrap::Default,
            SequenceParticipantKind::Participant,
        );
    }
}

fn upsert_sequence_participant(
    diagram: &mut SequenceDiagram,
    participant_indices: &mut HashMap<String, usize>,
    id: String,
    label: String,
    label_wrap: SequenceTextWrap,
    kind: SequenceParticipantKind,
) {
    if let Some(&index) = participant_indices.get(&id) {
        diagram.participants[index].label = DiagramLabel::new(label);
        diagram.participants[index].label_wrap = label_wrap;
        diagram.participants[index].kind = kind;
        return;
    }
    participant_indices.insert(id.clone(), diagram.participants.len());
    diagram.participants.push(SequenceParticipant {
        id,
        label: DiagramLabel::new(label),
        label_wrap,
        kind,
        style: None,
        group_id: None,
        links: Vec::new(),
        properties: Vec::new(),
        details_reference: None,
    });
}

// ── pie parser ───────────────────────────────────────────────────────────

/// Parse the grammar-backed Mermaid `pie` family into a `ChartDiagram`.
///
/// Supports metadata, `showData`, and quoted non-negative numeric sections.
pub fn parse_pie(source: &str) -> Result<ChartDiagram, ParseError> {
    parse_mermaid_pie_ast(source)?;

    let mut cursor = TokenCursor::new(tokenize_mermaid_pie(source));
    cursor.skip_terminators();
    cursor.expect_keyword("pie")?;

    let show_data =
        cursor.current().type_ == TokenType::Keyword && cursor.current().value == "showData";
    if show_data {
        cursor.advance();
    }
    cursor.skip_terminators();

    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut slices = Vec::new();
    while !cursor.at_eof() {
        match token_name(cursor.current()) {
            "TITLE" => {
                title = Some(
                    cursor
                        .advance()
                        .value
                        .strip_prefix("title")
                        .expect("Pie grammar emitted a title token")
                        .trim()
                        .to_string(),
                );
                cursor.skip_terminators();
                continue;
            }
            "ACC_TITLE" => {
                accessibility_title = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR" => {
                accessibility_description = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.advance().value.clone();
                let open = value.find('{').expect("accessibility block requires '{'");
                let close = value.rfind('}').expect("accessibility block requires '}'");
                accessibility_description = Some(
                    value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                cursor.skip_terminators();
                continue;
            }
            _ => {}
        }
        let label_token = cursor
            .consume_if("STRING")
            .ok_or_else(|| token_error(cursor.current(), "expected quoted pie slice label"))?;
        cursor
            .consume_if("COLON")
            .ok_or_else(|| token_error(cursor.current(), "expected ':' after pie slice label"))?;
        let value_token = cursor
            .consume_if("NUMBER")
            .ok_or_else(|| token_error(cursor.current(), "expected numeric pie slice value"))?;
        let value = value_token.value.parse::<f64>().map_err(|_| {
            token_error(
                &value_token,
                format!("invalid pie slice value {:?}", value_token.value),
            )
        })?;
        if value < 0.0 {
            return Err(token_error(
                &value_token,
                format!(
                    "pie slice {:?} has negative value {value}; values must be non-negative",
                    unquote_mermaid_string(&label_token.value)
                ),
            ));
        }

        slices.push(PieSlice {
            label: unquote_mermaid_string(&label_token.value),
            value,
        });
        cursor.skip_terminators();
    }

    Ok(ChartDiagram {
        title,
        accessibility_title,
        accessibility_description,
        kind: ChartKind::Pie,
        show_data,
        x_axis: None,
        y_axis: None,
        series: vec![],
        slices,
        sankey_nodes: vec![],
        flows: vec![],
        quadrant_labels: [None, None, None, None],
        quadrant_points: vec![],
        quadrant_config: QuadrantConfig::default(),
        xy_config: XyChartConfig::default(),
        radar_config: RadarConfig::default(),
        orientation: ChartOrientation::Vertical,
    })
}

fn unquote_mermaid_string(raw: &str) -> String {
    let quoted_inner = raw
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(raw);
    let inner = quoted_inner
        .strip_prefix('`')
        .and_then(|value| value.strip_suffix('`'))
        .unwrap_or(quoted_inner);
    let mut result = String::with_capacity(inner.len());
    let mut chars = inner.chars();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }

        match chars.next() {
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some('t') => result.push('\t'),
            Some('"') => result.push('"'),
            Some('\\') => result.push('\\'),
            Some(other) => result.push(other),
            None => result.push('\\'),
        }
    }

    result
}

fn split_quadrant_axis_labels(value: &str) -> Vec<&str> {
    let bytes = value.as_bytes();
    for start in 0..bytes.len() {
        if bytes[start] != b'-' {
            continue;
        }
        let mut end = start;
        while end < bytes.len() && bytes[end] == b'-' {
            end += 1;
        }
        if end - start >= 2 && bytes.get(end) == Some(&b'>') {
            return vec![&value[..start], &value[end + 1..]];
        }
    }
    vec![value]
}

fn quadrant_axis_has_dangling_arrow(value: &str) -> bool {
    let trimmed = value.trim_end();
    let Some(arrow) = trimmed.strip_suffix('>') else {
        return false;
    };
    arrow
        .as_bytes()
        .iter()
        .rev()
        .take_while(|byte| **byte == b'-')
        .count()
        >= 2
}

// ── Sankey parser ─────────────────────────────────────────────────────────

/// Parse Mermaid's three-column Sankey CSV dialect into the shared chart IR.
pub fn parse_sankey(source: &str) -> Result<ChartDiagram, ParseError> {
    parse_mermaid_sankey_ast(source)?;

    let mut cursor = TokenCursor::new(tokenize_mermaid_sankey(source));
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected Sankey header"))?;
    cursor.skip_terminators();

    let mut nodes: Vec<SankeyNode> = Vec::new();
    let mut flows: Vec<SankeyFlow> = Vec::new();

    while !cursor.at_eof() {
        let source_id = parse_sankey_node_field(&mut cursor)?;
        cursor
            .consume_if("COMMA")
            .ok_or_else(|| token_error(cursor.current(), "expected ',' after Sankey source"))?;
        let target_id = parse_sankey_node_field(&mut cursor)?;
        cursor
            .consume_if("COMMA")
            .ok_or_else(|| token_error(cursor.current(), "expected ',' after Sankey target"))?;
        let weight_token = cursor.current().clone();
        let weight_value = parse_sankey_field(&mut cursor)?;
        let weight = weight_value.parse::<f64>().map_err(|_| {
            token_error(
                &weight_token,
                format!("invalid Sankey flow weight {weight_value:?}"),
            )
        })?;

        for id in [&source_id, &target_id] {
            if !nodes.iter().any(|node| node.id == *id) {
                nodes.push(SankeyNode {
                    id: id.clone(),
                    label: Some(id.clone()),
                });
            }
        }
        flows.push(SankeyFlow {
            source: source_id,
            target: target_id,
            weight,
        });
        cursor.skip_terminators();
    }

    Ok(ChartDiagram {
        title: None,
        accessibility_title: None,
        accessibility_description: None,
        kind: ChartKind::Sankey,
        show_data: false,
        x_axis: None,
        y_axis: None,
        series: vec![],
        slices: vec![],
        sankey_nodes: nodes,
        flows,
        quadrant_labels: [None, None, None, None],
        quadrant_points: vec![],
        quadrant_config: QuadrantConfig::default(),
        xy_config: XyChartConfig::default(),
        radar_config: RadarConfig::default(),
        orientation: ChartOrientation::Horizontal,
    })
}

fn parse_sankey_field(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let token = cursor.current().clone();
    if !matches!(token_name(&token), "STRING" | "BARE_FIELD" | "NUMBER") {
        return Err(token_error(&token, "expected Sankey CSV field"));
    }

    Ok(cursor.advance().value.trim().replace("\"\"", "\""))
}

fn parse_sankey_node_field(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    if token_name(cursor.current()) == "COMMA" {
        Ok(String::new())
    } else {
        parse_sankey_field(cursor)
    }
}

// ── GitGraph parser ───────────────────────────────────────────────────────

/// Parse Mermaid GitGraph syntax into the shared temporal IR.
///
/// The grammar and temporal IR preserve Mermaid's complete command surface,
/// including branch order, commit types, and cherry-pick parent metadata.
pub fn parse_gitgraph(source: &str) -> Result<GitDiagram, ParseError> {
    parse_mermaid_gitgraph_ast(source)?;

    let mut cursor = TokenCursor::new(tokenize_mermaid_gitgraph(source));
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected GitGraph header"))?;

    let direction = cursor
        .consume_if("DIRECTION")
        .map(|token| direction_from_token(&token))
        .transpose()?
        .unwrap_or(DiagramDirection::Lr);
    cursor.consume_if("COLON");
    cursor.skip_terminators();

    let mut branches = vec![GitBranch {
        name: "main".to_string(),
        order: None,
    }];
    let mut events = Vec::new();
    let mut current_branch = "main".to_string();
    let mut branch_heads = HashMap::from([("main".to_string(), None::<String>)]);
    let mut commit_parents: HashMap<String, Vec<String>> = HashMap::new();
    let mut commit_branches: HashMap<String, String> = HashMap::new();
    let mut merge_commits: HashMap<String, bool> = HashMap::new();
    let mut sequence = 0_usize;
    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;

    while !cursor.at_eof() {
        let command = cursor.current().clone();
        match token_name(&command) {
            "TITLE" => {
                title = Some(
                    cursor
                        .advance()
                        .value
                        .strip_prefix("title")
                        .expect("GitGraph grammar emitted a title token")
                        .trim()
                        .to_string(),
                );
                cursor.skip_terminators();
                continue;
            }
            "ACC_TITLE" => {
                accessibility_title = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR" => {
                accessibility_description = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.advance().value.clone();
                let open = value.find('{').expect("accessibility block requires '{'");
                let close = value.rfind('}').expect("accessibility block requires '}'");
                accessibility_description = Some(
                    value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                cursor.skip_terminators();
                continue;
            }
            _ => {}
        }
        match command.value.as_str() {
            "commit" => {
                cursor.advance();
                let mut id = None;
                let mut message = None;
                let mut tags = Vec::new();
                let mut type_ = GitCommitType::Normal;
                while !gitgraph_statement_ended(&cursor) {
                    match token_name(cursor.current()) {
                        "ID_ATTR" => {
                            cursor.advance();
                            id = Some(parse_gitgraph_string(&mut cursor, "commit id")?);
                        }
                        "MSG_ATTR" => {
                            cursor.advance();
                            message = Some(parse_gitgraph_string(&mut cursor, "commit message")?);
                        }
                        "TAG_ATTR" => {
                            cursor.advance();
                            tags.push(parse_gitgraph_string(&mut cursor, "commit tag")?);
                        }
                        "TYPE_ATTR" => {
                            cursor.advance();
                            type_ = parse_gitgraph_commit_type(&mut cursor)?;
                        }
                        "STRING" => {
                            message = Some(cursor.advance().value.clone());
                        }
                        _ => return Err(token_error(cursor.current(), "invalid commit attribute")),
                    }
                }
                let resolved_id = id
                    .clone()
                    .unwrap_or_else(|| format!("{sequence}-generated"));
                sequence += 1;
                let parents = branch_heads
                    .get(&current_branch)
                    .and_then(Clone::clone)
                    .into_iter()
                    .collect::<Vec<_>>();
                commit_parents.insert(resolved_id.clone(), parents.clone());
                commit_branches.insert(resolved_id.clone(), current_branch.clone());
                merge_commits.insert(resolved_id.clone(), false);
                branch_heads.insert(current_branch.clone(), Some(resolved_id.clone()));
                events.push(GitEvent::Commit {
                    id,
                    resolved_id,
                    parents,
                    message,
                    tags,
                    branch: current_branch.clone(),
                    type_,
                });
            }
            "branch" => {
                cursor.advance();
                let branch = parse_gitgraph_reference(&mut cursor)?;
                let mut order = None;
                if cursor.consume_if("ORDER_ATTR").is_some() {
                    let token = expect_gitgraph_token(&mut cursor, "INT", "branch order")?;
                    order = Some(token.value.parse::<i64>().map_err(|_| {
                        token_error(&token, format!("invalid branch order {:?}", token.value))
                    })?);
                }
                if branches.iter().any(|candidate| candidate.name == branch) {
                    return Err(token_error(
                        &command,
                        format!("cannot create existing GitGraph branch {branch:?}"),
                    ));
                }
                branches.push(GitBranch {
                    name: branch.clone(),
                    order,
                });
                let head = branch_heads.get(&current_branch).and_then(Clone::clone);
                branch_heads.insert(branch.clone(), head);
                current_branch = branch.clone();
                events.push(GitEvent::Checkout { branch });
            }
            "checkout" | "switch" => {
                cursor.advance();
                let branch = parse_gitgraph_reference(&mut cursor)?;
                if !branches.iter().any(|candidate| candidate.name == branch) {
                    return Err(token_error(
                        &command,
                        format!("cannot checkout unknown GitGraph branch {branch:?}"),
                    ));
                }
                current_branch = branch.clone();
                events.push(GitEvent::Checkout { branch });
            }
            "merge" => {
                cursor.advance();
                let from = parse_gitgraph_reference(&mut cursor)?;
                let mut id = None;
                let mut tags = Vec::new();
                let mut type_ = GitCommitType::Normal;
                while !gitgraph_statement_ended(&cursor) {
                    match token_name(cursor.current()) {
                        "ID_ATTR" => {
                            cursor.advance();
                            id = Some(parse_gitgraph_string(&mut cursor, "merge id")?);
                        }
                        "TAG_ATTR" => {
                            cursor.advance();
                            tags.push(parse_gitgraph_string(&mut cursor, "merge tag")?);
                        }
                        "TYPE_ATTR" => {
                            cursor.advance();
                            type_ = parse_gitgraph_commit_type(&mut cursor)?;
                        }
                        _ => return Err(token_error(cursor.current(), "invalid merge attribute")),
                    }
                }
                if from == current_branch {
                    return Err(token_error(
                        &command,
                        "cannot merge a GitGraph branch into itself",
                    ));
                }
                let current_head = branch_heads
                    .get(&current_branch)
                    .and_then(Clone::clone)
                    .ok_or_else(|| {
                        token_error(&command, "current GitGraph branch has no commits")
                    })?;
                let from_head = branch_heads
                    .get(&from)
                    .ok_or_else(|| {
                        token_error(&command, format!("unknown GitGraph branch {from:?}"))
                    })?
                    .clone()
                    .ok_or_else(|| {
                        token_error(&command, "merged GitGraph branch has no commits")
                    })?;
                if current_head == from_head {
                    return Err(token_error(
                        &command,
                        "GitGraph branches have the same head",
                    ));
                }
                if id
                    .as_ref()
                    .is_some_and(|id| commit_parents.contains_key(id))
                {
                    return Err(token_error(
                        &command,
                        "GitGraph merge commit id already exists",
                    ));
                }
                let resolved_id = id
                    .clone()
                    .unwrap_or_else(|| format!("{sequence}-generated"));
                sequence += 1;
                let parents = vec![current_head, from_head];
                commit_parents.insert(resolved_id.clone(), parents.clone());
                commit_branches.insert(resolved_id.clone(), current_branch.clone());
                merge_commits.insert(resolved_id.clone(), true);
                branch_heads.insert(current_branch.clone(), Some(resolved_id.clone()));
                events.push(GitEvent::Merge {
                    from,
                    id,
                    resolved_id,
                    parents,
                    tags,
                    type_,
                });
            }
            "cherry-pick" => {
                cursor.advance();
                let mut id = None;
                let mut tags = Vec::new();
                let mut parent = None;
                while !gitgraph_statement_ended(&cursor) {
                    match token_name(cursor.current()) {
                        "ID_ATTR" => {
                            cursor.advance();
                            id = Some(parse_gitgraph_string(&mut cursor, "cherry-pick id")?);
                        }
                        "TAG_ATTR" => {
                            cursor.advance();
                            tags.push(parse_gitgraph_string(&mut cursor, "cherry-pick tag")?);
                        }
                        "PARENT_ATTR" => {
                            cursor.advance();
                            parent =
                                Some(parse_gitgraph_string(&mut cursor, "cherry-pick parent")?);
                        }
                        _ => {
                            return Err(token_error(
                                cursor.current(),
                                "invalid cherry-pick attribute",
                            ));
                        }
                    }
                }
                let id = id.ok_or_else(|| {
                    token_error(&command, "GitGraph cherry-pick requires an id attribute")
                })?;
                let source_parents = commit_parents.get(&id).ok_or_else(|| {
                    token_error(
                        &command,
                        "GitGraph cherry-pick source commit does not exist",
                    )
                })?;
                if let Some(parent) = &parent {
                    if !source_parents.contains(parent) {
                        return Err(token_error(
                            &command,
                            "GitGraph cherry-pick parent is not an immediate parent",
                        ));
                    }
                } else if merge_commits.get(&id).copied().unwrap_or(false) {
                    return Err(token_error(
                        &command,
                        "GitGraph merge cherry-pick requires a parent",
                    ));
                }
                if commit_branches.get(&id) == Some(&current_branch) {
                    return Err(token_error(
                        &command,
                        "GitGraph cherry-pick source is already on the current branch",
                    ));
                }
                let current_head = branch_heads
                    .get(&current_branch)
                    .and_then(Clone::clone)
                    .ok_or_else(|| {
                        token_error(&command, "current GitGraph branch has no commits")
                    })?;
                let resolved_id = format!("{sequence}-generated");
                sequence += 1;
                let parents = vec![current_head, id.clone()];
                if tags.is_empty() {
                    tags.push(format!(
                        "cherry-pick:{id}{}",
                        parent
                            .as_ref()
                            .map(|parent| format!("|parent:{parent}"))
                            .unwrap_or_default()
                    ));
                }
                commit_parents.insert(resolved_id.clone(), parents.clone());
                commit_branches.insert(resolved_id.clone(), current_branch.clone());
                merge_commits.insert(resolved_id.clone(), false);
                branch_heads.insert(current_branch.clone(), Some(resolved_id.clone()));
                events.push(GitEvent::CherryPick {
                    id,
                    resolved_id,
                    parents,
                    tags,
                    parent,
                    branch: current_branch.clone(),
                });
            }
            _ => {
                return Err(token_error(
                    &command,
                    format!("unsupported GitGraph command {:?}", command.value),
                ));
            }
        }
        cursor.skip_terminators();
    }

    Ok(GitDiagram {
        title,
        accessibility_title,
        accessibility_description,
        direction,
        branches,
        events,
    })
}

fn gitgraph_statement_ended(cursor: &TokenCursor) -> bool {
    cursor.at_eof() || token_name(cursor.current()) == "NEWLINE"
}

fn parse_gitgraph_reference(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let token = cursor.current().clone();
    if !matches!(
        token_name(&token),
        "REFERENCE" | "PREFIXED_REFERENCE" | "NUMERIC_REFERENCE" | "INT" | "STRING"
    ) {
        return Err(token_error(&token, "expected GitGraph reference"));
    }
    Ok(cursor.advance().value.clone())
}

fn parse_gitgraph_string(
    cursor: &mut TokenCursor,
    description: &str,
) -> Result<String, ParseError> {
    Ok(expect_gitgraph_token(cursor, "STRING", description)?.value)
}

fn parse_gitgraph_commit_type(cursor: &mut TokenCursor) -> Result<GitCommitType, ParseError> {
    let token = expect_gitgraph_token(cursor, "COMMIT_TYPE", "commit type")?;
    match token.value.as_str() {
        "NORMAL" => Ok(GitCommitType::Normal),
        "REVERSE" => Ok(GitCommitType::Reverse),
        "HIGHLIGHT" => Ok(GitCommitType::Highlight),
        _ => Err(token_error(
            &token,
            format!("invalid GitGraph commit type {:?}", token.value),
        )),
    }
}

fn expect_gitgraph_token(
    cursor: &mut TokenCursor,
    name: &str,
    description: &str,
) -> Result<Token, ParseError> {
    cursor
        .consume_if(name)
        .ok_or_else(|| token_error(cursor.current(), format!("expected GitGraph {description}")))
}

// ── Entity-relationship parser ───────────────────────────────────────────

/// Parse Mermaid ER syntax into the shared structural IR.
pub fn parse_er_diagram(source: &str) -> Result<StructuralDiagram, ParseError> {
    let front_matter_title = mermaid_front_matter_value(source, "title");
    let render_config = parse_er_render_config(source);
    let preprocessed = preprocess_mermaid_source(source)?;
    parse_mermaid_er_ast(&preprocessed.source)?;

    let tokens = try_tokenize_mermaid_er(&preprocessed.source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let mut cursor = TokenCursor::new(tokens);
    cursor.skip_terminators();
    cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected erDiagram header"))?;
    cursor.skip_terminators();

    let mut title = front_matter_title;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut nodes: Vec<StructuralNode> = Vec::new();
    let mut node_indices: HashMap<String, usize> = HashMap::new();
    let mut relationships = Vec::new();
    let mut direction = None;
    let mut class_styles: HashMap<String, DiagramStyle> = HashMap::new();
    let mut class_assignments: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    let mut direct_styles: Vec<(Vec<String>, DiagramStyle)> = Vec::new();

    while !cursor.at_eof() {
        match token_name(cursor.current()) {
            "ACC_TITLE" => {
                accessibility_title = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR" => {
                accessibility_description = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
                cursor.skip_terminators();
                continue;
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.advance().value.clone();
                let open = value.find('{').expect("ER accessibility block requires '{'");
                let close = value.rfind('}').expect("ER accessibility block requires '}'");
                accessibility_description = Some(
                    value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                cursor.skip_terminators();
                continue;
            }
            _ => {}
        }
        if matches!(
            token_name(cursor.current()),
            "TITLE_KW" | "DIRECTION_KW" | "CLASSDEF_KW" | "CLASS_KW" | "STYLE_KW"
        ) {
            match token_name(cursor.current()) {
                "TITLE_KW" => {
                    cursor.advance();
                    title = Some(parse_er_line_text(&mut cursor));
                }
                "DIRECTION_KW" => {
                    cursor.advance();
                    direction = Some(direction_from_token(cursor.current())?);
                    cursor.advance();
                }
                "CLASSDEF_KW" => {
                    let token = cursor.advance().clone();
                    let class_names = parse_er_id_list(&mut cursor)?;
                    let style = parse_er_style_tail(&mut cursor, &token)?;
                    for class_name in class_names {
                        class_styles.insert(class_name, style.clone());
                    }
                }
                "CLASS_KW" => {
                    cursor.advance();
                    let node_ids = parse_er_id_list(&mut cursor)?;
                    let class_names = parse_er_id_list(&mut cursor)?;
                    class_assignments.push((node_ids, class_names));
                }
                "STYLE_KW" => {
                    let token = cursor.advance().clone();
                    let node_ids = parse_er_id_list(&mut cursor)?;
                    direct_styles.push((node_ids, parse_er_style_tail(&mut cursor, &token)?));
                }
                _ => return Err(token_error(cursor.current(), "unsupported ER statement")),
            }
            cursor.skip_terminators();
            continue;
        }

        let entity_id = parse_er_name(&mut cursor)?;
        let mut entity_label = entity_id.clone();
        if cursor.consume_if("LBRACKET").is_some() {
            entity_label = normalize_mermaid_line_breaks(&parse_er_name(&mut cursor)?);
            cursor
                .consume_if("RBRACKET")
                .ok_or_else(|| token_error(cursor.current(), "expected ']' after ER alias"))?;
        }
        let entity_classes = consume_er_class_suffix(&mut cursor)?;

        if is_er_cardinality(cursor.current()) {
            let from_mult = parse_er_cardinality(&mut cursor)?;
            let relation_token = cursor.current().clone();
            if !matches!(
                token_name(&relation_token),
                "IDENTIFYING" | "NON_IDENTIFYING"
            ) {
                return Err(token_error(
                    &relation_token,
                    "expected ER relationship type",
                ));
            }
            cursor.advance();
            let to_mult = parse_er_cardinality(&mut cursor)?;
            let target_id = parse_er_name(&mut cursor)?;
            let target_classes = consume_er_class_suffix(&mut cursor)?;
            cursor.consume_if("COLON").ok_or_else(|| {
                token_error(cursor.current(), "expected ':' before ER relationship role")
            })?;
            let label = parse_er_line_text(&mut cursor);

            upsert_er_node(
                &mut nodes,
                &mut node_indices,
                entity_id.clone(),
                entity_label,
            );
            if !entity_classes.is_empty() {
                class_assignments.push((vec![entity_id.clone()], entity_classes));
            }
            upsert_er_node(
                &mut nodes,
                &mut node_indices,
                target_id.clone(),
                target_id.clone(),
            );
            if !target_classes.is_empty() {
                class_assignments.push((vec![target_id.clone()], target_classes));
            }
            relationships.push(StructuralRelationship {
                from: entity_id,
                to: target_id,
                kind: if token_name(&relation_token) == "IDENTIFYING" {
                    RelKind::Association
                } else {
                    RelKind::Dependency
                },
                start_arrow: false,
                end_arrow: true,
                from_group: false,
                to_group: false,
                from_port: None,
                to_port: None,
                routing: StructuralRouting::Direct,
                from_mult: Some(from_mult),
                to_mult: Some(to_mult),
                label: Some(label),
                label_offset_x: 0.0,
                label_offset_y: 0.0,
                metadata: None,
                style: None,
            });
        } else {
            let mut fields = Vec::new();
            if cursor.consume_if("LBRACE").is_some() {
                cursor.skip_terminators();
                while cursor.consume_if("RBRACE").is_none() {
                    if cursor.at_eof() {
                        return Err(token_error(
                            cursor.current(),
                            "unterminated ER attribute block",
                        ));
                    }
                    let mut attribute_type = parse_er_name(&mut cursor)?;
                    if cursor.consume_if("LBRACKET").is_some() {
                        cursor.consume_if("RBRACKET").ok_or_else(|| {
                            token_error(cursor.current(), "expected ']' in ER attribute type")
                        })?;
                        attribute_type.push_str("[]");
                    }
                    if cursor.consume_if("QUESTION").is_some() {
                        attribute_type.push('?');
                    }
                    let attribute_name = parse_er_attribute_name(&mut cursor)?;
                    let mut keys = Vec::new();
                    while token_name(cursor.current()) == "ATTRIBUTE_KEY" {
                        keys.push(cursor.advance().value.clone());
                        if cursor.consume_if("COMMA").is_none() {
                            break;
                        }
                    }
                    let comment = matches!(
                        token_name(cursor.current()),
                        "STRING" | "ENTITY_STRING"
                    )
                    .then(|| cursor.advance().value.clone());
                    let mut field = format!("{attribute_name}: {attribute_type}");
                    if !keys.is_empty() {
                        field.push_str(&format!(" [{}]", keys.join(", ")));
                    }
                    if let Some(comment) = comment {
                        field.push_str(&format!(
                            " - {}",
                            normalize_mermaid_line_breaks(&comment)
                        ));
                    }
                    fields.push(field);
                    cursor.skip_terminators();
                }
            }
            let index = upsert_er_node(
                &mut nodes,
                &mut node_indices,
                entity_id.clone(),
                entity_label,
            );
            if !entity_classes.is_empty() {
                class_assignments.push((vec![entity_id], entity_classes));
            }
            if !fields.is_empty() {
                if let Some(compartment) = nodes[index]
                    .compartments
                    .iter_mut()
                    .find(|compartment| compartment.kind == CompartmentKind::Fields)
                {
                    compartment.entries.extend(fields);
                } else {
                    nodes[index].compartments.push(Compartment {
                        kind: CompartmentKind::Fields,
                        entries: fields,
                    });
                }
            }
        }
        cursor.skip_terminators();
    }

    apply_er_styles(
        &mut nodes,
        &class_styles,
        &class_assignments,
        &direct_styles,
    )?;

    Ok(StructuralDiagram {
        kind: StructuralKind::Er,
        architecture_config: None,
        render_config,
        title,
        accessibility_title,
        accessibility_description,
        direction,
        alignments: Vec::new(),
        nodes,
        groups: vec![],
        relationships,
    })
}

fn parse_er_render_config(source: &str) -> diagram_ir::StructuralRenderConfig {
    let defaults = diagram_ir::StructuralRenderConfig::default();
    diagram_ir::StructuralRenderConfig {
        c4_shape_in_row: None,
        c4_boundary_in_row: None,
        c4_diagram_type: None,
        use_max_width: parse_mermaid_boolean_config(
            source,
            "er",
            "useMaxWidth",
            defaults.use_max_width,
        ),
        html_labels: parse_mermaid_boolean_config(
            source,
            "flowchart",
            "htmlLabels",
            defaults.html_labels,
        ),
    }
}

fn parse_mermaid_boolean_config(source: &str, section: &str, key: &str, fallback: bool) -> bool {
    let front_matter = mermaid_front_matter_section(source, &["config", section]);
    let config = mermaid_directive_object(source, section)
        .or(front_matter.as_deref())
        .unwrap_or("");
    let value = quadrant_directive_value(config, key).or_else(|| {
        config.lines().find_map(|line| {
            let (name, value) = line.trim().split_once(':')?;
            (name.trim() == key)
                .then(|| value.trim().trim_matches(['"', '\'']).to_string())
        })
    });
    value
        .and_then(|value| match value.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
        .unwrap_or(fallback)
}

fn parse_er_name(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let token = cursor.current().clone();
    if !matches!(
        token_name(&token),
        "IDENTIFIER"
            | "NUMBER"
            | "ATTRIBUTE_KEY"
            | "MD_PARENT"
            | "ENTITY_STRING"
            | "TITLE_KW"
            | "DIRECTION_KW"
            | "CLASSDEF_KW"
            | "CLASS_KW"
            | "STYLE_KW"
            | "ESCAPED_ATTRIBUTE"
            | "COMMA_ATTRIBUTE_TYPE"
    ) {
        return Err(token_error(&token, "expected ER name"));
    }
    let value = cursor.advance().value.clone();
    Ok(if token_name(&token) == "ESCAPED_ATTRIBUTE" {
        value.trim_matches('`').to_string()
    } else {
        value
    })
}

fn parse_er_attribute_name(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    if !matches!(
        token_name(cursor.current()),
        "IDENTIFIER"
            | "MD_PARENT"
            | "TITLE_KW"
            | "DIRECTION_KW"
            | "CLASSDEF_KW"
            | "CLASS_KW"
            | "STYLE_KW"
            | "ESCAPED_ATTRIBUTE"
            | "COMMA_ATTRIBUTE_TYPE"
    ) {
        return Err(token_error(
            cursor.current(),
            "expected ER attribute name",
        ));
    }
    let mut name = parse_er_name(cursor)?;
    while cursor.consume_if("LBRACKET").is_some() {
        name.push('[');
        name.push_str(&parse_er_name(cursor)?);
        cursor
            .consume_if("RBRACKET")
            .ok_or_else(|| token_error(cursor.current(), "expected ']' in ER attribute name"))?;
        name.push(']');
    }
    if let Some(suffix) = cursor.consume_if("ATTRIBUTE_SUFFIX") {
        name.push_str(&suffix.value);
    }
    Ok(name)
}

fn consume_er_class_suffix(cursor: &mut TokenCursor) -> Result<Vec<String>, ParseError> {
    if cursor.consume_if("STYLE_SEPARATOR").is_none() {
        return Ok(Vec::new());
    }
    parse_er_id_list(cursor)
}

fn parse_er_id_list(cursor: &mut TokenCursor) -> Result<Vec<String>, ParseError> {
    let mut names = vec![parse_er_name(cursor)?];
    while cursor.consume_if("COMMA").is_some() {
        names.push(parse_er_name(cursor)?);
    }
    Ok(names)
}

fn parse_er_style_tail(
    cursor: &mut TokenCursor,
    statement_token: &Token,
) -> Result<DiagramStyle, ParseError> {
    let mut source = String::new();
    let mut end_column = None;
    while !cursor.at_eof() && token_name(cursor.current()) != "NEWLINE" {
        let token = cursor.advance().clone();
        if let Some(previous_end) = end_column {
            for _ in previous_end..token.column {
                source.push(' ');
            }
        }
        source.push_str(&token.value);
        end_column = Some(token.column + token.value.chars().count());
    }
    if source.trim().is_empty() {
        return Err(token_error(statement_token, "ER style requires declarations"));
    }
    parse_block_style(statement_token, source.trim().trim_end_matches(';'))
}

fn apply_er_styles(
    nodes: &mut [StructuralNode],
    class_styles: &HashMap<String, DiagramStyle>,
    class_assignments: &[(Vec<String>, Vec<String>)],
    direct_styles: &[(Vec<String>, DiagramStyle)],
) -> Result<(), ParseError> {
    if let Some(default_style) = class_styles.get("default") {
        let explicitly_classed = class_assignments
            .iter()
            .flat_map(|(node_ids, _)| node_ids.iter())
            .collect::<HashSet<_>>();
        for node in nodes.iter_mut().filter(|node| !explicitly_classed.contains(&node.id)) {
            merge_state_style(node.style.get_or_insert_default(), default_style);
        }
    }
    for (node_ids, class_names) in class_assignments {
        for node_id in node_ids {
            let node = nodes
                .iter_mut()
                .find(|node| node.id == *node_id)
                .ok_or_else(|| ParseError {
                    message: format!("ER class references an unknown entity {node_id:?}"),
                    line: 1,
                    col: 1,
                })?;
            for class_name in class_names {
                if let Some(style) = class_styles.get(class_name) {
                    merge_state_style(node.style.get_or_insert_default(), style);
                }
            }
        }
    }
    for (node_ids, style) in direct_styles {
        for node_id in node_ids {
            let node = nodes
                .iter_mut()
                .find(|node| node.id == *node_id)
                .ok_or_else(|| ParseError {
                    message: format!("ER style references an unknown entity {node_id:?}"),
                    line: 1,
                    col: 1,
                })?;
            merge_state_style(node.style.get_or_insert_default(), style);
        }
    }
    Ok(())
}

fn is_er_cardinality(token: &Token) -> bool {
    matches!(
        token_name(token),
        "ZERO_OR_ONE" | "ZERO_OR_MORE" | "ONE_OR_MORE" | "ONLY_ONE" | "MD_PARENT"
    ) || (token_name(token) == "NUMBER" && token.value == "1")
}

fn parse_er_cardinality(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let token = cursor.current().clone();
    let normalized = match token_name(&token) {
        "ZERO_OR_ONE" => "0..1",
        "ZERO_OR_MORE" => "0..*",
        "ONE_OR_MORE" => "1..*",
        "ONLY_ONE" => "1",
        "MD_PARENT" => "parent",
        "NUMBER" if token.value == "1" => "1",
        _ => return Err(token_error(&token, "expected ER cardinality")),
    };
    cursor.advance();
    Ok(normalized.to_string())
}

fn parse_er_line_text(cursor: &mut TokenCursor) -> String {
    let mut words = Vec::new();
    while !cursor.at_eof() && token_name(cursor.current()) != "NEWLINE" {
        words.push(cursor.advance().value.clone());
    }
    normalize_mermaid_line_breaks(&words.join(" "))
}

fn upsert_er_node(
    nodes: &mut Vec<StructuralNode>,
    indices: &mut HashMap<String, usize>,
    id: String,
    label: String,
) -> usize {
    if let Some(index) = indices.get(&id).copied() {
        if label != id {
            nodes[index].label = label;
        }
        return index;
    }
    let index = nodes.len();
    indices.insert(id.clone(), index);
    nodes.push(StructuralNode {
        id,
        label,
        stereotype: Some("entity".to_string()),
        node_kind: StructuralNodeKind::Entity,
        metadata: None,
        style: None,
        compartments: Vec::new(),
        parent_group: None,
    });
    index
}

// ── C4 parser ─────────────────────────────────────────────────────────────

/// Parse Mermaid C4 macros into the shared structural IR.
pub fn parse_c4_diagram(source: &str) -> Result<StructuralDiagram, ParseError> {
    let front_matter_title = mermaid_front_matter_value(source, "title");
    let preprocessed = preprocess_mermaid_source(source)?;
    parse_mermaid_c4_ast(&preprocessed.source)?;

    let mut cursor = TokenCursor::new(tokenize_mermaid_c4(&preprocessed.source));
    cursor.skip_terminators();
    let header = cursor
        .consume_if("HEADER")
        .ok_or_else(|| token_error(cursor.current(), "expected C4 diagram header"))?;
    let c4_diagram_type = match header.value.as_str() {
        "C4Context" => C4DiagramType::Context,
        "C4Container" => C4DiagramType::Container,
        "C4Component" => C4DiagramType::Component,
        "C4Dynamic" => C4DiagramType::Dynamic,
        "C4Deployment" => C4DiagramType::Deployment,
        _ => return Err(token_error(&header, "unsupported C4 diagram header")),
    };
    cursor.skip_terminators();

    let mut title = front_matter_title;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut render_config = StructuralRenderConfig {
        c4_diagram_type: Some(c4_diagram_type),
        c4_shape_in_row: Some(4),
        c4_boundary_in_row: Some(2),
        ..StructuralRenderConfig::default()
    };
    let mut nodes = Vec::new();
    let mut node_indices = HashMap::new();
    let mut groups = Vec::new();
    let mut group_stack: Vec<String> = Vec::new();
    let mut relationships = Vec::new();
    let mut direction = None;

    while !cursor.at_eof() {
        match token_name(cursor.current()) {
            "TITLE" => {
                let value = cursor.advance().value.clone();
                title = Some(normalize_mermaid_line_breaks(
                    value.trim_start_matches("title").trim(),
                ));
            }
            "ACC_TITLE" => {
                accessibility_title = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            "ACC_DESCR" => {
                accessibility_description = cursor
                    .advance()
                    .value
                    .split_once(':')
                    .map(|(_, value)| value.trim().to_string());
            }
            "ACC_DESCRIPTION" => {
                accessibility_description = Some(
                    cursor
                        .advance()
                        .value
                        .trim_start_matches("accDescription")
                        .trim()
                        .to_string(),
                );
            }
            "ACC_DESCR_BLOCK" => {
                let value = cursor.advance().value.clone();
                let open = value.find('{').expect("C4 accessibility block requires '{'");
                let close = value.rfind('}').expect("C4 accessibility block requires '}'");
                accessibility_description = Some(
                    value[open + 1..close]
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            "DIRECTION" => {
                let token = cursor.advance();
                direction = match token.value.split_whitespace().last() {
                    Some("TB") => Some(DiagramDirection::Tb),
                    Some("BT") => Some(DiagramDirection::Bt),
                    Some("LR") => Some(DiagramDirection::Lr),
                    Some("RL") => Some(DiagramDirection::Rl),
                    _ => return Err(token_error(token, "unsupported C4 direction")),
                };
            }
            "CONFIG_MACRO" => {
                let macro_token = cursor.advance().clone();
                let args = parse_c4_arguments(&mut cursor)?;
                match macro_token.value.as_str() {
                    "UpdateElementStyle" => {
                        apply_c4_element_style(&args, &mut nodes, &node_indices, &mut groups);
                    }
                    "UpdateRelStyle" => apply_c4_relationship_style(&args, &mut relationships),
                    "UpdateLayoutConfig" => apply_c4_layout_config(&args, &mut render_config),
                    _ => {}
                }
            }
            "RBRACE" => {
                cursor.advance();
                group_stack.pop();
            }
            "BOUNDARY_MACRO" => {
                let macro_token = cursor.advance().clone();
                let args = parse_c4_arguments(&mut cursor)?;
                let id = args.first().cloned().unwrap_or_default();
                if id.is_empty() {
                    return Err(token_error(&macro_token, "C4 boundary requires an alias"));
                }
                let label = args
                    .get(1)
                    .filter(|value| !value.is_empty())
                    .map(|value| normalize_mermaid_line_breaks(value))
                    .unwrap_or_else(|| id.clone());
                upsert_c4_group(&mut groups, StructuralGroup {
                    id: id.clone(),
                    label,
                    stereotype: Some(macro_token.value.clone()),
                    metadata: c4_group_metadata(&macro_token.value, &args),
                    style: None,
                    parent_group: group_stack.last().cloned(),
                });
                cursor.skip_terminators();
                cursor.consume_if("LBRACE").ok_or_else(|| {
                    token_error(cursor.current(), "expected '{' after C4 boundary")
                })?;
                group_stack.push(id);
            }
            "ELEMENT_MACRO" => {
                let macro_token = cursor.advance().clone();
                let args = parse_c4_arguments(&mut cursor)?;
                let id = args.first().cloned().unwrap_or_default();
                if id.is_empty() {
                    return Err(token_error(&macro_token, "C4 element requires an alias"));
                }
                let label = args
                    .get(1)
                    .filter(|value| !value.is_empty())
                    .map(|value| normalize_mermaid_line_breaks(value))
                    .unwrap_or_else(|| id.clone());
                let index = upsert_c4_node(
                    &mut nodes,
                    &mut node_indices,
                    id,
                    label,
                    macro_token.value.clone(),
                    c4_node_metadata(&macro_token.value, &args),
                    group_stack.last().cloned(),
                );
                rebuild_c4_compartments(&mut nodes[index]);
            }
            "RELATION_MACRO" => {
                let macro_token = cursor.advance().clone();
                let args = parse_c4_arguments(&mut cursor)?;
                let relationship_args = if macro_token.value == "RelIndex" {
                    if args.len() < 4 {
                        return Err(token_error(
                            &macro_token,
                            "C4 RelIndex requires an index, source, target, and label",
                        ));
                    }
                    &args[1..]
                } else {
                    &args[..]
                };
                if relationship_args.len() < 3 {
                    return Err(token_error(
                        &macro_token,
                        "C4 relationship requires source, target, and label",
                    ));
                }
                let (start_arrow, end_arrow) = match macro_token.value.as_str() {
                    "BiRel" => (true, true),
                    "Rel_Back" => (true, false),
                    _ => (false, true),
                };
                upsert_c4_relationship(&mut relationships, StructuralRelationship {
                    from: relationship_args[0].clone(),
                    to: relationship_args[1].clone(),
                    kind: RelKind::Association,
                    start_arrow,
                    end_arrow,
                    from_group: false,
                    to_group: false,
                    from_port: None,
                    to_port: None,
                    routing: StructuralRouting::Direct,
                    from_mult: None,
                    to_mult: None,
                    label: Some(normalize_mermaid_line_breaks(&relationship_args[2])),
                    label_offset_x: 0.0,
                    label_offset_y: 0.0,
                    metadata: Some(c4_relationship_metadata(
                        &macro_token.value,
                        relationship_args,
                    )),
                    style: None,
                });
            }
            _ => return Err(token_error(cursor.current(), "unsupported C4 statement")),
        }
        cursor.skip_terminators();
    }

    Ok(StructuralDiagram {
        kind: StructuralKind::C4,
        architecture_config: None,
        render_config,
        title,
        accessibility_title,
        accessibility_description,
        direction,
        alignments: Vec::new(),
        nodes,
        groups,
        relationships,
    })
}

fn parse_c4_arguments(cursor: &mut TokenCursor) -> Result<Vec<String>, ParseError> {
    cursor
        .consume_if("LPAREN")
        .ok_or_else(|| token_error(cursor.current(), "expected '(' after C4 macro"))?;
    let mut args = Vec::new();
    let mut needs_value = true;

    while token_name(cursor.current()) != "RPAREN" {
        if cursor.at_eof() || token_name(cursor.current()) == "NEWLINE" {
            return Err(token_error(cursor.current(), "unterminated C4 arguments"));
        }
        if cursor.consume_if("COMMA").is_some() {
            if needs_value {
                args.push(String::new());
            }
            needs_value = true;
            continue;
        }

        let token = cursor.current().clone();
        let value = match token_name(&token) {
            "KV_KEY" => {
                cursor.advance();
                cursor.consume_if("EQUALS").ok_or_else(|| {
                    token_error(cursor.current(), "expected '=' in C4 keyed argument")
                })?;
                let value = parse_c4_argument_value(cursor)?;
                format!("{}={value}", token.value)
            }
            "STRING" | "IDENTIFIER" | "NUMBER" | "STYLE_FUNCTION" | "HEADER"
            | "ELEMENT_MACRO" | "RELATION_MACRO" | "BOUNDARY_MACRO" | "CONFIG_MACRO" => {
                parse_c4_argument_value(cursor)?
            }
            _ => return Err(token_error(&token, "expected C4 argument")),
        };
        args.push(value);
        needs_value = false;
    }
    cursor.advance();
    Ok(args)
}

fn parse_c4_argument_value(cursor: &mut TokenCursor) -> Result<String, ParseError> {
    let token = cursor.current().clone();
    if !matches!(
        token_name(&token),
        "STRING" | "IDENTIFIER" | "NUMBER" | "STYLE_FUNCTION" | "HEADER"
            | "ELEMENT_MACRO" | "RELATION_MACRO" | "BOUNDARY_MACRO" | "CONFIG_MACRO"
    ) {
        return Err(token_error(&token, "expected C4 argument value"));
    }
    Ok(cursor.advance().value.clone())
}

fn upsert_c4_relationship(
    relationships: &mut Vec<StructuralRelationship>,
    mut relationship: StructuralRelationship,
) {
    let Some(existing) = relationships.iter_mut().find(|existing| {
        existing.from == relationship.from && existing.to == relationship.to
    }) else {
        relationships.push(relationship);
        return;
    };

    // Mermaid mutates an existing endpoint pair, so authored style updates survive redeclaration.
    relationship.label_offset_x = existing.label_offset_x;
    relationship.label_offset_y = existing.label_offset_y;
    relationship.style = existing.style.take();
    *existing = relationship;
}

fn apply_c4_element_style(
    args: &[String],
    nodes: &mut [StructuralNode],
    node_indices: &HashMap<String, usize>,
    groups: &mut [StructuralGroup],
) {
    let Some(id) = args.first() else {
        return;
    };
    if let Some(index) = node_indices.get(id).copied() {
        let mut style = nodes[index].style.clone().unwrap_or_default();
        apply_c4_element_color_arguments(args, &mut style);
        nodes[index].style = Some(style);
        apply_c4_element_metadata_arguments(args, &mut nodes[index]);
        return;
    }
    let Some(group) = groups.iter_mut().find(|group| group.id == *id) else {
        return;
    };
    let mut style = group.style.clone().unwrap_or_default();
    apply_c4_element_color_arguments(args, &mut style);
    group.style = Some(style);
    apply_c4_group_element_metadata_arguments(args, group);
}

fn c4_element_style_argument(args: &[String], key: &str, position: usize) -> Option<String> {
    args.iter()
        .find_map(|argument| {
            argument
                .split_once('=')
                .filter(|(argument_key, value)| *argument_key == key && !value.is_empty())
                .map(|(_, value)| value.to_string())
        })
        .or_else(|| {
            args.get(position)
                .filter(|value| !value.is_empty() && !value.starts_with('$'))
                .cloned()
        })
}

fn apply_c4_style_override_arguments(
    args: &[String],
    overrides: &mut diagram_ir::C4ElementStyleOverrides,
) {
    if let Some(value) = c4_element_style_argument(args, "$shadowing", 4) {
        overrides.shadowing = Some(value);
    }
    if let Some(value) = c4_element_style_argument(args, "$shape", 5) {
        overrides.shape = Some(value);
    }
    if let Some(value) = c4_element_style_argument(args, "$legendText", 8) {
        overrides.legend_text = Some(value);
    }
    if let Some(value) = c4_element_style_argument(args, "$legendSprite", 9) {
        overrides.legend_sprite = Some(value);
    }
}

fn apply_c4_element_metadata_arguments(args: &[String], node: &mut StructuralNode) {
    let Some(StructuralNodeMetadata::C4(metadata)) = node.metadata.as_mut() else { return };
    let technology = c4_element_style_argument(args, "$techn", 7);
    if let Some(value) = c4_element_style_argument(args, "$sprite", 6) {
        metadata.sprite = Some(value);
    }
    if let Some(value) = technology.as_ref() {
        metadata.technology = Some(normalize_mermaid_line_breaks(value));
    }
    apply_c4_style_override_arguments(args, &mut metadata.style_overrides);
    if technology.is_some() {
        rebuild_c4_compartments(node);
    }
}

fn apply_c4_group_element_metadata_arguments(args: &[String], group: &mut StructuralGroup) {
    let Some(metadata) = group.metadata.as_mut() else { return };
    let technology = c4_element_style_argument(args, "$techn", 7);
    let sprite = c4_element_style_argument(args, "$sprite", 6);
    match metadata {
        StructuralGroupMetadata::C4Boundary {
            technology: group_technology,
            sprite: group_sprite,
            style_overrides,
            ..
        }
        | StructuralGroupMetadata::C4DeploymentNode {
            technology: group_technology,
            sprite: group_sprite,
            style_overrides,
            ..
        } => {
            if let Some(value) = technology {
                *group_technology = Some(normalize_mermaid_line_breaks(&value));
            }
            if let Some(value) = sprite {
                *group_sprite = Some(value);
            }
            apply_c4_style_override_arguments(args, style_overrides);
        }
        _ => {}
    }
}

fn c4_node_metadata(macro_name: &str, args: &[String]) -> StructuralNodeMetadata {
    let uses_technology = macro_name.starts_with("Container") || macro_name.starts_with("Component");
    let positional = |position: usize| {
        args.get(position)
            .filter(|value| !value.is_empty() && !value.starts_with('$'))
            .cloned()
    };
    let keyed = |key: &str| {
        args.iter().find_map(|argument| {
            argument
                .split_once('=')
                .filter(|(argument_key, value)| *argument_key == key && !value.is_empty())
                .map(|(_, value)| value.to_string())
        })
    };
    StructuralNodeMetadata::C4(C4NodeMetadata {
        element_type: c4_element_type(macro_name).into(),
        technology: uses_technology
            .then(|| keyed("$techn").or_else(|| positional(2)))
            .flatten()
            .map(|value| normalize_mermaid_line_breaks(&value)),
        description: keyed("$descr")
            .or_else(|| positional(if uses_technology { 3 } else { 2 }))
            .map(|value| normalize_mermaid_line_breaks(&value)),
        sprite: keyed("$sprite").or_else(|| positional(if uses_technology { 4 } else { 3 })),
        tags: keyed("$tags").or_else(|| positional(if uses_technology { 5 } else { 4 })),
        link: keyed("$link").or_else(|| positional(if uses_technology { 6 } else { 5 })),
        style_overrides: Default::default(),
    })
}

fn c4_element_type(macro_name: &str) -> &'static str {
    match macro_name {
        "Person" => "person",
        "Person_Ext" => "external_person",
        "System" => "system",
        "SystemDb" => "system_db",
        "SystemQueue" => "system_queue",
        "System_Ext" => "external_system",
        "SystemDb_Ext" => "external_system_db",
        "SystemQueue_Ext" => "external_system_queue",
        "Container" => "container",
        "ContainerDb" => "container_db",
        "ContainerQueue" => "container_queue",
        "Container_Ext" => "external_container",
        "ContainerDb_Ext" => "external_container_db",
        "ContainerQueue_Ext" => "external_container_queue",
        "Component" => "component",
        "ComponentDb" => "component_db",
        "ComponentQueue" => "component_queue",
        "Component_Ext" => "external_component",
        "ComponentDb_Ext" => "external_component_db",
        "ComponentQueue_Ext" => "external_component_queue",
        _ => "element",
    }
}

fn c4_group_metadata(macro_name: &str, args: &[String]) -> Option<StructuralGroupMetadata> {
    let argument = |key: &str, position: usize| {
        args.iter()
            .find_map(|value| value.split_once('=').filter(|(name, value)| *name == key && !value.is_empty()).map(|(_, value)| value.to_string()))
            .or_else(|| args.get(position).filter(|value| !value.is_empty() && !value.starts_with('$')).cloned())
    };
    match macro_name {
        "Deployment_Node" | "Node" | "Node_L" | "Node_R" => {
            Some(StructuralGroupMetadata::C4DeploymentNode {
                node_type: match macro_name {
                    "Node_L" => diagram_ir::C4DeploymentNodeType::Left,
                    "Node_R" => diagram_ir::C4DeploymentNodeType::Right,
                    _ => diagram_ir::C4DeploymentNodeType::Node,
                },
                technology: argument("$type", 2)
                    .map(|value| normalize_mermaid_line_breaks(&value)),
                description: argument("$descr", 3)
                    .map(|value| normalize_mermaid_line_breaks(&value)),
                sprite: argument("$sprite", 4),
                tags: argument("$tags", 5),
                link: argument("$link", 6),
                style_overrides: Default::default(),
            })
        }
        "Enterprise_Boundary" => Some(StructuralGroupMetadata::C4Boundary {
            boundary_type: "ENTERPRISE".into(),
            technology: None,
            sprite: None,
            tags: argument("$tags", 2),
            link: argument("$link", 3),
            style_overrides: Default::default(),
        }),
        "System_Boundary" => Some(StructuralGroupMetadata::C4Boundary {
            boundary_type: "SYSTEM".into(),
            technology: None,
            sprite: None,
            tags: argument("$tags", 2),
            link: argument("$link", 3),
            style_overrides: Default::default(),
        }),
        "Container_Boundary" => Some(StructuralGroupMetadata::C4Boundary {
            boundary_type: "CONTAINER".into(),
            technology: None,
            sprite: None,
            tags: argument("$tags", 2),
            link: argument("$link", 3),
            style_overrides: Default::default(),
        }),
        "Boundary" => Some(StructuralGroupMetadata::C4Boundary {
            boundary_type: argument("$type", 2).unwrap_or_else(|| "system".into()),
            technology: None,
            sprite: None,
            tags: argument("$tags", 3),
            link: argument("$link", 4),
            style_overrides: Default::default(),
        }),
        _ => None,
    }
}

fn c4_node_kind(macro_name: &str) -> StructuralNodeKind {
    if macro_name.contains("Db") {
        StructuralNodeKind::Database
    } else if macro_name.contains("Queue") {
        StructuralNodeKind::Queue
    } else {
        StructuralNodeKind::Class
    }
}

fn c4_relationship_metadata(
    macro_name: &str,
    args: &[String],
) -> StructuralRelationshipMetadata {
    let positional = |position: usize| {
        args.get(position)
            .filter(|value| !value.is_empty() && !value.starts_with('$'))
            .cloned()
    };
    let keyed = |key: &str| {
        args.iter().find_map(|argument| {
            argument
                .split_once('=')
                .filter(|(argument_key, value)| *argument_key == key && !value.is_empty())
                .map(|(_, value)| value.to_string())
        })
    };
    StructuralRelationshipMetadata::C4(C4RelationshipMetadata {
        direction: match macro_name {
            "Rel_U" | "Rel_Up" => Some(diagram_ir::C4RelationshipDirection::Up),
            "Rel_D" | "Rel_Down" => Some(diagram_ir::C4RelationshipDirection::Down),
            "Rel_L" | "Rel_Left" => Some(diagram_ir::C4RelationshipDirection::Left),
            "Rel_R" | "Rel_Right" => Some(diagram_ir::C4RelationshipDirection::Right),
            _ => None,
        },
        technology: keyed("$techn")
            .or_else(|| positional(3))
            .map(|value| normalize_mermaid_line_breaks(&value)),
        description: keyed("$descr")
            .or_else(|| positional(4))
            .map(|value| normalize_mermaid_line_breaks(&value)),
        sprite: keyed("$sprite").or_else(|| positional(5)),
        tags: keyed("$tags").or_else(|| positional(6)),
        link: keyed("$link").or_else(|| positional(7)),
    })
}

fn rebuild_c4_compartments(node: &mut StructuralNode) {
    let Some(StructuralNodeMetadata::C4(metadata)) = node.metadata.as_ref() else { return };
    let entries = metadata
        .technology
        .iter()
        .map(|technology| format!("[{technology}]"))
        .chain(metadata.description.iter().cloned())
        .collect::<Vec<_>>();
    node.compartments = if entries.is_empty() {
        Vec::new()
    } else {
        vec![Compartment { kind: CompartmentKind::Fields, entries }]
    };
}

fn apply_c4_layout_config(args: &[String], config: &mut StructuralRenderConfig) {
    for (position, argument) in args.iter().enumerate() {
        let (key, value) = argument
            .split_once('=')
            .map_or((None, argument.as_str()), |(key, value)| (Some(key), value));
        let Ok(value) = value.parse::<usize>() else { continue };
        if value == 0 { continue; }
        match key {
            Some("$c4ShapeInRow") => config.c4_shape_in_row = Some(value),
            Some("$c4BoundaryInRow") => config.c4_boundary_in_row = Some(value),
            None if position == 0 => config.c4_shape_in_row = Some(value),
            None if position == 1 => config.c4_boundary_in_row = Some(value),
            _ => {}
        }
    }
}

fn apply_c4_element_color_arguments(args: &[String], style: &mut DiagramStyle) {
    for (position, argument) in args.iter().skip(1).enumerate() {
        let (key, value) = argument
            .split_once('=')
            .map_or_else(|| (None, argument.as_str()), |(key, value)| (Some(key), value));
        let color = sanitize_railroad_color(Some(value), "");
        if color.is_empty() {
            continue;
        }
        match key {
            Some("$bgColor") => style.fill = Some(color),
            Some("$fontColor") => style.text_color = Some(color),
            Some("$borderColor") => style.stroke = Some(color),
            None if position == 0 => style.fill = Some(color),
            None if position == 1 => style.text_color = Some(color),
            None if position == 2 => style.stroke = Some(color),
            _ => {}
        }
    }
}

fn apply_c4_relationship_style(args: &[String], relationships: &mut [StructuralRelationship]) {
    let Some(relationship) = relationships.iter_mut().find(|relationship| {
        args.first() == Some(&relationship.from) && args.get(1) == Some(&relationship.to)
    }) else {
        return;
    };
    let mut style = relationship.style.clone().unwrap_or_default();
    for (position, argument) in args.iter().skip(2).enumerate() {
        let (key, value) = argument
            .split_once('=')
            .map_or_else(|| (None, argument.as_str()), |(key, value)| (Some(key), value));
        if key == Some("$offsetX") || (key.is_none() && position == 2) {
            if let Ok(offset) = value.parse::<i64>() {
                relationship.label_offset_x = offset as f64;
            }
            continue;
        }
        if key == Some("$offsetY") || (key.is_none() && position == 3) {
            if let Ok(offset) = value.parse::<i64>() {
                relationship.label_offset_y = offset as f64;
            }
            continue;
        }
        let color = sanitize_railroad_color(Some(value), "");
        if color.is_empty() {
            continue;
        }
        match key {
            Some("$textColor") => style.text_color = Some(color),
            Some("$lineColor") => {
                style.fill = Some(color.clone());
                style.stroke = Some(color);
            }
            None if position == 0 => style.text_color = Some(color),
            None if position == 1 => {
                style.fill = Some(color.clone());
                style.stroke = Some(color);
            }
            _ => {}
        }
    }
    relationship.style = Some(style);
}

fn upsert_c4_node(
    nodes: &mut Vec<StructuralNode>,
    indices: &mut HashMap<String, usize>,
    id: String,
    label: String,
    stereotype: String,
    metadata: StructuralNodeMetadata,
    parent_group: Option<String>,
) -> usize {
    if let Some(index) = indices.get(&id).copied() {
        let node = &mut nodes[index];
        let style = node.style.take();
        let style_overrides = match node.metadata.as_mut() {
            Some(StructuralNodeMetadata::C4(metadata)) => {
                std::mem::take(&mut metadata.style_overrides)
            }
            _ => Default::default(),
        };
        let mut metadata = metadata;
        if let StructuralNodeMetadata::C4(c4_metadata) = &mut metadata {
            c4_metadata.style_overrides = style_overrides;
        }
        *node = StructuralNode {
            id,
            label,
            stereotype: Some(stereotype.clone()),
            node_kind: c4_node_kind(&stereotype),
            metadata: Some(metadata),
            style,
            compartments: Vec::new(),
            parent_group,
        };
        return index;
    }
    let index = nodes.len();
    indices.insert(id.clone(), index);
    let node_kind = c4_node_kind(&stereotype);
    nodes.push(StructuralNode {
        id,
        label,
        stereotype: Some(stereotype),
        node_kind,
        metadata: Some(metadata),
        style: None,
        compartments: Vec::new(),
        parent_group,
    });
    index
}

fn upsert_c4_group(groups: &mut Vec<StructuralGroup>, mut group: StructuralGroup) {
    let Some(existing) = groups.iter_mut().find(|existing| existing.id == group.id) else {
        groups.push(group);
        return;
    };

    let style_overrides = match existing.metadata.as_mut() {
        Some(StructuralGroupMetadata::C4Boundary { style_overrides, .. })
        | Some(StructuralGroupMetadata::C4DeploymentNode { style_overrides, .. }) => {
            std::mem::take(style_overrides)
        }
        _ => Default::default(),
    };
    match group.metadata.as_mut() {
        Some(StructuralGroupMetadata::C4Boundary {
            style_overrides: replacement,
            ..
        })
        | Some(StructuralGroupMetadata::C4DeploymentNode {
            style_overrides: replacement,
            ..
        }) => *replacement = style_overrides,
        _ => {}
    }
    group.style = existing.style.take();
    *existing = group;
}

// ── gantt parser ──────────────────────────────────────────────────────────

/// Parse a Mermaid `gantt` block into a `GanttDiagram`.
///
/// Handles:
/// ```text
/// gantt
///   title Project Timeline
///   dateFormat YYYY-MM-DD
///   section Phase 1
///     Task A :done, t1, 2026-01-01, 5d
///     Task B :t2, after t1, 3d
/// ```
pub fn parse_gantt(source: &str) -> Result<GanttDiagram, ParseError> {
    parse_mermaid_gantt_ast(source)?;
    let preprocessed = preprocess_mermaid_source(source)?;
    let tokens = try_tokenize_mermaid_gantt(&preprocessed.source).map_err(|message| ParseError {
        message,
        line: 1,
        col: 1,
    })?;
    let mut date_format = GanttDateFormat::default();
    let mut title = None;
    let mut accessibility_title = None;
    let mut accessibility_description = None;
    let mut config = GanttConfig::default();
    if preprocessed.display_mode.as_deref() == Some("compact") {
        config.display_mode = GanttDisplayMode::Compact;
    }
    let mut sections: Vec<GanttSection> = Vec::new();
    let mut current_section: Option<GanttSection> = None;
    let mut previous_task_id = None;
    let mut generated_task_count = 0;

    for token in tokens {
        match token.type_name.as_deref() {
            Some("TITLE_STATEMENT") => {
                title = Some(normalize_gantt_prefixed_label(
                    token.value["title".len()..].trim(),
                ));
            }
            Some("ACC_TITLE_STATEMENT") => {
                accessibility_title = gantt_metadata_value(&token);
            }
            Some("ACC_DESCR_STATEMENT") => {
                accessibility_description = gantt_metadata_value(&token);
            }
            Some("ACC_DESCR_BLOCK") => {
                let open = token.value.find('{').expect("grammar requires '{'");
                let close = token.value.rfind('}').expect("grammar requires '}'");
                accessibility_description = Some(token.value[open + 1..close].trim().to_string());
            }
            Some("DATE_FORMAT_STATEMENT") => {
                date_format = parse_gantt_date_format(&token, token.value["dateFormat".len()..].trim())?;
            }
            Some("AXIS_FORMAT_STATEMENT") => {
                config.axis_format = Some(gantt_statement_value(&token, "axisFormat"));
            }
            Some("TICK_INTERVAL_STATEMENT") => {
                config.tick_interval = Some(gantt_statement_value(&token, "tickInterval"));
            }
            Some("INCLUDES_STATEMENT") => {
                merge_gantt_calendar_tokens(&mut config.includes, &gantt_statement_value(&token, "includes"));
            }
            Some("EXCLUDES_STATEMENT") => {
                merge_gantt_calendar_tokens(&mut config.excludes, &gantt_statement_value(&token, "excludes"));
            }
            Some("INCLUSIVE_END_DATES") => config.inclusive_end_dates = true,
            Some("TOP_AXIS") => config.top_axis = true,
            Some("TODAY_MARKER_STATEMENT") => {
                config.today_marker = Some(gantt_statement_value(&token, "todayMarker"));
            }
            Some("WEEKDAY_STATEMENT") => {
                config.weekday = Some(gantt_statement_value(&token, "weekday").to_ascii_lowercase());
            }
            Some("WEEKEND_STATEMENT") => {
                config.weekend = Some(gantt_statement_value(&token, "weekend").to_ascii_lowercase());
            }
            Some("SECTION_STATEMENT") => {
                if let Some(section) = current_section.take() {
                    sections.push(section);
                }
                current_section = Some(GanttSection {
                    label: Some(normalize_gantt_prefixed_label(
                        token.value["section".len()..].trim(),
                    )),
                    tasks: vec![],
                });
            }
            Some("TASK_STATEMENT") => {
                let task = parse_gantt_task(
                    &token,
                    previous_task_id.as_deref(),
                    &mut generated_task_count,
                    &date_format,
                )?;
                previous_task_id = Some(task.id.clone());
                let sec = current_section.get_or_insert_with(|| GanttSection {
                    label: None,
                    tasks: vec![],
                });
                sec.tasks.push(task);
            }
            Some("CLICK_STATEMENT") => {
                apply_gantt_interaction(&token, &mut sections, current_section.as_mut())?;
            }
            _ => {}
        }
    }
    if let Some(sec) = current_section {
        sections.push(sec);
    }
    validate_gantt_dependencies(&sections)?;
    validate_gantt_calendar(&config, &sections)?;

    Ok(GanttDiagram {
        title,
        accessibility_title,
        accessibility_description,
        date_format,
        config,
        sections,
    })
}

fn validate_gantt_calendar(
    config: &GanttConfig,
    sections: &[GanttSection],
) -> Result<(), ParseError> {
    if !sections
        .iter()
        .flat_map(|section| &section.tasks)
        .any(|task| task.end.is_none() && task.duration.value > 0.0)
    {
        return Ok(());
    }

    let mut excluded = config
        .excludes
        .iter()
        .filter(|value| matches!(value.as_str(),
            "monday" | "tuesday" | "wednesday" | "thursday" |
            "friday" | "saturday" | "sunday"))
        .map(String::as_str)
        .collect::<HashSet<_>>();
    if config.excludes.iter().any(|value| value == "weekends") {
        if config.weekend.as_deref() == Some("friday") {
            excluded.extend(["friday", "saturday"]);
        } else {
            excluded.extend(["saturday", "sunday"]);
        }
    }
    if excluded.len() == 7 && config.includes.is_empty() {
        return Err(ParseError {
            message: "Failed to find a valid Gantt date".into(),
            line: 1,
            col: 1,
        });
    }
    Ok(())
}

fn parse_gantt_date_format(token: &Token, source: &str) -> Result<GanttDateFormat, ParseError> {
    if source.is_empty() { return Err(token_error(token, "Gantt dateFormat cannot be empty")); }
    if source == "yyyy-mm-dd" {
        return Ok(GanttDateFormat { source: source.into(), ..GanttDateFormat::default() });
    }
    let mut parts = Vec::new();
    let mut index = 0;
    while index < source.len() {
        let remaining = &source[index..];
        if let Some(literal) = remaining.strip_prefix('[') {
            let close = literal.find(']').ok_or_else(|| token_error(token, "unterminated Gantt dateFormat literal"))?;
            parts.push(GanttDateFormatPart::Literal(literal[..close].to_string()));
            index += close + 2;
            continue;
        }
        let known = [
            ("YYYY", GanttDateFormatPart::Year4), ("MMMM", GanttDateFormatPart::MonthLong),
            ("dddd", GanttDateFormatPart::WeekdayLong),
            ("MMM", GanttDateFormatPart::MonthShort), ("SSS", GanttDateFormatPart::Millisecond),
            ("SS", GanttDateFormatPart::Millisecond2),
            ("ddd", GanttDateFormatPart::WeekdayShort),
            ("dd", GanttDateFormatPart::WeekdayMin),
            ("ZZ", GanttDateFormatPart::TimezoneOffsetCompact),
            ("hh", GanttDateFormatPart::Hour12Padded),
            ("YY", GanttDateFormatPart::Year2), ("MM", GanttDateFormatPart::Month2),
            ("Do", GanttDateFormatPart::DayOrdinal),
            ("DD", GanttDateFormatPart::Day2), ("HH", GanttDateFormatPart::Hour24),
            ("mm", GanttDateFormatPart::Minute), ("ss", GanttDateFormatPart::Second),
            ("M", GanttDateFormatPart::Month), ("D", GanttDateFormatPart::Day),
            ("S", GanttDateFormatPart::Millisecond1),
            ("d", GanttDateFormatPart::WeekdayNumber),
            ("H", GanttDateFormatPart::Hour24Unpadded),
            ("h", GanttDateFormatPart::Hour12),
            ("m", GanttDateFormatPart::MinuteUnpadded),
            ("s", GanttDateFormatPart::SecondUnpadded),
            ("Q", GanttDateFormatPart::Quarter),
            ("Y", GanttDateFormatPart::YearSigned),
            ("A", GanttDateFormatPart::MeridiemUpper),
            ("a", GanttDateFormatPart::MeridiemLower),
            ("Z", GanttDateFormatPart::TimezoneOffsetColon),
            ("X", GanttDateFormatPart::UnixSeconds), ("x", GanttDateFormatPart::UnixMilliseconds),
        ];
        if let Some((name, part)) = known.into_iter().find(|(name, _)| remaining.starts_with(name)) {
            parts.push(part);
            index += name.len();
            continue;
        }
        let character = remaining.chars().next().expect("index is within source");
        if character.is_ascii_alphabetic() {
            return Err(token_error(token, format!("unsupported Gantt dateFormat token starting at {remaining:?}")));
        }
        match parts.last_mut() {
            Some(GanttDateFormatPart::Literal(literal)) => literal.push(character),
            _ => parts.push(GanttDateFormatPart::Literal(character.to_string())),
        }
        index += character.len_utf8();
    }
    let timestamp_parts = parts.iter().filter(|part| matches!(part,
        GanttDateFormatPart::UnixSeconds | GanttDateFormatPart::UnixMilliseconds)).count();
    if timestamp_parts > 0 && parts.len() != 1 {
        return Err(token_error(token, "Gantt Unix timestamp formats cannot be combined"));
    }
    Ok(GanttDateFormat { source: source.to_string(), parts })
}

fn gantt_date_matches_format(value: &str, format: &GanttDateFormat) -> bool {
    let mut rest = value;
    let seconds_only = format.parts.as_slice() == [GanttDateFormatPart::Second];
    for part in &format.parts {
        let consumed = match part {
            GanttDateFormatPart::Literal(literal) => {
                let Some(next) = rest.strip_prefix(literal) else { return false };
                rest = next;
                continue;
            }
            GanttDateFormatPart::YearSigned => consume_signed_digits(rest),
            GanttDateFormatPart::Year4 => consume_digits(rest, 4, 4),
            GanttDateFormatPart::Year2 => consume_digits(rest, 2, 2),
            GanttDateFormatPart::Quarter => consume_quarter(rest),
            GanttDateFormatPart::Month | GanttDateFormatPart::Day => consume_digits(rest, 1, 2),
            GanttDateFormatPart::DayOrdinal => consume_ordinal_day(rest),
            GanttDateFormatPart::Month2 | GanttDateFormatPart::Day2 | GanttDateFormatPart::Hour24
                | GanttDateFormatPart::Minute => consume_digits(rest, 2, 2),
            GanttDateFormatPart::Hour24Unpadded | GanttDateFormatPart::MinuteUnpadded
                | GanttDateFormatPart::SecondUnpadded => consume_digits(rest, 1, 2),
            GanttDateFormatPart::Hour12 => consume_digits(rest, 1, 2),
            GanttDateFormatPart::Hour12Padded => consume_digits(rest, 2, 2),
            GanttDateFormatPart::Second if seconds_only => consume_digits(rest, 1, 2),
            GanttDateFormatPart::Second => consume_digits(rest, 2, 2),
            GanttDateFormatPart::Millisecond1 => consume_digits(rest, 1, 1),
            GanttDateFormatPart::Millisecond2 => consume_digits(rest, 2, 2),
            GanttDateFormatPart::Millisecond => consume_digits(rest, 3, 3),
            GanttDateFormatPart::MonthShort => consume_letters(rest, 3, 3),
            GanttDateFormatPart::MonthLong => consume_letters(rest, 3, 9),
            GanttDateFormatPart::WeekdayNumber => consume_weekday_number(rest),
            GanttDateFormatPart::WeekdayMin => consume_letters(rest, 2, 2),
            GanttDateFormatPart::WeekdayShort => consume_letters(rest, 3, 3),
            GanttDateFormatPart::WeekdayLong => consume_letters(rest, 6, 9),
            GanttDateFormatPart::MeridiemUpper => consume_meridiem(rest, true),
            GanttDateFormatPart::MeridiemLower => consume_meridiem(rest, false),
            GanttDateFormatPart::TimezoneOffsetColon => consume_timezone_offset(rest, true),
            GanttDateFormatPart::TimezoneOffsetCompact => consume_timezone_offset(rest, false),
            GanttDateFormatPart::UnixSeconds | GanttDateFormatPart::UnixMilliseconds => consume_signed_digits(rest),
        };
        let Some(length) = consumed else { return false };
        rest = &rest[length..];
    }
    rest.is_empty()
}

fn consume_quarter(value: &str) -> Option<usize> {
    matches!(value.as_bytes().first(), Some(b'1'..=b'4')).then_some(1)
}

fn consume_weekday_number(value: &str) -> Option<usize> {
    matches!(value.as_bytes().first(), Some(b'0'..=b'6')).then_some(1)
}

fn consume_ordinal_day(value: &str) -> Option<usize> {
    let digits = consume_digits(value, 1, 2)?;
    let day = value[..digits].parse::<u8>().ok()?;
    if !(1..=31).contains(&day) { return None; }
    let suffix = ordinal_suffix(i64::from(day));
    value[digits..].starts_with(suffix).then_some(digits + suffix.len())
}

fn ordinal_suffix(value: i64) -> &'static str {
    if (11..=13).contains(&(value % 100)) { return "th"; }
    match value % 10 { 1 => "st", 2 => "nd", 3 => "rd", _ => "th" }
}

fn consume_meridiem(value: &str, uppercase: bool) -> Option<usize> {
    let valid = if uppercase {
        value.starts_with("AM") || value.starts_with("PM")
    } else {
        value.starts_with("am") || value.starts_with("pm")
    };
    valid.then_some(2)
}

fn consume_timezone_offset(value: &str, colon: bool) -> Option<usize> {
    if value.starts_with('Z') { return Some(1); }
    let bytes = value.as_bytes();
    if !matches!(bytes.first(), Some(b'+') | Some(b'-')) { return None; }
    let expected = if colon { 6 } else { 5 };
    if bytes.len() < expected { return None; }
    if colon && bytes.get(3) != Some(&b':') { return None; }
    let hour = &value[1..3];
    let minute = if colon { &value[4..6] } else { &value[3..5] };
    (hour.bytes().all(|byte| byte.is_ascii_digit())
        && minute.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(expected)
}

fn consume_digits(value: &str, minimum: usize, maximum: usize) -> Option<usize> {
    let count = value.bytes().take(maximum).take_while(u8::is_ascii_digit).count();
    (count >= minimum).then_some(count)
}

fn consume_letters(value: &str, minimum: usize, maximum: usize) -> Option<usize> {
    let count = value.bytes().take(maximum).take_while(u8::is_ascii_alphabetic).count();
    (count >= minimum).then_some(count)
}

fn consume_signed_digits(value: &str) -> Option<usize> {
    let sign = usize::from(value.starts_with(['+', '-']));
    let digits = value[sign..].bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then_some(sign + digits)
}

fn validate_gantt_dependencies(sections: &[GanttSection]) -> Result<(), ParseError> {
    let tasks = sections.iter().flat_map(|section| section.tasks.iter()).collect::<Vec<_>>();
    let mut unique_tasks = HashMap::new();
    for task in &tasks {
        if let Some(previous) = unique_tasks.insert(task.id.as_str(), *task) {
            if !previous.tags.vertical || !task.tags.vertical {
                return Err(ParseError { message: "duplicate Gantt task id".into(), line: 1, col: 1 });
            }
        }
    }
    let ids = unique_tasks.keys().copied().collect::<HashSet<_>>();
    for task in &tasks {
        for dependency in &task.dependencies {
            if !ids.contains(dependency.as_str()) {
                return Err(ParseError {
                    message: format!("unknown Gantt task id {dependency:?}"),
                    line: 1,
                    col: 1,
                });
            }
        }
        if let Some(TaskEnd::Until(dependencies)) = &task.end {
            for dependency in dependencies {
                if !ids.contains(dependency.as_str()) {
                    return Err(ParseError {
                        message: format!("unknown Gantt task id {dependency:?}"),
                        line: 1,
                        col: 1,
                    });
                }
            }
        }
    }

    let starts = tasks.iter().map(|task| (task.id.as_str(), &task.start)).collect::<HashMap<_, _>>();
    fn visit<'a>(
        id: &'a str,
        starts: &HashMap<&'a str, &'a TaskStart>,
        visiting: &mut HashSet<&'a str>,
        visited: &mut HashSet<&'a str>,
    ) -> bool {
        if visited.contains(id) { return false; }
        if !visiting.insert(id) { return true; }
        if let Some(TaskStart::After(dependencies)) = starts.get(id) {
            if dependencies.iter().any(|dependency| visit(dependency, starts, visiting, visited)) {
                return true;
            }
        }
        visiting.remove(id);
        visited.insert(id);
        false
    }
    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    if starts.keys().any(|id| visit(id, &starts, &mut visiting, &mut visited)) {
        return Err(ParseError { message: "cyclic Gantt after dependency".into(), line: 1, col: 1 });
    }
    Ok(())
}

fn gantt_statement_value(token: &Token, keyword: &str) -> String {
    token.value[keyword.len()..].trim().to_string()
}

fn merge_gantt_calendar_tokens(target: &mut Vec<String>, source: &str) {
    for value in source
        .to_ascii_lowercase()
        .split(|character: char| character.is_whitespace() || character == ',')
        .filter(|value| !value.is_empty())
    {
        if !target.iter().any(|existing| existing == value) {
            target.push(value.to_string());
        }
    }
}

fn gantt_metadata_value(token: &Token) -> Option<String> {
    token
        .value
        .split_once(':')
        .map(|(_, value)| value.trim().to_string())
}

fn normalize_gantt_prefixed_label(value: &str) -> String {
    normalize_mermaid_line_breaks(
        value
            .trim_start_matches([';', '#'])
            .trim_start(),
    )
}

fn apply_gantt_interaction(
    token: &Token,
    sections: &mut [GanttSection],
    current_section: Option<&mut GanttSection>,
) -> Result<(), ParseError> {
    let rest = token.value["click".len()..].trim();
    let (task_id, commands) = rest
        .split_once(char::is_whitespace)
        .ok_or_else(|| token_error(token, "Gantt click requires href or call"))?;
    let lowercase = commands.to_ascii_lowercase();

    let link = find_gantt_command(&lowercase, "href")
        .map(|index| {
            let value = commands[index + "href".len()..].trim_start();
            let quoted = value
                .strip_prefix('"')
                .ok_or_else(|| token_error(token, "Gantt href requires a quoted URL"))?;
            let close = quoted
                .find('"')
                .ok_or_else(|| token_error(token, "unterminated Gantt href URL"))?;
            Ok(quoted[..close].to_string())
        })
        .transpose()?;

    let callback = find_gantt_command(&lowercase, "call")
        .map(|index| {
            let value = commands[index + "call".len()..].trim_start();
            let open = value
                .find('(')
                .ok_or_else(|| token_error(token, "Gantt callback requires parentheses"))?;
            let close = value[open + 1..]
                .find(')')
                .map(|index| open + 1 + index)
                .ok_or_else(|| token_error(token, "unterminated Gantt callback arguments"))?;
            let name = value[..open].trim();
            if name.is_empty() {
                return Err(token_error(token, "Gantt callback name cannot be empty"));
            }
            let args = value[open + 1..close].trim();
            Ok((
                name.to_string(),
                (!args.is_empty()).then(|| args.to_string()),
            ))
        })
        .transpose()?;

    if link.is_none() && callback.is_none() {
        return Err(token_error(token, "Gantt click requires href or call"));
    }
    let task = current_section
        .into_iter()
        .chain(sections.iter_mut())
        .flat_map(|section| section.tasks.iter_mut())
        .find(|task| task.id == task_id)
        .ok_or_else(|| token_error(token, format!("unknown Gantt task id {task_id:?}")))?;
    task.link = link;
    if let Some((name, args)) = callback {
        task.callback = Some(name);
        task.callback_args = args;
    }
    Ok(())
}

fn find_gantt_command(source: &str, command: &str) -> Option<usize> {
    source.match_indices(command).find_map(|(index, _)| {
        let before = source[..index].chars().next_back();
        let after = source[index + command.len()..].chars().next();
        (before.is_none_or(char::is_whitespace) && after.is_some_and(char::is_whitespace))
            .then_some(index)
    })
}

/// Parse a single Gantt task line.
///
/// Formats include explicit IDs (`id, start, end`), generated IDs
/// (`start, end`), and sequential tasks (`end`) that follow the prior task.
fn parse_gantt_task(
    token: &Token,
    previous_task_id: Option<&str>,
    generated_task_count: &mut usize,
    date_format: &GanttDateFormat,
) -> Result<GanttTask, ParseError> {
    let colon = token
        .value
        .find(':')
        .expect("task statement grammar requires ':'");
    let label = normalize_gantt_prefixed_label(token.value[..colon].trim());
    let rest = token.value[colon + 1..].trim();
    if label.is_empty() {
        return Err(token_error(token, "Gantt task label cannot be empty"));
    }

    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    if parts.is_empty() || parts[0].is_empty() {
        return Err(token_error(token, "Gantt task data cannot be empty"));
    }

    let mut tags = GanttTaskTags::default();
    let mut first_data = 0;
    while first_data < parts.len() && apply_gantt_task_tag(parts[first_data], &mut tags) {
        first_data += 1;
    }
    let remaining = &parts[first_data..];

    if remaining.iter().any(|part| part.is_empty()) {
        return Err(token_error(token, "Gantt task data cannot be empty"));
    }
    let generated_id = |counter: &mut usize| {
        *counter += 1;
        format!("task{counter}")
    };
    let (id, start_data, end_data) = match remaining {
        [end] => {
            let previous = previous_task_id.ok_or_else(|| {
                token_error(token, "sequential Gantt task requires a previous task")
            })?;
            (generated_id(generated_task_count), format!("after {previous}"), *end)
        }
        [start, end] => (generated_id(generated_task_count), (*start).to_string(), *end),
        [id, start, end] => ((*id).to_string(), (*start).to_string(), *end),
        _ => return Err(token_error(token, "invalid Gantt task field count")),
    };
    let start = parse_gantt_task_start(token, &start_data, date_format)?;
    let (duration, end) = parse_gantt_task_end(token, end_data, date_format)?;

    Ok(GanttTask {
        id,
        label,
        dependencies: match &start {
            TaskStart::After(ids) => ids.clone(),
            TaskStart::Date(_) => Vec::new(),
        },
        start,
        duration,
        end,
        tags,
        link: None,
        callback: None,
        callback_args: None,
    })
}

fn apply_gantt_task_tag(value: &str, tags: &mut GanttTaskTags) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "active" => tags.active = true,
        "done" => tags.done = true,
        "crit" => tags.critical = true,
        "milestone" => tags.milestone = true,
        "vert" => tags.vertical = true,
        _ => return false,
    }
    true
}

fn parse_gantt_task_start(token: &Token, value: &str, date_format: &GanttDateFormat) -> Result<TaskStart, ParseError> {
    if let Some(ids) = value.strip_prefix("after ") {
        let dependencies = gantt_dependency_ids(ids);
        if dependencies.is_empty() {
            return Err(token_error(token, "Gantt after requires at least one task id"));
        }
        Ok(TaskStart::After(dependencies))
    } else if gantt_date_matches_format(value, date_format)
        || gantt_date_matches_three_digit_year_fallback(value, date_format)
    {
        Ok(TaskStart::Date(value.to_string()))
    } else {
        Err(token_error(token, "Gantt task start does not match dateFormat"))
    }
}

fn parse_gantt_task_end(
    token: &Token,
    value: &str,
    date_format: &GanttDateFormat,
) -> Result<(GanttDuration, Option<TaskEnd>), ParseError> {
    if let Some(ids) = value.strip_prefix("until ") {
        let dependencies = gantt_dependency_ids(ids);
        if dependencies.is_empty() {
            return Err(token_error(token, "Gantt until requires at least one task id"));
        }
        Ok((GanttDuration::default(), Some(TaskEnd::Until(dependencies))))
    } else if gantt_date_matches_format(value, date_format)
        || gantt_date_matches_three_digit_year_fallback(value, date_format)
    {
        Ok((GanttDuration::default(), Some(TaskEnd::Date(value.to_string()))))
    } else if let Some(duration) = parse_duration(value).filter(|duration| duration.value >= 0.0) {
        Ok((duration, None))
    } else {
        Err(token_error(token, "invalid Gantt task duration or end date"))
    }
}

fn gantt_dependency_ids(value: &str) -> Vec<String> {
    value
        .split_whitespace()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

fn gantt_date_matches_three_digit_year_fallback(
    value: &str,
    format: &GanttDateFormat,
) -> bool {
    if format.parts != GanttDateFormat::default().parts {
        return false;
    }
    let bytes = value.as_bytes();
    if bytes.len() != 9 || bytes[3] != b'-' || bytes[6] != b'-' {
        return false;
    }
    if !bytes[..3].iter().chain(&bytes[4..6]).chain(&bytes[7..]).all(u8::is_ascii_digit) {
        return false;
    }
    let year = value[..3].parse::<i64>().ok();
    let month = value[4..6].parse::<i64>().ok();
    let day = value[7..].parse::<i64>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else { return false };
    let maximum_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=maximum_day).contains(&day)
}

fn parse_duration(s: &str) -> Option<GanttDuration> {
    let s = s.trim();
    let units = [("ms", GanttDurationUnit::Milliseconds), ("s", GanttDurationUnit::Seconds),
        ("m", GanttDurationUnit::Minutes), ("h", GanttDurationUnit::Hours),
        ("d", GanttDurationUnit::Days), ("w", GanttDurationUnit::Weeks)];
    let (number, unit) = units.into_iter().find_map(|(suffix, unit)|
        s.strip_suffix(suffix).map(|number| (number, unit)))
        .unwrap_or((s, GanttDurationUnit::Days));
    Some(GanttDuration { value: number.parse().ok()?, unit })
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests_dg04 {
    use super::*;

    #[test]
    fn venn_resolves_and_sanitizes_the_eight_color_theme_palette() {
        let diagram = parse_venn(
            "%%{init: {\"themeVariables\": {\"venn1\": \"#112233\", \"venn2\": \"red\", \"venn8\": \"url(evil)\"}}}%%\nvenn-beta\nset A\nset B",
        ).unwrap();
        assert_eq!(diagram.config.theme_colors.len(), 8);
        assert_eq!(diagram.config.theme_colors[0], "#112233");
        assert_eq!(diagram.config.theme_colors[1], "red");
        assert_eq!(diagram.config.theme_colors[7], VennConfig::default().theme_colors[7]);
    }

    #[test]
    fn venn_cascades_repeated_style_directives_by_property() {
        let diagram = parse_venn(
            "venn-beta\nset A\n  text note[Note]\nstyle A fill:#112233\nstyle A stroke:#445566, stroke-width:4\nstyle note color:#778899\nstyle note fill-opacity:0.4",
        ).unwrap();
        let set_style = &diagram.regions[0].style;
        assert_eq!(set_style.fill.as_deref(), Some("#112233"));
        assert_eq!(set_style.stroke.as_deref(), Some("#445566"));
        assert_eq!(set_style.stroke_width, Some(4.0));
        let text_style = &diagram.texts[0].style;
        assert_eq!(text_style.text_color.as_deref(), Some("#778899"));
        assert_eq!(text_style.fill_opacity, Some(0.4));
    }

    #[test]
    fn venn_rejects_unsafe_colors_and_out_of_range_style_numbers() {
        let unsafe_color = parse_venn("venn-beta\nset A\nstyle A fill:url(evil)").unwrap_err();
        assert!(unsafe_color.message.contains("invalid Venn fill color"));
        let opacity = parse_venn("venn-beta\nset A\nstyle A fill-opacity:1.5").unwrap_err();
        assert!(opacity.message.contains("invalid Venn fill-opacity"));
        let width = parse_venn("venn-beta\nset A\nstyle A stroke-width:-2px").unwrap_err();
        assert!(width.message.contains("invalid Venn stroke-width"));
    }

    #[test]
    fn block_parses_grid_cells_spaces_shapes_and_connections() {
        let diagram = parse_block(
            "block-beta\ncolumns 3\nA[Parser] space B(IR)\nC((Paint))\nA -->|lower| C\nB-- \"observe\" ---C",
        )
        .unwrap();
        assert_eq!(diagram.columns, GridColumns::Fixed(3));
        assert_eq!(diagram.cells.len(), 4);
        assert!(!diagram.cells[1].visible);
        assert_eq!(diagram.cells[2].shape, DiagramShape::RoundedRect);
        assert_eq!(diagram.cells[3].shape, DiagramShape::Ellipse);
        assert_eq!(diagram.connections[0].label.as_ref().unwrap().text, "lower");
        assert_eq!(diagram.connections[0].kind, EdgeKind::Directed);
        assert_eq!(diagram.connections[1].kind, EdgeKind::Undirected);
        assert_eq!(diagram.connections[1].label.as_ref().unwrap().text, "observe");
    }

    #[test]
    fn block_preserves_dotted_and_thick_connection_styles() {
        let diagram = parse_block("block\nA B C\nA -.-> B\nB ==> C").unwrap();
        assert_eq!(diagram.connections[0].kind, EdgeKind::Directed);
        assert_eq!(diagram.connections[0].line_style, GridEdgeStyle::Dotted);
        assert_eq!(diagram.connections[1].kind, EdgeKind::Directed);
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Thick);
    }

    #[test]
    fn block_preserves_bidirectional_connection_styles() {
        let diagram = parse_block("block\nA B C D\nA <--> B\nB <-.-> C\nC <==> D").unwrap();
        assert!(diagram.connections.iter().all(|connection| connection.kind == EdgeKind::Bidirectional));
        assert_eq!(diagram.connections[0].line_style, GridEdgeStyle::Solid);
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Dotted);
        assert_eq!(diagram.connections[2].line_style, GridEdgeStyle::Thick);
    }

    #[test]
    fn block_preserves_circle_and_cross_endpoint_markers() {
        let diagram = parse_block("block\nA B C D\nA o--x |handoff| B\nB x==o C\nC o-.-o D\nD --x A").unwrap();
        assert_eq!((diagram.connections[0].start_marker, diagram.connections[0].end_marker),
            (EdgeMarker::Circle, EdgeMarker::Cross));
        assert_eq!(diagram.connections[0].label.as_ref().unwrap().text, "handoff");
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Thick);
        assert_eq!((diagram.connections[1].start_marker, diagram.connections[1].end_marker),
            (EdgeMarker::Cross, EdgeMarker::Circle));
        assert_eq!(diagram.connections[2].line_style, GridEdgeStyle::Dotted);
        assert_eq!((diagram.connections[3].start_marker, diagram.connections[3].end_marker),
            (EdgeMarker::None, EdgeMarker::Cross));
    }

    #[test]
    fn block_parses_compact_terminal_markers_with_hyphenated_ids() {
        let diagram = parse_block(
            "block\nsource-node target-one target-two target-three\nsource-node--otarget-one\ntarget-one==xtarget-two\ntarget-two-.-otarget-three",
        )
        .unwrap();
        assert_eq!(diagram.connections[0].from, "source-node");
        assert_eq!(diagram.connections[0].to, "target-one");
        assert_eq!(diagram.connections[0].end_marker, EdgeMarker::Circle);
        assert_eq!(diagram.connections[0].line_style, GridEdgeStyle::Solid);
        assert_eq!(diagram.connections[1].end_marker, EdgeMarker::Cross);
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Thick);
        assert_eq!(diagram.connections[2].end_marker, EdgeMarker::Circle);
        assert_eq!(diagram.connections[2].line_style, GridEdgeStyle::Dotted);
    }

    #[test]
    fn block_parses_shaped_nodes_declared_directly_on_connections() {
        let diagram = parse_block(
            "block\nid1[\"first\"] --> id2[\"second\"]\nstart(\"Start\")==>stop(\"Stop\")",
        )
        .unwrap();
        assert_eq!(
            diagram
                .cells
                .iter()
                .map(|cell| cell.id.as_str())
                .collect::<Vec<_>>(),
            ["id1", "id2", "start", "stop"]
        );
        assert_eq!(
            diagram
                .cells
                .iter()
                .map(|cell| cell.label.text.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "Start", "Stop"]
        );
        assert_eq!(diagram.cells[0].shape, DiagramShape::Rect);
        assert_eq!(diagram.cells[2].shape, DiagramShape::RoundedRect);
        assert_eq!(diagram.connections[0].kind, EdgeKind::Directed);
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Thick);
    }

    #[test]
    fn block_preserves_quoted_labels_between_inline_node_declarations() {
        let diagram = parse_block(
            "block\nid1[\"first\"] -- \"solid label\" --> id2[\"second\"]\nid2 == \"thick label\" ==> id3(\"third\")\nid3 -. \"dotted label\" -.-> id1",
        )
        .unwrap();
        assert_eq!(diagram.cells.len(), 3);
        assert_eq!(diagram.cells[0].label.text, "first");
        assert_eq!(diagram.cells[1].label.text, "second");
        assert_eq!(diagram.cells[2].label.text, "third");
        assert_eq!(diagram.connections.len(), 3);
        assert_eq!(diagram.connections[0].from, "id1");
        assert_eq!(diagram.connections[0].to, "id2");
        assert_eq!(diagram.connections[0].kind, EdgeKind::Directed);
        assert_eq!(
            diagram.connections[0].label.as_ref().unwrap().text,
            "solid label"
        );
        assert_eq!(diagram.connections[0].line_style, GridEdgeStyle::Solid);
        assert_eq!(diagram.connections[1].label.as_ref().unwrap().text, "thick label");
        assert_eq!(diagram.connections[1].line_style, GridEdgeStyle::Thick);
        assert_eq!(diagram.connections[2].label.as_ref().unwrap().text, "dotted label");
        assert_eq!(diagram.connections[2].line_style, GridEdgeStyle::Dotted);
    }

    #[test]
    fn block_parses_tilde_links_as_open_solid_connections() {
        let diagram = parse_block("block\nsource[Start] ~~~~ target(Stop)").unwrap();
        assert_eq!(diagram.cells.len(), 2);
        assert_eq!(diagram.cells[0].label.text, "Start");
        assert_eq!(diagram.cells[1].label.text, "Stop");
        assert_eq!(diagram.connections.len(), 1);
        assert_eq!(diagram.connections[0].kind, EdgeKind::Undirected);
        assert_eq!(diagram.connections[0].line_style, GridEdgeStyle::Solid);
        assert_eq!(diagram.connections[0].start_marker, EdgeMarker::None);
        assert_eq!(diagram.connections[0].end_marker, EdgeMarker::None);
    }

    #[test]
    fn block_applies_default_class_only_without_explicit_classes() {
        let diagram = parse_block(
            "block\nclassDef default fill:#e0f2fe,stroke:#0369a1,color:#0c4a6e\nclassDef accent fill:#fef3c7,stroke:#b45309\nA[Implicit]\nB[Explicit]:::accent\nblock:G[Group]\nC[Child]\nend\nD[Direct]\nstyle D fill:#dcfce7",
        )
        .unwrap();
        let cell = |id: &str| diagram.cells.iter().find(|cell| cell.id == id).unwrap();
        assert_eq!(
            cell("A").style.as_ref().unwrap().fill.as_deref(),
            Some("#e0f2fe")
        );
        assert_eq!(
            cell("B").style.as_ref().unwrap().fill.as_deref(),
            Some("#fef3c7")
        );
        assert_eq!(cell("B").style.as_ref().unwrap().text_color, None);
        assert_eq!(
            cell("C").style.as_ref().unwrap().stroke.as_deref(),
            Some("#0369a1")
        );
        assert_eq!(
            cell("D").style.as_ref().unwrap().fill.as_deref(),
            Some("#dcfce7")
        );
        assert_eq!(
            cell("D").style.as_ref().unwrap().stroke.as_deref(),
            Some("#0369a1")
        );
        assert_eq!(
            diagram.groups[0].style.as_ref().unwrap().fill.as_deref(),
            Some("#e0f2fe")
        );
    }

    #[test]
    fn block_strips_delimiting_quotes_from_node_labels() {
        let diagram = parse_block(
            "block\ncolumns 2\nparser[\"Grammar front end\"] renderer(\"Paint output\")",
        )
        .unwrap();
        assert_eq!(diagram.cells[0].label.text, "Grammar front end");
        assert_eq!(diagram.cells[1].label.text, "Paint output");
        assert_eq!(diagram.cells[0].shape, DiagramShape::Rect);
        assert_eq!(diagram.cells[1].shape, DiagramShape::RoundedRect);
    }

    #[test]
    fn block_decodes_entities_before_lowering_authored_text() {
        let diagram = parse_block(
            "block\ntitle Grammar &amp; Paint\naccTitle: Parser &lt;Pipeline&gt;\naccDescr: Semantic&#32;IR\nblock:group[\"Decode &quot;labels&quot;\"]\nA[Grammar&nbsp;Parser] B[Paint]\nA -- \"lower&amp;shape\" --> B\nA o--x |return&#32;path| B\nend",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Grammar & Paint"));
        assert_eq!(diagram.accessibility_title.as_deref(), Some("Parser <Pipeline>"));
        assert_eq!(diagram.accessibility_description.as_deref(), Some("Semantic IR"));
        assert_eq!(diagram.groups[0].label.text, "Decode \"labels\"");
        assert_eq!(diagram.cells[0].label.text, "Grammar\u{a0}Parser");
        assert_eq!(diagram.connections[0].label.as_ref().unwrap().text, "lower&shape");
        assert_eq!(diagram.connections[1].label.as_ref().unwrap().text, "return path");
    }

    #[test]
    fn block_sanitizes_html_markup_before_lowering_visible_text() {
        let diagram = parse_block(
            "block\ntitle <b>Grammar</b> &amp; Paint\naccTitle: <i>Parser</i> &lt;Pipeline&gt;\naccDescr: <script>alert(1)</script>Semantic IR\nblock:group[\"<strong>Decode</strong> labels\"]\nA[<em>Grammar</em><br/>Parser] B[Paint]\nA -- \"<b>lower</b>&amp;shape\" --> B\nend",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Grammar & Paint"));
        assert_eq!(diagram.accessibility_title.as_deref(), Some("Parser <Pipeline>"));
        assert_eq!(diagram.accessibility_description.as_deref(), Some("Semantic IR"));
        assert_eq!(diagram.groups[0].label.text, "Decode labels");
        assert_eq!(diagram.cells[0].label.text, "Grammar\nParser");
        assert_eq!(diagram.connections[0].label.as_ref().unwrap().text, "lower&shape");
    }

    #[test]
    fn block_parses_semicolon_statements_without_splitting_labels_or_entities() {
        let diagram = parse_block(
            "block; title Grammar &amp; Paint; A[\"Parse; lower\"]; B[Paint]; classDef __proto__ fill:#dbeafe,stroke:#1d4ed8; classDef constructor fill:#dcfce7,stroke:#166534; class A __proto__; class B constructor",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Grammar & Paint"));
        assert_eq!(diagram.cells.len(), 2);
        assert_eq!(diagram.cells[0].id, "A");
        assert_eq!(diagram.cells[0].label.text, "Parse; lower");
        assert_eq!(diagram.cells[0].style.as_ref().unwrap().fill.as_deref(), Some("#dbeafe"));
        assert_eq!(diagram.cells[1].id, "B");
        assert_eq!(diagram.cells[1].style.as_ref().unwrap().fill.as_deref(), Some("#dcfce7"));
    }

    #[test]
    fn block_preserves_arrow_node_directions() {
        let diagram = parse_block(
            "block\ncolumns 2\nright<[\"Flow\"]>(right)\naxes<[\"Both axes\"]>(x, y)",
        )
        .unwrap();
        assert_eq!(diagram.cells[0].label.text, "Flow");
        assert_eq!(diagram.cells[0].shape, DiagramShape::BlockArrow(BlockArrowDirections {
            right: true, ..BlockArrowDirections::default()
        }));
        assert_eq!(diagram.cells[1].shape, DiagramShape::BlockArrow(BlockArrowDirections {
            left: true, right: true, up: true, down: true,
        }));
    }

    #[test]
    fn block_rejects_unknown_arrow_node_directions() {
        assert!(parse_block("block\narrow<[Flow]>(diagonal)").is_err());
        assert!(parse_block("block\narrow<[Flow]>()").is_err());
    }

    #[test]
    fn block_parses_node_and_space_column_spans() {
        let diagram = parse_block(
            "block\ncolumns 4\none[One] two[Two]:2\nspace:3 three[Three]",
        )
        .unwrap();
        assert_eq!(diagram.cells[0].column_span, 1);
        assert_eq!(diagram.cells[1].column_span, 2);
        assert_eq!(diagram.cells[2].column_span, 3);
        assert_eq!(diagram.cells[3].column_span, 1);
        assert_eq!(
            parse_block("block\ncolumns 2\nwide[Wide]:3").unwrap().cells[0].column_span,
            3
        );
        assert!(parse_block("block\ncolumns 2\nzero[Zero]:0").is_err());
    }

    #[test]
    fn block_resolves_classes_inline_classes_and_direct_styles() {
        let diagram = parse_block(
            "block\ncolumns 2\nA[Grammar]:::pipeline B[Paint]\nclassDef pipeline fill:#dbeafe,stroke:#1d4ed8,color:#172554,stroke-width:3px,stroke-dasharray:5 3\nclass B pipeline\nstyle B fill:#dcfce7,stroke-dasharray:2 4,font-size:18px,font-weight:bold,font-style:italic,font-family:Avenir",
        ).unwrap();
        let grammar = diagram.cells[0].style.as_ref().unwrap();
        assert_eq!(grammar.fill.as_deref(), Some("#dbeafe"));
        assert_eq!(grammar.stroke_width, Some(3.0));
        assert_eq!(grammar.stroke_dash.as_deref(), Some(&[5.0, 3.0][..]));
        let paint = diagram.cells[1].style.as_ref().unwrap();
        assert_eq!(paint.fill.as_deref(), Some("#dcfce7"));
        assert_eq!(paint.stroke.as_deref(), Some("#1d4ed8"));
        assert_eq!(paint.stroke_dash.as_deref(), Some(&[2.0, 4.0][..]));
        assert_eq!(paint.font_size, Some(18.0));
        assert_eq!(paint.font_weight, Some(700));
        assert_eq!(paint.font_italic, Some(true));
        assert_eq!(paint.font_family.as_deref(), Some("Avenir"));
        assert!(parse_block("block\nA:::missing\n").is_err());
        assert!(parse_block("block\nA\nstyle A stroke-dasharray:5 0").is_err());
        assert!(parse_block("block\nA\nstyle missing fill:red\n").is_err());
    }

    #[test]
    fn dispatch_block_to_grid_ir() {
        match parse_any_mermaid("block-beta\ncolumns 2\nA B").unwrap() {
            MermaidDiagram::Grid(diagram) => assert_eq!(diagram.cells.len(), 2),
            _ => panic!("expected block grid"),
        }
    }

    #[test]
    fn block_preserves_explicit_and_implicit_auto_columns() {
        assert_eq!(parse_block("block\nA B C").unwrap().columns, GridColumns::Auto);
        assert_eq!(parse_block("block\ncolumns auto\nA B").unwrap().columns, GridColumns::Auto);
    }

    #[test]
    fn block_parses_native_polygonal_and_stadium_shapes() {
        let diagram = parse_block(
            "block\nA{{Hex}} B([Stadium]) C[/Right/] D[\\Left\\] E[/Trap\\] F[\\Inverse/] G{Diamond}",
        )
        .unwrap();
        assert_eq!(diagram.cells[0].shape, DiagramShape::Hexagon);
        assert_eq!(diagram.cells[1].shape, DiagramShape::Stadium);
        assert_eq!(diagram.cells[2].shape, DiagramShape::ParallelogramRight);
        assert_eq!(diagram.cells[3].shape, DiagramShape::ParallelogramLeft);
        assert_eq!(diagram.cells[4].shape, DiagramShape::Trapezoid);
        assert_eq!(diagram.cells[5].shape, DiagramShape::InvertedTrapezoid);
        assert_eq!(diagram.cells[6].shape, DiagramShape::Diamond);
    }

    #[test]
    fn block_parses_native_multi_outline_shapes() {
        let diagram = parse_block("block\nA[[Subroutine]] B[(Database)] C(((Stop)))").unwrap();
        assert_eq!(diagram.cells[0].shape, DiagramShape::Subroutine);
        assert_eq!(diagram.cells[1].shape, DiagramShape::Cylinder);
        assert_eq!(diagram.cells[2].shape, DiagramShape::DoubleCircle);
    }

    #[test]
    fn block_parses_native_asymmetric_shape_with_spaced_label() {
        let diagram = parse_block("block\nA>Flag shaped node]").unwrap();
        assert_eq!(diagram.cells[0].label.text, "Flag shaped node");
        assert_eq!(diagram.cells[0].shape, DiagramShape::Asymmetric);
    }

    #[test]
    fn block_preserves_braced_multiline_accessibility_description() {
        let diagram = parse_block(
            "block\naccTitle: Block pipeline\naccDescr {\nGrammar to semantic IR\nthen PaintScene output\n}\nA B",
        )
        .unwrap();
        assert_eq!(diagram.accessibility_title.as_deref(), Some("Block pipeline"));
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Grammar to semantic IR\nthen PaintScene output")
        );
        assert!(parse_block("block\naccDescr {\nmissing close\nA").is_err());
    }

    #[test]
    fn block_preserves_recursive_composite_group_structure() {
        let diagram = parse_block(
            "block\ncolumns 3\nA\n  block:pipeline:2\n    columns 2\n    B C\n    block\n      D\n    end\n  end\nE",
        )
        .unwrap();
        assert_eq!(diagram.groups.len(), 2);
        assert_eq!(diagram.groups[0].id, "pipeline");
        assert_eq!(diagram.groups[0].column_span, 2);
        assert_eq!(diagram.groups[0].columns, GridColumns::Fixed(2));
        assert_eq!(diagram.groups[1].parent_id.as_deref(), Some("pipeline"));
        assert_eq!(diagram.cells.iter().find(|cell| cell.id == "D").unwrap().parent_id.as_deref(), Some("__group1"));
        assert_eq!(diagram.cells.iter().find(|cell| cell.id == "E").unwrap().order, 2);
        assert_eq!(parse_block("block\nendpoint").unwrap().cells[0].id, "endpoint");
        assert!(parse_block("block\nblock:open\nA").is_err());
        assert!(parse_block("block\nblock:group:0\nA\nend").is_err());
    }

    #[test]
    fn block_preserves_named_composite_labels_and_spans() {
        let diagram = parse_block(
            "block\ncolumns 3\nblock:pipeline[\"Processing Pipeline\"]:2\nA[Parse] B[Paint]\nend\nC[PNG]",
        )
        .unwrap();
        assert_eq!(diagram.groups.len(), 1);
        assert_eq!(diagram.groups[0].id, "pipeline");
        assert_eq!(diagram.groups[0].label.text, "Processing Pipeline");
        assert_eq!(diagram.groups[0].column_span, 2);
    }

    #[test]
    fn block_resolves_composite_class_and_direct_styles() {
        let diagram = parse_block(
            "block\nblock:pipeline[\"Processing Pipeline\"]\nA[Parse]\nend\nclassDef framed fill:#fef3c7,stroke:#b45309,color:#78350f\nclass pipeline framed\nstyle pipeline stroke-width:4px,font-weight:bold",
        )
        .unwrap();
        let style = diagram.groups[0].style.as_ref().unwrap();
        assert_eq!(style.fill.as_deref(), Some("#fef3c7"));
        assert_eq!(style.stroke.as_deref(), Some("#b45309"));
        assert_eq!(style.text_color.as_deref(), Some("#78350f"));
        assert_eq!(style.stroke_width, Some(4.0));
        assert_eq!(style.font_weight, Some(700));
    }

    #[test]
    fn packet_parses_contiguous_absolute_bit_ranges() {
        let diagram = parse_packet(
            "packet-beta\ntitle Native packet\n0-7: \"Version\"\n8-31: \"Payload length\"\n32-63: \"Sequence number\"",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Native packet"));
        assert_eq!(diagram.fields.len(), 3);
        assert_eq!((diagram.fields[1].start_bit, diagram.fields[1].end_bit), (8, 31));
        assert_eq!(diagram.fields[2].label.text, "Sequence number");
    }

    #[test]
    fn packet_rejects_gaps_and_unquoted_labels() {
        assert!(parse_packet("packet-beta\n0-7: \"Header\"\n9-15: \"Gap\"").is_err());
        assert!(parse_packet("packet-beta\n0-7: Header").is_err());
    }

    #[test]
    fn packet_parses_relative_and_row_spanning_fields() {
        let diagram = parse_packet("packet\n+8: \"byte\"\n+40: \"wide\"").unwrap();
        assert_eq!((diagram.fields[0].start_bit, diagram.fields[0].end_bit), (0, 7));
        assert_eq!((diagram.fields[1].start_bit, diagram.fields[1].end_bit), (8, 47));
        assert!(parse_packet("packet\n+0: \"invalid\"").is_err());
        assert!(parse_packet("packet").unwrap().fields.is_empty());
    }

    #[test]
    fn packet_parses_layout_configuration_from_init_directive() {
        let diagram = parse_packet(
            "%%{init: {'packet': {'rowHeight': 40, 'bitWidth': 18, 'bitsPerRow': 16, 'showBits': false, 'paddingX': 2, 'paddingY': 7}}}%%\npacket\n0-15: \"word\"",
        )
        .unwrap();
        assert_eq!(diagram.config.row_height, 40.0);
        assert_eq!(diagram.config.bit_width, 18.0);
        assert_eq!(diagram.config.bits_per_row, 16);
        assert!(!diagram.config.show_bits);
        assert_eq!(diagram.config.padding_x, 2.0);
        assert_eq!(diagram.config.padding_y, 7.0);
    }

    #[test]
    fn packet_parses_layout_configuration_from_front_matter() {
        let diagram = parse_packet(
            "---\nconfig:\n  packet:\n    bitsPerRow: 8\n    showBits: false\n---\npacket\n0-7: \"byte\"",
        )
        .unwrap();
        assert_eq!(diagram.config.bits_per_row, 8);
        assert!(!diagram.config.show_bits);
    }

    #[test]
    fn packet_parses_all_theme_variables_from_front_matter() {
        let diagram = parse_packet(
            "---\nthemeVariables:\n  packet:\n    byteFontSize: 11px\n    startByteColor: red\n    endByteColor: '#112233'\n    labelColor: blue\n    labelFontSize: 13px\n    titleColor: green\n    titleFontSize: 17px\n    blockStrokeColor: orange\n    blockStrokeWidth: 2.5\n    blockFillColor: '#abcdef'\n---\npacket\ntitle Themed\n0-7: \"byte\"",
        )
        .unwrap();
        assert_eq!(diagram.theme.byte_font_size, 11.0);
        assert_eq!(diagram.theme.start_byte_color, "red");
        assert_eq!(diagram.theme.end_byte_color, "#112233");
        assert_eq!(diagram.theme.label_color, "blue");
        assert_eq!(diagram.theme.label_font_size, 13.0);
        assert_eq!(diagram.theme.title_color, "green");
        assert_eq!(diagram.theme.title_font_size, 17.0);
        assert_eq!(diagram.theme.block_stroke_color, "orange");
        assert_eq!(diagram.theme.block_stroke_width, 2.5);
        assert_eq!(diagram.theme.block_fill_color, "#abcdef");
    }

    #[test]
    fn packet_parses_theme_variables_from_init_directive() {
        let diagram = parse_packet(
            "%%{init: {'themeVariables': {'packet': {'labelColor': '#123456', 'labelFontSize': '15px', 'blockStrokeWidth': '3px'}}}}%%\npacket\n0-7: \"byte\"",
        )
        .unwrap();
        assert_eq!(diagram.theme.label_color, "#123456");
        assert_eq!(diagram.theme.label_font_size, 15.0);
        assert_eq!(diagram.theme.block_stroke_width, 3.0);
    }

    #[test]
    fn dispatch_packet_to_packet_ir() {
        match parse_any_mermaid("packet-beta\n0-7: \"Header\"").unwrap() {
            MermaidDiagram::Packet(diagram) => assert_eq!(diagram.fields.len(), 1),
            _ => panic!("expected packet IR"),
        }
    }

    #[test]
    fn kanban_parses_columns_cards_and_explicit_ids() {
        let board = parse_kanban(
            "kanban\n  todo[Todo]\n    parser[Write grammar]\n    tests[Add tests]\n  done[Done]\n    ship[Ship]",
        )
        .unwrap();
        assert_eq!(board.columns.len(), 2);
        assert_eq!(board.columns[0].id, "todo");
        assert_eq!(board.columns[0].cards.len(), 2);
        assert_eq!(board.columns[1].cards[0].label.text, "Ship");
    }

    #[test]
    fn kanban_preserves_inline_and_multiline_card_metadata() {
        let board = parse_kanban(
            "kanban\n  todo[Todo]\n    parser[Write grammar]@{ ticket: MC-42, assigned: 'Ada Lovelace', priority: high, icon: heart }\n    tests@{\n      label: \"Add parser tests\"\n      ticket: MC-43\n      assigned: Grace\n      priority: low\n    }\n      ::icon(test-tube)",
        )
        .unwrap();
        let parser = &board.columns[0].cards[0];
        assert_eq!(parser.ticket.as_deref(), Some("MC-42"));
        assert_eq!(parser.assigned.as_deref(), Some("Ada Lovelace"));
        assert_eq!(parser.priority.as_deref(), Some("high"));
        assert_eq!(parser.icon.as_deref(), Some("heart"));
        let tests = &board.columns[0].cards[1];
        assert_eq!(tests.label.text, "Add parser tests");
        assert_eq!(tests.ticket.as_deref(), Some("MC-43"));
        assert_eq!(tests.icon.as_deref(), Some("test-tube"));
    }

    #[test]
    fn kanban_preserves_column_and_card_classes() {
        let board = parse_kanban(
            "kanban\n  todo[Todo]\n    :::backlog\n    parser[Write grammar]\n      :::urgent blocked",
        )
        .unwrap();
        assert_eq!(board.columns[0].classes, ["backlog"]);
        assert_eq!(board.columns[0].cards[0].classes, ["urgent", "blocked"]);
    }

    #[test]
    fn kanban_preserves_ticket_base_url_configuration() {
        let board = parse_kanban(
            "%%{init: {'kanban': {'ticketBaseUrl': 'https://tracker.example/issues/#TICKET#'}}}%%\nkanban\n  todo[Todo]\n    parser[Write grammar]@{ ticket: MC-42 }",
        )
        .unwrap();
        assert_eq!(
            board.ticket_base_url.as_deref(),
            Some("https://tracker.example/issues/#TICKET#")
        );
        let front_matter = parse_kanban(
            "---\nconfig:\n  kanban:\n    ticketBaseUrl: https://frontmatter.example/#TICKET#\n---\nkanban\n  todo[Todo]\n    parser[Write grammar]@{ ticket: MC-42 }",
        )
        .unwrap();
        assert_eq!(
            front_matter.ticket_base_url.as_deref(),
            Some("https://frontmatter.example/#TICKET#")
        );
    }

    #[test]
    fn kanban_preserves_layout_configuration() {
        let board = parse_kanban(
            "%%{init: {'kanban': {'sectionWidth': 300, 'padding': 32}}}%%\nkanban\n  todo[Todo]\n    parser[Write grammar]",
        )
        .unwrap();
        assert_eq!(board.config.section_width, 300.0);
        assert_eq!(board.config.padding, 32.0);
        let front_matter = parse_kanban(
            "---\nconfig:\n  kanban:\n    sectionWidth: 320\n    padding: 28\n---\nkanban\n  todo[Todo]\n    parser[Write grammar]",
        )
        .unwrap();
        assert_eq!(front_matter.config.section_width, 320.0);
        assert_eq!(front_matter.config.padding, 28.0);
    }

    #[test]
    fn kanban_preserves_section_ticket_metadata() {
        let board = parse_kanban(
            "kanban\n  todo[Todo]@{ ticket: KB-7 }\n    parser[Write grammar]",
        )
        .unwrap();
        assert_eq!(board.columns[0].ticket.as_deref(), Some("KB-7"));
        assert_eq!(board.columns[0].label.text, "Todo");
    }

    #[test]
    fn kanban_normalizes_shape_delimited_labels() {
        let board = parse_kanban(
            "kanban\n  todo((Todo))\n    rounded(Rounded card)\n    hex{{Hex card}}\n  plain[Plain]\n    circle((Circle card))",
        )
        .unwrap();
        assert_eq!(board.columns[0].id, "todo");
        assert_eq!(board.columns[0].label.text, "Todo");
        assert_eq!(board.columns[0].cards[0].label.text, "Rounded card");
        assert_eq!(board.columns[0].cards[1].label.text, "Hex card");
        assert_eq!(board.columns[1].cards[0].label.text, "Circle card");
    }

    #[test]
    fn kanban_normalizes_cloud_and_bang_labels() {
        let board = parse_kanban(
            "kanban\n  todo)Cloud section(\n    bang))Bang card((\n    cloud(-Cloud card-)\n    burst-)Burst card(-",
        )
        .unwrap();
        assert_eq!(board.columns[0].id, "todo");
        assert_eq!(board.columns[0].label.text, "Cloud section");
        assert_eq!(board.columns[0].cards[0].label.text, "Bang card");
        assert_eq!(board.columns[0].cards[1].label.text, "Cloud card");
        assert_eq!(board.columns[0].cards[2].label.text, "Burst card");
    }

    #[test]
    fn kanban_unquotes_delimited_labels() {
        let board = parse_kanban(
            "kanban\n  todo[\"Todo queue\"]\n    card[\"Quoted card\"]",
        )
        .unwrap();
        assert_eq!(board.columns[0].id, "todo");
        assert_eq!(board.columns[0].label.text, "Todo queue");
        assert_eq!(board.columns[0].cards[0].label.text, "Quoted card");
    }

    #[test]
    fn kanban_preserves_markdown_label_spans() {
        let board = parse_kanban(
            "kanban\n  todo[\"`**Todo** queue`\"]\n    card[\"`Quoted *card*`\"]",
        )
        .unwrap();
        let column = &board.columns[0];
        let card = &column.cards[0];
        assert_eq!(column.label.text, "Todo queue");
        assert_eq!(column.label.markdown.as_deref(), Some("**Todo** queue"));
        assert!(column.label.spans[0].bold);
        assert_eq!(card.label.text, "Quoted card");
        assert!(card.label.spans.iter().any(|span| span.italic));
    }

    #[test]
    fn kanban_parses_inline_markdown_label_spans() {
        let board = parse_kanban(
            "kanban\n  todo[**Todo** queue]\n    card[Quoted *card*]",
        )
        .unwrap();
        assert_eq!(board.columns[0].label.text, "Todo queue");
        assert!(board.columns[0].label.spans[0].bold);
        assert_eq!(board.columns[0].cards[0].label.text, "Quoted card");
        assert!(board.columns[0].cards[0].label.spans.iter().any(|span| span.italic));
    }

    #[test]
    fn kanban_normalizes_escaped_multiline_labels() {
        let board = parse_kanban(
            "kanban\n  todo[Todo\\nqueue]\n    card[Line 1\\nLine 2\\nLine 3]",
        )
        .unwrap();
        assert_eq!(board.columns[0].label.text, "Todo\nqueue");
        assert_eq!(board.columns[0].cards[0].label.text, "Line 1\nLine 2\nLine 3");
        assert!(board.columns[0].label.markdown.is_some());
    }

    #[test]
    fn dispatch_kanban_to_board_ir() {
        match parse_any_mermaid("kanban\nTodo\n  task1[Task]").unwrap() {
            MermaidDiagram::Board(board) => assert_eq!(board.columns.len(), 1),
            _ => panic!("expected board IR"),
        }
    }

    #[test]
    fn kanban_flattens_deeper_card_indentation_like_mermaid() {
        let board = parse_kanban("kanban\nTodo\n  task1[Task]\n    nested[Nested]").unwrap();
        assert_eq!(board.columns[0].cards.len(), 2);
        assert_eq!(board.columns[0].cards[1].label.text, "Nested");
    }

    #[test]
    fn architecture_parses_groups_services_and_edges() {
        let diagram = parse_architecture(
            "architecture-beta\ngroup cloud(cloud)[Platform]\nservice api(server)[API] in cloud\nservice db(database)[Database] in cloud\napi:R --> L:db",
        )
        .unwrap();
        assert_eq!(diagram.kind, StructuralKind::Architecture);
        assert_eq!(diagram.groups.len(), 1);
        assert!(matches!(
            &diagram.groups[0].metadata,
            Some(StructuralGroupMetadata::Architecture { icon_name }) if icon_name == "cloud"
        ));
        assert_eq!(diagram.nodes.len(), 2);
        assert_eq!(diagram.nodes[0].parent_group.as_deref(), Some("cloud"));
        assert!(matches!(
            &diagram.nodes[0].metadata,
            Some(StructuralNodeMetadata::ArchitectureService(metadata))
                if metadata.icon_name.as_deref() == Some("server")
        ));
        assert_eq!(diagram.relationships.len(), 1);
    }

    #[test]
    fn architecture_preserves_labeled_edges_in_structural_ir() {
        let diagram = parse_architecture(
            "architecture-beta\nservice api(server)[API]\nservice db(database)[Database]\napi:R -[reads and writes]-> L:db",
        )
        .unwrap();
        assert_eq!(diagram.relationships.len(), 1);
        assert_eq!(diagram.relationships[0].kind, RelKind::Dependency);
        assert!(!diagram.relationships[0].start_arrow);
        assert!(diagram.relationships[0].end_arrow);
        assert_eq!(diagram.relationships[0].label.as_deref(), Some("reads and writes"));
    }

    #[test]
    fn architecture_preserves_quoted_undirected_edge_labels() {
        let diagram = parse_architecture(
            "architecture-beta\nservice api(server)[API]\nservice db(database)[Database]\napi:R -[\"shared data\"]- L:db",
        )
        .unwrap();
        assert_eq!(diagram.relationships[0].kind, RelKind::Link);
        assert!(!diagram.relationships[0].start_arrow);
        assert!(!diagram.relationships[0].end_arrow);
        assert_eq!(diagram.relationships[0].label.as_deref(), Some("shared data"));
    }

    #[test]
    fn architecture_preserves_title_and_accessibility_metadata() {
        let diagram = parse_architecture(
            "architecture-beta title Native platform\naccTitle: Platform topology\naccDescr {\n  API and database services\n  grouped by platform\n}\nservice api(server)[API]",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Native platform"));
        assert_eq!(diagram.accessibility_title.as_deref(), Some("Platform topology"));
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("API and database services\ngrouped by platform")
        );
    }

    #[test]
    fn architecture_parses_junctions_as_typed_endpoints() {
        let diagram = parse_architecture(
            "architecture-beta\ngroup platform(cloud)[Platform]\nservice api(server)[API] in platform\njunction split in platform\nservice db(database)[Database] in platform\napi:R --> L:split\nsplit:R --> L:db",
        )
        .unwrap();
        let junction = diagram
            .nodes
            .iter()
            .find(|node| node.id == "split")
            .expect("junction node");
        assert_eq!(junction.node_kind, StructuralNodeKind::Junction);
        assert_eq!(junction.parent_group.as_deref(), Some("platform"));
        assert_eq!(diagram.relationships.len(), 2);
    }

    #[test]
    fn architecture_preserves_custom_service_icon_text() {
        let diagram = parse_architecture(
            "architecture-beta\nservice api \"API \\\"v2\\\"\"[Gateway]",
        )
        .unwrap();
        let Some(StructuralNodeMetadata::ArchitectureService(metadata)) =
            &diagram.nodes[0].metadata
        else {
            panic!("architecture service metadata");
        };
        assert_eq!(metadata.icon_text.as_deref(), Some("API \"v2\""));
        assert_eq!(diagram.nodes[0].label, "Gateway");
        assert!(diagram.nodes[0].stereotype.is_none());

        let diagram = parse_architecture("architecture-beta\nservice api 'API'[Gateway]")
            .unwrap();
        assert!(matches!(
            &diagram.nodes[0].metadata,
            Some(StructuralNodeMetadata::ArchitectureService(metadata))
                if metadata.icon_text.as_deref() == Some("API")
        ));
    }

    #[test]
    fn architecture_preserves_namespaced_service_icons() {
        let diagram = parse_architecture("architecture-beta\nservice worker(aws:lambda)[Worker]")
            .unwrap();
        assert!(matches!(
            &diagram.nodes[0].metadata,
            Some(StructuralNodeMetadata::ArchitectureService(metadata))
                if metadata.icon_name.as_deref() == Some("aws:lambda")
        ));
    }

    #[test]
    fn architecture_preserves_size_and_separation_configuration() {
        let diagram = parse_architecture(
            "%%{init: {\"architecture\": {\"iconSize\": 104, \"fontSize\": 19, \"nodeSeparation\": 112, \"padding\": 48, \"idealEdgeLengthMultiplier\": 1.25, \"edgeElasticity\": 0.8, \"numIter\": 5000, \"randomize\": true, \"seed\": 17}}}%%\narchitecture-beta\nservice api(server)[API]",
        )
        .unwrap();
        assert_eq!(
            diagram.architecture_config,
            Some(ArchitectureConfig {
                icon_size: 104.0,
                font_size: 19.0,
                node_separation: 112.0,
                padding: 48.0,
                ideal_edge_length_multiplier: 1.25,
                edge_elasticity: 0.8,
                num_iter: 5000,
                randomize: true,
                seed: 17,
            })
        );

        let diagram = parse_architecture(
            "---\nconfig:\n  architecture:\n    iconSize: 96\n    fontSize: 18\n    nodeSeparation: 104\n    padding: 52\n    idealEdgeLengthMultiplier: 1.75\n    edgeElasticity: 0.2\n    numIter: 3200\n    randomize: false\n    seed: -9\n---\narchitecture-beta\nservice api(server)[API]",
        )
        .unwrap();
        let config = diagram.architecture_config.unwrap();
        assert_eq!(config.icon_size, 96.0);
        assert_eq!(config.font_size, 18.0);
        assert_eq!(config.node_separation, 104.0);
        assert_eq!(config.padding, 52.0);
        assert_eq!(config.ideal_edge_length_multiplier, 1.75);
        assert_eq!(config.edge_elasticity, 0.2);
        assert_eq!(config.num_iter, 3200);
        assert!(!config.randomize);
        assert_eq!(config.seed, -9);

        let diagram = parse_architecture(
            "%%{init: {\"architecture\": {\"edgeElasticity\": 1.5}}}%%\narchitecture-beta\nservice api(server)[API]",
        )
        .unwrap();
        assert_eq!(
            diagram.architecture_config.unwrap().edge_elasticity,
            ArchitectureConfig::default().edge_elasticity
        );
    }

    #[test]
    fn architecture_rejects_custom_group_icon_text() {
        let error = parse_architecture("architecture-beta\ngroup api \"API\"[Gateway]")
            .unwrap_err();
        assert!(error.message.contains("groups require named icons"));
    }

    #[test]
    fn dispatch_architecture_to_structural_ir() {
        match parse_any_mermaid("architecture-beta\nservice api(server)[API]").unwrap() {
            MermaidDiagram::Structural(diagram) => {
                assert_eq!(diagram.kind, StructuralKind::Architecture)
            }
            _ => panic!("expected structural architecture IR"),
        }
    }

    #[test]
    fn architecture_preserves_row_and_column_alignments() {
        let diagram = parse_architecture(
            "architecture-beta\nservice a(server)[A]\nservice b(server)[B]\nservice c(server)[C]\nalign row a b\nalign column b c",
        )
        .unwrap();
        assert_eq!(diagram.alignments.len(), 2);
        assert_eq!(diagram.alignments[0].axis, StructuralAlignmentAxis::Row);
        assert_eq!(diagram.alignments[0].members, ["a", "b"]);
        assert_eq!(diagram.alignments[1].axis, StructuralAlignmentAxis::Column);
        assert_eq!(diagram.alignments[1].members, ["b", "c"]);
    }

    #[test]
    fn architecture_rejects_invalid_alignment_members() {
        let error = parse_architecture(
            "architecture-beta\nservice api(server)[API]\nalign row api missing",
        )
        .unwrap_err();
        assert!(error.message.contains("declared first"));
    }

    #[test]
    fn architecture_preserves_left_and_bidirectional_arrows() {
        let diagram = parse_architecture(
            "architecture-beta\nservice api(server)[API]\nservice db(database)[DB]\napi:R <-- L:db\napi:B <--> T:db\napi:R <-[sync]- L:db\napi:B <-[replicate]-> T:db",
        )
        .unwrap();
        assert_eq!(diagram.relationships.len(), 4);
        assert!(diagram.relationships[0].start_arrow);
        assert!(!diagram.relationships[0].end_arrow);
        assert!(diagram.relationships[1].start_arrow);
        assert!(diagram.relationships[1].end_arrow);
        assert_eq!(diagram.relationships[0].from_port, Some(StructuralPort::Right));
        assert_eq!(diagram.relationships[0].to_port, Some(StructuralPort::Left));
        assert_eq!(diagram.relationships[0].routing, StructuralRouting::Orthogonal);
        assert_eq!(diagram.relationships[1].from_port, Some(StructuralPort::Bottom));
        assert_eq!(diagram.relationships[1].to_port, Some(StructuralPort::Top));
        assert_eq!(diagram.relationships[2].label.as_deref(), Some("sync"));
        assert_eq!(diagram.relationships[3].label.as_deref(), Some("replicate"));
        assert!(diagram.relationships[3].start_arrow);
        assert!(diagram.relationships[3].end_arrow);
    }

    #[test]
    fn architecture_preserves_group_edge_endpoints() {
        let diagram = parse_architecture(
            "architecture-beta\ngroup public(cloud)[Public]\ngroup private(cloud)[Private]\nservice gateway(server)[Gateway] in public\nservice api(server)[API] in private\ngateway{group}:R --> L:api{group}",
        )
        .unwrap();
        assert!(diagram.relationships[0].from_group);
        assert!(diagram.relationships[0].to_group);

        let error = parse_architecture(
            "architecture-beta\nservice api(server)[API]\nservice db(database)[DB]\napi{group}:R --> L:db",
        )
        .unwrap_err();
        assert!(error.message.contains("grouped service"));
    }

    #[test]
    fn architecture_rejects_group_endpoints() {
        assert!(parse_architecture(
            "architecture-beta\ngroup cloud(cloud)[Cloud]\nservice api(server)[API] in cloud\ncloud:R --> L:api",
        )
        .is_err());
    }

    #[test]
    fn mindmap_parses_indented_tree_shapes_and_unique_ids() {
        let diagram = parse_mindmap(
            "mindmap\n  root((Native))\n    Parser[Grammar]\n      Paint(Scene)\n    output{{Hexagon}}\n    cloud)Portable cloud(\n    alert))Backend bang((\n    Parser",
        )
        .unwrap();
        assert_eq!(diagram.nodes.len(), 7);
        assert_eq!(diagram.edges.len(), 6);
        assert_eq!(diagram.nodes[0].shape, Some(DiagramShape::Ellipse));
        assert_eq!(diagram.nodes[1].shape, Some(DiagramShape::Rect));
        assert_eq!(diagram.nodes[2].shape, Some(DiagramShape::RoundedRect));
        assert_eq!(diagram.nodes[3].shape, Some(DiagramShape::Hexagon));
        assert_eq!(diagram.nodes[3].label.text, "Hexagon");
        assert_eq!(diagram.nodes[4].shape, Some(DiagramShape::Cloud));
        assert_eq!(diagram.nodes[4].label.text, "Portable cloud");
        assert_eq!(diagram.nodes[5].shape, Some(DiagramShape::Bang));
        assert_eq!(diagram.nodes[5].label.text, "Backend bang");
        assert_eq!(diagram.nodes[6].id, "parser");
    }

    #[test]
    fn mindmap_unquotes_delimiter_rich_labels_and_normalizes_line_breaks() {
        let diagram = parse_mindmap(
            "mindmap\n  root[\"String containing [] and ()\"]\n    child[\"Line one<br/>Line two\"]\n    escaped[\"First\\nSecond\"]",
        )
        .unwrap();

        assert_eq!(diagram.nodes[0].label.text, "String containing [] and ()");
        assert_eq!(diagram.nodes[1].label.text, "Line one\nLine two");
        assert_eq!(diagram.nodes[2].label.text, "First\nSecond");
    }

    #[test]
    fn mindmap_preserves_multiline_markdown_labels_as_semantic_source() {
        let diagram = parse_mindmap(
            "mindmap\n  root[\"`**Root** with\n    a *second line*\n    Unicode works too: 🤓`\"]\n    child[Plain]",
        )
        .unwrap();

        assert_eq!(
            diagram.nodes[0].label.text,
            "Root with\na second line\nUnicode works too: 🤓"
        );
        assert_eq!(
            diagram.nodes[0].label.markdown.as_deref(),
            Some("**Root** with\na *second line*\nUnicode works too: 🤓")
        );
        assert_eq!(diagram.nodes[0].label.spans.len(), 4);
        assert_eq!(diagram.nodes[0].label.spans[0].text, "Root");
        assert!(diagram.nodes[0].label.spans[0].bold);
        assert_eq!(diagram.nodes[0].label.spans[2].text, "second line");
        assert!(diagram.nodes[0].label.spans[2].italic);
        assert_eq!(diagram.nodes[1].label.markdown, None);
        assert!(parse_mindmap("mindmap\n  root[\"`unterminated").is_err());
    }

    #[test]
    fn mindmap_ignores_trailing_comments_without_truncating_label_content() {
        let diagram = parse_mindmap(
            "mindmap\n  root(Root) %% root comment\n    child[\"100%% complete\"] %% child comment\n    leaf((Leaf))%% compact comment",
        )
        .unwrap();

        assert_eq!(diagram.nodes.len(), 3);
        assert_eq!(diagram.nodes[0].label.text, "Root");
        assert_eq!(diagram.nodes[1].label.text, "100%% complete");
        assert_eq!(diagram.nodes[2].label.text, "Leaf");
    }

    #[test]
    fn mindmap_preserves_icon_and_class_decorations_on_the_previous_node() {
        let diagram = parse_mindmap(
            "mindmap\n  root[Root]\n    child[Child]\n    :::urgent large\n    ::icon(fa fa-book)\n      leaf[Leaf]",
        )
        .unwrap();

        assert_eq!(diagram.nodes.len(), 3);
        assert_eq!(diagram.nodes[1].classes, ["urgent", "large"]);
        assert_eq!(diagram.nodes[1].icon.as_deref(), Some("fa fa-book"));
        assert_eq!(diagram.edges.len(), 2);
        assert_eq!(diagram.edges[1].from, "child");
        assert_eq!(diagram.edges[1].to, "leaf");
    }

    #[test]
    fn dispatch_mindmap_to_graph_ir() {
        match parse_any_mermaid("mindmap\nroot((mindmap))\n  Topic").unwrap() {
            MermaidDiagram::Graph(diagram) => assert_eq!(diagram.edges.len(), 1),
            _ => panic!("expected graph-backed mindmap"),
        }
    }

    #[test]
    fn mindmap_preprocesses_front_matter_and_directives_without_losing_indentation() {
        let source = "---\ntitle: Native\n---\n%%{init: {\"theme\": \"neutral\"}}%%\nmindmap\n  root((mindmap))\n    Topic";
        let diagram = parse_mindmap(source).unwrap();
        assert_eq!(diagram.nodes.len(), 2);
        assert_eq!(diagram.edges.len(), 1);
    }

    const CLASS_SRC: &str = "classDiagram
  class Animal { +name: String; +speak() void }
  class Dog
  Animal <|-- Dog : extends";

    const XYCHART_SRC: &str = "xychart-beta
  title \"Q1 Sales\"
  x-axis [Jan, Feb, Mar]
  y-axis 0 --> 100
  bar [40, 60, 45]
  line [35, 55, 48]";

    const GANTT_SRC: &str = "gantt
  title Project
  dateFormat YYYY-MM-DD
  section Phase 1
    Design :done, t1, 2026-01-01, 5d
    Build :t2, after t1, 3d";

    const PIE_SRC: &str = "pie showData
  \"Dogs\" : 60
  \"Cats\" : 40";

    const SANKEY_SRC: &str = "sankey
Grid,\"Heating, homes\",113.726
Grid,Losses,56";

    const GITGRAPH_SRC: &str = "gitGraph LR:
commit id: \"root\" msg: \"Initial commit\"
branch develop order: 1
commit id: \"feature\" tag: \"v1\"
checkout main
merge develop id: \"merge-1\"";

    const ER_SRC: &str = "erDiagram
CUSTOMER ||--o{ ORDER : places
CUSTOMER {
string name PK \"display name\"
string email UK
}
ORDER[Purchase] {
int id PK
}";

    const C4_SRC: &str = "C4Context
title Banking System
Person(customer, \"Customer\", \"Uses online banking\")
System_Boundary(bank, \"Bank\") {
System(web, \"Internet Banking\", \"Handles accounts\")
}
Rel(customer, web, \"Uses\", \"HTTPS\")";

    #[test]
    fn class_diagram_parses_nodes() {
        let d = parse_class_diagram(CLASS_SRC).unwrap();
        assert_eq!(d.nodes.len(), 2);
        assert!(d.nodes.iter().any(|n| n.id == "Animal"));
        assert!(d.nodes.iter().any(|n| n.id == "Dog"));
    }

    #[test]
    fn class_diagram_parses_relationship() {
        let d = parse_class_diagram(CLASS_SRC).unwrap();
        assert_eq!(d.relationships.len(), 1);
        assert_eq!(d.relationships[0].kind, RelKind::Inheritance);
    }

    #[test]
    fn class_diagram_compartments() {
        let d = parse_class_diagram(CLASS_SRC).unwrap();
        let animal = d.nodes.iter().find(|n| n.id == "Animal").unwrap();
        assert!(!animal.compartments.is_empty());
    }

    #[test]
    fn xychart_parses_title() {
        let d = parse_xychart(XYCHART_SRC).unwrap();
        assert_eq!(d.title.as_deref(), Some("Q1 Sales"));
    }

    #[test]
    fn xychart_parses_categories() {
        let d = parse_xychart(XYCHART_SRC).unwrap();
        let cats = d.x_axis.as_ref().unwrap().categories.clone();
        assert_eq!(cats, vec!["Jan", "Feb", "Mar"]);
    }

    #[test]
    fn xychart_parses_series() {
        let d = parse_xychart(XYCHART_SRC).unwrap();
        assert_eq!(d.series.len(), 2);
        let bar = d.series.iter().find(|s| s.kind == SeriesKind::Bar).unwrap();
        assert_eq!(
            bar.data.iter().map(|point| point.value).collect::<Vec<_>>(),
            vec![40.0, 60.0, 45.0]
        );
    }

    #[test]
    fn xychart_grammar_preserves_orientation_axis_titles_and_series_names() {
        let diagram = parse_xychart(
            "xychart horizontal\n\
             x-axis \"Quarter\" [Q1, Q2]\n\
             y-axis Revenue -10 --> 50\n\
             bar \"Forecast\" [+12, -4]\n",
        )
        .unwrap();
        assert_eq!(diagram.orientation, ChartOrientation::Horizontal);
        assert_eq!(
            diagram.x_axis.as_ref().unwrap().title.as_deref(),
            Some("Quarter")
        );
        let y_axis = diagram.y_axis.as_ref().unwrap();
        assert_eq!(y_axis.title.as_deref(), Some("Revenue"));
        assert_eq!((y_axis.min, y_axis.max), (-10.0, 50.0));
        assert_eq!(diagram.series[0].label.as_deref(), Some("Forecast"));
        assert_eq!(
            diagram.series[0]
                .data
                .iter()
                .map(|point| point.value)
                .collect::<Vec<_>>(),
            [12.0, -4.0]
        );
    }

    #[test]
    fn xychart_grammar_preserves_accessibility_metadata() {
        let diagram = parse_xychart(
            "xychart\naccTitle: Quarterly revenue\naccDescr {\n  Forecast and actuals\n}\nline [1, 2]\n",
        )
        .unwrap();
        assert_eq!(
            diagram.accessibility_title.as_deref(),
            Some("Quarterly revenue")
        );
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Forecast and actuals")
        );
    }

    #[test]
    fn xychart_preserves_mixed_point_labels() {
        let diagram = parse_xychart(
            "xychart\nx-axis [A, B, C]\nline \"Models\" [3.8 \"Phi-3\", 7, 540 \"PaLM, 2\"]\nbar [1 \"One\", 2, 3 \"Three\"]\n",
        )
        .unwrap();
        assert_eq!(diagram.series[0].data[0].value, 3.8);
        assert_eq!(diagram.series[0].data[0].label.as_deref(), Some("Phi-3"));
        assert_eq!(diagram.series[0].data[1].label, None);
        assert_eq!(diagram.series[0].data[2].label.as_deref(), Some("PaLM, 2"));
        assert_eq!(diagram.series[1].data[2].label.as_deref(), Some("Three"));
    }

    #[test]
    fn xychart_infers_numeric_x_positions_and_truncates_categorical_data() {
        let inferred = parse_xychart("xychart\nx-axis Samples\nline [10, 20, 30]\n").unwrap();
        let axis = inferred.x_axis.unwrap();
        assert_eq!(axis.kind, AxisKind::Numeric);
        assert_eq!((axis.min, axis.max), (1.0, 3.0));
        assert_eq!(axis.title.as_deref(), Some("Samples"));

        let categorical =
            parse_xychart("xychart\nx-axis [A, B]\nbar [1, 2, 99]\nline [3, 4, 88]\n").unwrap();
        assert!(categorical
            .series
            .iter()
            .all(|series| series.data.len() == 2));
    }

    #[test]
    fn xychart_preserves_core_init_configuration() {
        let diagram = parse_xychart(
            "%%{init: {\"xyChart\": {\"width\": 720, \"height\": 440, \"chartOrientation\": \"horizontal\", \"plotReservedSpacePercent\": 65, \"titleFontSize\": 24, \"titlePadding\": 14, \"showTitle\": false, \"showLegend\": false, \"legendFontSize\": 18, \"legendPadding\": 16, \"showDataLabel\": true, \"showDataLabelOutsideBar\": true, \"xAxis\": {\"showLabel\": false, \"labelFontSize\": 13, \"labelPadding\": 7, \"labelRotation\": -45, \"showTitle\": false, \"titleFontSize\": 18, \"titlePadding\": 9, \"showTick\": false, \"tickLength\": 11, \"tickWidth\": 3, \"showAxisLine\": false, \"axisLineWidth\": 4}, \"yAxis\": {\"showLabel\": true, \"labelFontSize\": 15, \"labelPadding\": 8, \"labelRotation\": 30, \"showTitle\": true, \"titleFontSize\": 19, \"titlePadding\": 10, \"showTick\": true, \"tickLength\": 12, \"tickWidth\": 4, \"showAxisLine\": true, \"axisLineWidth\": 5}}, \"themeVariables\": {\"xyChart\": {\"dataLabelColor\": \"#123456\"}}}}%%\nxychart\ntitle Hidden\nbar [10, 20]\n",
        )
        .unwrap();

        assert_eq!(diagram.xy_config.width, Some(720.0));
        assert_eq!(diagram.xy_config.height, Some(440.0));
        assert_eq!(
            diagram.xy_config.chart_orientation,
            Some(ChartOrientation::Horizontal)
        );
        assert_eq!(diagram.orientation, ChartOrientation::Horizontal);
        assert_eq!(diagram.xy_config.plot_reserved_space_percent, Some(65.0));
        assert_eq!(diagram.xy_config.title_font_size, Some(24.0));
        assert_eq!(diagram.xy_config.title_padding, Some(14.0));
        assert_eq!(diagram.xy_config.show_title, Some(false));
        assert_eq!(diagram.xy_config.show_legend, Some(false));
        assert_eq!(diagram.xy_config.legend_font_size, Some(18.0));
        assert_eq!(diagram.xy_config.legend_padding, Some(16.0));
        assert_eq!(diagram.xy_config.show_data_label, Some(true));
        assert_eq!(diagram.xy_config.show_data_label_outside_bar, Some(true));
        assert_eq!(
            diagram.xy_config.data_label_color.as_deref(),
            Some("#123456")
        );
        assert_eq!(diagram.xy_config.x_axis.show_label, Some(false));
        assert_eq!(diagram.xy_config.x_axis.label_font_size, Some(13.0));
        assert_eq!(diagram.xy_config.x_axis.label_padding, Some(7.0));
        assert_eq!(diagram.xy_config.x_axis.label_rotation, Some(-45.0));
        assert_eq!(diagram.xy_config.x_axis.show_title, Some(false));
        assert_eq!(diagram.xy_config.x_axis.title_font_size, Some(18.0));
        assert_eq!(diagram.xy_config.x_axis.title_padding, Some(9.0));
        assert_eq!(diagram.xy_config.x_axis.show_tick, Some(false));
        assert_eq!(diagram.xy_config.x_axis.tick_length, Some(11.0));
        assert_eq!(diagram.xy_config.x_axis.tick_width, Some(3.0));
        assert_eq!(diagram.xy_config.x_axis.show_axis_line, Some(false));
        assert_eq!(diagram.xy_config.x_axis.axis_line_width, Some(4.0));
        assert_eq!(diagram.xy_config.y_axis.show_label, Some(true));
        assert_eq!(diagram.xy_config.y_axis.label_font_size, Some(15.0));
        assert_eq!(diagram.xy_config.y_axis.label_rotation, Some(30.0));
        assert_eq!(diagram.xy_config.y_axis.show_tick, Some(true));
        assert_eq!(diagram.xy_config.y_axis.tick_length, Some(12.0));
        assert_eq!(diagram.xy_config.y_axis.tick_width, Some(4.0));
        assert_eq!(diagram.xy_config.y_axis.axis_line_width, Some(5.0));

        let explicit = parse_xychart(
            "%%{init: {\"xyChart\": {\"chartOrientation\": \"horizontal\"}}}%%\nxychart vertical\nline [1, 2]\n",
        )
        .unwrap();
        assert_eq!(explicit.orientation, ChartOrientation::Vertical);

        let out_of_range = parse_xychart(
            "%%{init: {\"xyChart\": {\"xAxis\": {\"labelRotation\": 91}}}}%%\nxychart\nline [1, 2]\n",
        )
        .unwrap();
        assert_eq!(out_of_range.xy_config.x_axis.label_rotation, None);
    }

    #[test]
    fn xychart_preserves_axis_theme_colors() {
        let diagram = parse_xychart(
            "%%{init: {\"themeVariables\": {\"xyChart\": {\"backgroundColor\": \"#010203\", \"titleColor\": \"#040506\", \"plotColorPalette\": \"#070809, #0a0b0c\", \"xAxisLabelColor\": \"#110001\", \"xAxisTitleColor\": \"#220002\", \"xAxisTickColor\": \"#330003\", \"xAxisLineColor\": \"#440004\", \"yAxisLabelColor\": \"#550005\", \"yAxisTitleColor\": \"#660006\", \"yAxisTickColor\": \"#770007\", \"yAxisLineColor\": \"#880008\"}}}}%%\nxychart\nx-axis Quarter [Q1, Q2]\ny-axis Revenue 0 --> 20\nbar [10, 20]\n",
        )
        .unwrap();

        assert_eq!(
            diagram.xy_config.background_color.as_deref(),
            Some("#010203")
        );
        assert_eq!(diagram.xy_config.title_color.as_deref(), Some("#040506"));
        assert_eq!(
            diagram.xy_config.plot_color_palette,
            Some(vec!["#070809".into(), "#0a0b0c".into()])
        );
        assert_eq!(
            diagram.xy_config.x_axis.label_color.as_deref(),
            Some("#110001")
        );
        assert_eq!(
            diagram.xy_config.x_axis.title_color.as_deref(),
            Some("#220002")
        );
        assert_eq!(
            diagram.xy_config.x_axis.tick_color.as_deref(),
            Some("#330003")
        );
        assert_eq!(
            diagram.xy_config.x_axis.axis_line_color.as_deref(),
            Some("#440004")
        );
        assert_eq!(
            diagram.xy_config.y_axis.label_color.as_deref(),
            Some("#550005")
        );
        assert_eq!(
            diagram.xy_config.y_axis.title_color.as_deref(),
            Some("#660006")
        );
        assert_eq!(
            diagram.xy_config.y_axis.tick_color.as_deref(),
            Some("#770007")
        );
        assert_eq!(
            diagram.xy_config.y_axis.axis_line_color.as_deref(),
            Some("#880008")
        );
    }

    #[test]
    fn xychart_grammar_rejects_categorical_y_axis_and_invalid_data() {
        assert!(parse_xychart("xychart\ny-axis [low, high]\nline [1, 2]\n").is_err());
        assert!(parse_xychart("xychart\nline [1, nope]\n").is_err());
    }

    #[test]
    fn quadrant_parses_labels_and_normalized_points() {
        let diagram = parse_quadrant_chart(
            "quadrantChart\n\
             title Native portfolio\n\
             x-axis Low reach --> High reach\n\
             y-axis Low impact --> High impact\n\
             quadrant-1 Invest\n\
             quadrant-2 Explore\n\
             quadrant-3 Retire\n\
             quadrant-4 Maintain\n\
             Metal: [0.75, 0.80]\n\
             Direct2D: [0.35, 0.45]\n",
        )
        .unwrap();

        assert_eq!(diagram.kind, ChartKind::Quadrant);
        assert_eq!(diagram.title.as_deref(), Some("Native portfolio"));
        assert_eq!(diagram.quadrant_labels[0].as_deref(), Some("Invest"));
        assert_eq!(
            diagram.x_axis.unwrap().categories,
            ["Low reach", "High reach"]
        );
        assert_eq!(diagram.quadrant_points.len(), 2);
        assert_eq!(diagram.quadrant_points[0].label, "Metal");
        assert_eq!(diagram.quadrant_points[0].x, 0.75);
        assert_eq!(diagram.quadrant_points[0].y, 0.8);
    }

    #[test]
    fn quadrant_parses_accessibility_metadata() {
        let diagram = parse_quadrant_chart(
            "quadrantChart\naccTitle: Portfolio matrix\naccDescr {\nNative renderer priorities\nacross backends\n}\nMetal: [0.75, 0.8]\n",
        )
        .unwrap();

        assert_eq!(
            diagram.accessibility_title.as_deref(),
            Some("Portfolio matrix")
        );
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Native renderer priorities\nacross backends")
        );
    }

    #[test]
    fn quadrant_parses_case_insensitive_keywords_unicode_and_markdown_text() {
        let source = "QuAdRaNtChArT\n\
            TiTlE Native portfolio\n\
            X-AxIs \"Low reach 📉\" ---> \"`High reach Ω`\"\n\
            QuAdRaNt-1 \"`Invest 🚀`\"\n\
            \"`Métal 渲染`\": [0.75, 0.80]\n";
        let diagram_type = detect_mermaid_type(source).unwrap();
        assert_eq!(diagram_type, MermaidDiagramType::Quadrant);

        let diagram = parse_quadrant_chart(source).unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Native portfolio"));
        assert_eq!(
            diagram.x_axis.unwrap().categories,
            ["Low reach 📉", "High reach Ω"]
        );
        assert_eq!(diagram.quadrant_labels[0].as_deref(), Some("Invest 🚀"));
        assert_eq!(diagram.quadrant_points[0].label, "Métal 渲染");
    }

    #[test]
    fn quadrant_parses_comments_empty_charts_and_one_sided_axes() {
        let empty = parse_quadrant_chart("%% comment\nquadrantChart").unwrap();
        assert!(empty.quadrant_points.is_empty());

        let diagram = parse_quadrant_chart(
            "quadrantChart\n\
             x-axis \"Urgent(* +=[❤\" --> %% preserve arrow\n\
             y-axis Engagement %% one label\n\
             quadrant-1 Plan %% label comment\n\
             \"Point1 : (* +=[❤\": [1, 0] %% point comment\n",
        )
        .unwrap();

        assert_eq!(diagram.x_axis.unwrap().categories, ["Urgent(* +=[❤ ⟶ "]);
        assert_eq!(diagram.y_axis.unwrap().categories, ["Engagement"]);
        assert_eq!(diagram.quadrant_labels[0].as_deref(), Some("Plan"));
        assert_eq!(diagram.quadrant_points[0].label, "Point1 : (* +=[❤");
    }

    #[test]
    fn quadrant_parses_layout_init_config() {
        let diagram = parse_quadrant_chart(
            "%%{init: {\"quadrantChart\": {\"chartWidth\": 720, \"chartHeight\": 540, \"xAxisPosition\": \"top\", \"yAxisPosition\": \"right\", \"pointRadius\": 11, \"quadrantPadding\": 18, \"quadrantInternalBorderStrokeWidth\": 3, \"quadrantExternalBorderStrokeWidth\": 5, \"titleFontSize\": 22, \"titlePadding\": 12, \"xAxisLabelFontSize\": 15, \"xAxisLabelPadding\": 21, \"yAxisLabelFontSize\": 16, \"yAxisLabelPadding\": 23, \"quadrantLabelFontSize\": 17, \"quadrantTextTopPadding\": 19, \"pointLabelFontSize\": 14, \"pointTextPadding\": 9}, \"themeVariables\": {\"quadrant1Fill\": \"#111111\", \"quadrant2Fill\": \"#222222\", \"quadrant3Fill\": \"#333333\", \"quadrant4Fill\": \"#444444\", \"quadrant1TextFill\": \"#aaaaaa\", \"quadrant2TextFill\": \"#bbbbbb\", \"quadrant3TextFill\": \"#cccccc\", \"quadrant4TextFill\": \"#dddddd\", \"quadrantPointFill\": \"#123456\", \"quadrantPointTextFill\": \"#234567\", \"quadrantXAxisTextFill\": \"#345678\", \"quadrantYAxisTextFill\": \"#456789\", \"quadrantInternalBorderStrokeFill\": \"#56789a\", \"quadrantExternalBorderStrokeFill\": \"#6789ab\", \"quadrantTitleFill\": \"#789abc\"}}}%%\nquadrantChart\nMetal: [0.75, 0.8]\n",
        )
        .unwrap();

        assert_eq!(diagram.quadrant_config.chart_width, Some(720.0));
        assert_eq!(diagram.quadrant_config.chart_height, Some(540.0));
        assert_eq!(
            diagram.quadrant_config.x_axis_position.as_deref(),
            Some("top")
        );
        assert_eq!(
            diagram.quadrant_config.y_axis_position.as_deref(),
            Some("right")
        );
        assert_eq!(diagram.quadrant_config.point_radius, Some(11.0));
        assert_eq!(diagram.quadrant_config.quadrant_padding, Some(18.0));
        assert_eq!(diagram.quadrant_config.internal_border_width, Some(3.0));
        assert_eq!(diagram.quadrant_config.external_border_width, Some(5.0));
        assert_eq!(diagram.quadrant_config.title_font_size, Some(22.0));
        assert_eq!(diagram.quadrant_config.title_padding, Some(12.0));
        assert_eq!(diagram.quadrant_config.x_axis_label_font_size, Some(15.0));
        assert_eq!(diagram.quadrant_config.x_axis_label_padding, Some(21.0));
        assert_eq!(diagram.quadrant_config.y_axis_label_font_size, Some(16.0));
        assert_eq!(diagram.quadrant_config.y_axis_label_padding, Some(23.0));
        assert_eq!(diagram.quadrant_config.quadrant_label_font_size, Some(17.0));
        assert_eq!(
            diagram.quadrant_config.quadrant_text_top_padding,
            Some(19.0)
        );
        assert_eq!(diagram.quadrant_config.point_label_font_size, Some(14.0));
        assert_eq!(diagram.quadrant_config.point_text_padding, Some(9.0));
        assert_eq!(
            diagram.quadrant_config.quadrant_fills,
            ["#111111", "#222222", "#333333", "#444444"].map(|value| Some(value.into()))
        );
        assert_eq!(
            diagram.quadrant_config.quadrant_text_fills,
            ["#aaaaaa", "#bbbbbb", "#cccccc", "#dddddd"].map(|value| Some(value.into()))
        );
        assert_eq!(
            diagram.quadrant_config.point_fill.as_deref(),
            Some("#123456")
        );
        assert_eq!(
            diagram.quadrant_config.point_text_fill.as_deref(),
            Some("#234567")
        );
        assert_eq!(
            diagram.quadrant_config.x_axis_text_fill.as_deref(),
            Some("#345678")
        );
        assert_eq!(
            diagram.quadrant_config.y_axis_text_fill.as_deref(),
            Some("#456789")
        );
        assert_eq!(
            diagram.quadrant_config.title_fill.as_deref(),
            Some("#789abc")
        );
    }

    #[test]
    fn quadrant_resolves_point_classes_and_inline_style_precedence() {
        let diagram = parse_quadrant_chart(
            "quadrantChart\n\
             Metal:::native: [0.75, 0.80] color: #ff3300\n\
             Direct2D: [0.55, 0.60] radius: 8, stroke-width: 2px\n\
             classDef native color: #109060, radius: 12, stroke-color: #310085, stroke-width: 4px\n",
        )
        .unwrap();

        let metal = &diagram.quadrant_points[0];
        assert_eq!(metal.color.as_deref(), Some("#ff3300"));
        assert_eq!(metal.radius, Some(12.0));
        assert_eq!(metal.stroke_color.as_deref(), Some("#310085"));
        assert_eq!(metal.stroke_width, Some(4.0));
        let direct2d = &diagram.quadrant_points[1];
        assert_eq!(direct2d.radius, Some(8.0));
        assert_eq!(direct2d.stroke_width, Some(2.0));
    }

    #[test]
    fn gantt_parses_sections() {
        let d = parse_gantt(GANTT_SRC).unwrap();
        assert_eq!(d.sections.len(), 1);
        assert_eq!(d.sections[0].label.as_deref(), Some("Phase 1"));
    }

    #[test]
    fn timeline_preserves_render_configuration_from_init_and_front_matter() {
        let (_, init) = parse_timeline(
            "%%{init: {\"fontSize\": \"20px\", \"timeline\": {\"padding\": 72, \"leftMargin\": 80, \"useMaxWidth\": true, \"disableMulticolor\": true}, \"themeVariables\": {\"fontFamily\": \"Avenir Next\", \"cScale0\": \"#112233\", \"cScaleLabel0\": \"#fefefe\", \"cScaleInv0\": \"#445566\"}}}%%\n\
             timeline\n2025 : Public beta\n2026 : General availability\n",
        )
        .unwrap();
        assert_eq!(init.config.padding, 72.0);
        assert_eq!(init.config.left_margin, 80.0);
        assert_eq!(init.config.font_size, 20.0);
        assert_eq!(init.config.font_family, "Avenir Next");
        assert!(init.config.use_max_width);
        assert!(init.config.disable_multicolor);
        assert_eq!(init.config.section_colors[0], "#112233");
        assert_eq!(init.config.section_label_colors[0], "#fefefe");
        assert_eq!(init.config.section_inverse_colors[0], "#445566");

        let (_, front_matter) = parse_timeline(
            "---\nconfig:\n  fontSize: 22\n  themeVariables:\n    fontFamily: Georgia\n  timeline:\n    padding: 24\n    leftMargin: 36\n    useMaxWidth: true\n    disableMulticolor: true\n---\ntimeline\n2025\n",
        )
        .unwrap();
        assert_eq!(front_matter.config.padding, 24.0);
        assert_eq!(front_matter.config.left_margin, 36.0);
        assert_eq!(front_matter.config.font_size, 22.0);
        assert_eq!(front_matter.config.font_family, "Georgia");
        assert!(front_matter.config.use_max_width);
        assert!(front_matter.config.disable_multicolor);
    }

    #[test]
    fn timeline_defaults_to_left_right_and_accepts_explicit_directions() {
        let (_, default_direction) = parse_timeline("timeline\n2025\n").unwrap();
        let (_, left_right) = parse_timeline("timeline LR\n2025\n").unwrap();
        let (_, top_down) = parse_timeline("timeline TD\n2025\n").unwrap();

        assert_eq!(default_direction.direction, TimelineDirection::LeftRight);
        assert_eq!(left_right.direction, TimelineDirection::LeftRight);
        assert_eq!(top_down.direction, TimelineDirection::TopDown);
    }

    #[test]
    fn timeline_preserves_upstream_delimiter_rich_labels_and_inline_events() {
        let (title, diagram) = parse_timeline(
            "timeline\n\
             title ;my;#title#;\n\
             section ;a;#bc-123#;\n\
             ;ta;sk1; : ;ev;ent1; : #ev#ent2# : [event3](http://example.com)\n",
        )
        .unwrap();

        assert_eq!(title.as_deref(), Some(";my;#title#;"));
        assert_eq!(diagram.sections[0].label.as_deref(), Some(";a;#bc-123#;"));
        assert_eq!(diagram.sections[0].periods[0].label, ";ta;sk1;");
        assert_eq!(
            diagram.sections[0].periods[0].events,
            [";ev;ent1;", "#ev#ent2#", "[event3](http://example.com)"]
        );
    }

    #[test]
    fn timeline_rejects_invalid_padding_by_falling_back_to_upstream_default() {
        let (_, negative) = parse_timeline(
            "%%{init: {\"timeline\": {\"padding\": -1}}}%%\ntimeline\n2025\n",
        )
        .unwrap();
        assert_eq!(negative.config.padding, 50.0);
    }

    #[test]
    fn gantt_parses_tasks() {
        let d = parse_gantt(GANTT_SRC).unwrap();
        assert_eq!(d.sections[0].tasks.len(), 2);
    }

    #[test]
    fn gantt_resolves_after_dependency() {
        let d = parse_gantt(GANTT_SRC).unwrap();
        let t2 = &d.sections[0].tasks[1];
        assert_eq!(t2.id, "t2");
        assert!(matches!(t2.start, TaskStart::After(_)));
    }

    #[test]
    fn gantt_parses_status() {
        let d = parse_gantt(GANTT_SRC).unwrap();
        assert!(d.sections[0].tasks[0].tags.done);
    }

    #[test]
    fn gantt_grammar_preserves_title_and_accessibility_metadata() {
        let diagram = parse_gantt(
            "gantt\n\
             title Native project\n\
             accTitle: Accessible project timeline\n\
             accDescr {\n  Build and ship\n}\n\
             section Delivery\n\
             Release :milestone, release, 2026-03-01, 0d\n",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Native project"));
        assert_eq!(
            diagram.accessibility_title.as_deref(),
            Some("Accessible project timeline")
        );
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Build and ship")
        );
    }

    #[test]
    fn gantt_grammar_rejects_missing_header_and_malformed_tasks() {
        assert!(parse_gantt("section Delivery\nRelease :r1, 2026-03-01, 1d").is_err());
        assert!(parse_gantt("gantt\nRelease :done,").is_err());
        assert!(parse_gantt("gantt\nRelease :r1, 2026-03-01, forever").is_err());
    }

    #[test]
    fn gantt_grammar_accepts_prefixed_title_section_and_task_labels() {
        let semicolon = parse_gantt(
            "gantt\ntitle ;Release plan\nsection ;Build\n;Parser :parser, 2026-03-01, 1d",
        )
        .unwrap();
        assert_eq!(semicolon.title.as_deref(), Some("Release plan"));
        assert_eq!(semicolon.sections[0].label.as_deref(), Some("Build"));
        assert_eq!(semicolon.sections[0].tasks[0].label, "Parser");

        let hash = parse_gantt(
            "gantt\ntitle #Release plan\nsection #Build\n#Parser :parser, 2026-03-01, 1d",
        )
        .unwrap();
        assert_eq!(hash.title.as_deref(), Some("Release plan"));
        assert_eq!(hash.sections[0].label.as_deref(), Some("Build"));
        assert_eq!(hash.sections[0].tasks[0].label, "Parser");

        let delimited = parse_gantt(
            "gantt;title ;Release plan;section ;Build;Parser :parser, 2026-03-01, 1d",
        )
        .unwrap();
        assert_eq!(delimited.sections[0].tasks[0].label, "Parser");
    }

    #[test]
    fn gantt_grammar_lowers_html_break_variants_to_semantic_newlines() {
        let diagram = parse_gantt(
            "gantt\ntitle Release<br>Plan\nsection Line1<br>Line2<br/>Line3</br />Line4<br\t/>Line5\nTask<br />One :task, 2026-03-01, 1d",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Release\nPlan"));
        assert_eq!(
            diagram.sections[0].label.as_deref(),
            Some("Line1\nLine2\nLine3\nLine4\nLine5")
        );
        assert_eq!(diagram.sections[0].tasks[0].label, "Task\nOne");
    }

    #[test]
    fn gantt_preserves_task_links_and_callbacks() {
        let diagram = parse_gantt(
            "gantt\nTask :done, t1, 2026-03-01, 2d\nclick t1 call inspectTask(t1, release) href \"https://example.com/task/call\"\n",
        )
        .unwrap();
        let task = &diagram.sections[0].tasks[0];
        assert_eq!(task.link.as_deref(), Some("https://example.com/task/call"));
        assert_eq!(task.callback.as_deref(), Some("inspectTask"));
        assert_eq!(task.callback_args.as_deref(), Some("t1, release"));

        assert!(parse_gantt("gantt\nclick missing href \"https://example.com\"\n").is_err());
        assert!(parse_gantt("gantt\nTask :t1, 2026-03-01, 1d\nclick t1\n").is_err());
    }

    #[test]
    fn gantt_preserves_calendar_and_axis_controls() {
        let diagram = parse_gantt(
            "gantt\naxisFormat %m/%d\ntickInterval 2weeks\nexcludes weekends, 2026-01-01\nexcludes monday\nincludes 2026-01-03, 2026-01-03\ninclusiveEndDates\ntopAxis\ntodayMarker off\nweekday monday\nweekend friday\nTask :t1, 2026-01-01, 2d\n",
        ).unwrap();
        assert_eq!(diagram.config.axis_format.as_deref(), Some("%m/%d"));
        assert_eq!(diagram.config.tick_interval.as_deref(), Some("2weeks"));
        assert_eq!(diagram.config.excludes, ["weekends", "2026-01-01", "monday"]);
        assert_eq!(diagram.config.includes, ["2026-01-03"]);
        assert!(diagram.config.inclusive_end_dates);
        assert!(diagram.config.top_axis);
        assert_eq!(diagram.config.today_marker.as_deref(), Some("off"));
        assert_eq!(diagram.config.weekday.as_deref(), Some("monday"));
        assert_eq!(diagram.config.weekend.as_deref(), Some("friday"));

        let compact = parse_gantt(
            "---\ndisplayMode: compact\n---\ngantt\nTask :t1, 2026-01-01, 1d\n",
        ).unwrap();
        assert_eq!(compact.config.display_mode, GanttDisplayMode::Compact);
    }

    #[test]
    fn gantt_rejects_duration_schedules_that_exclude_every_weekday() {
        let excluded = "gantt\ndateFormat YYYY-MM-DD\nexcludes weekends,monday,tuesday,wednesday,thursday,friday\nweekend saturday\nsection weekends skip test\ntest1 :id1, 2019-02-01, 7d";
        let error = parse_gantt(excluded).unwrap_err();
        assert!(error.message.contains("valid Gantt date"));

        let valid = "gantt\ndateFormat YYYY-MM-DD\nexcludes weekends,monday,tuesday,wednesday,thursday\nweekend saturday\nsection weekends skip test\ntest1 :id1, 2019-02-01, 7d";
        parse_gantt(valid).expect("Friday remains available");
    }

    #[test]
    fn gantt_preserves_explicit_end_dates() {
        let diagram = parse_gantt(
            "gantt\ninclusiveEndDates\nRelease :release, 2026-03-01, 2026-03-03\n",
        ).unwrap();
        let task = &diagram.sections[0].tasks[0];
        assert_eq!(task.end, Some(TaskEnd::Date("2026-03-03".into())));
        assert_eq!(task.duration, GanttDuration::default());
    }

    #[test]
    fn gantt_preserves_multi_task_after_and_until_dependencies() {
        let diagram = parse_gantt(
            "gantt\nA :a, 2026-03-01, 2d\nB :b, 2026-03-02, 5d\nC :c, after a b, 1d\nWindow :w, 2026-02-28, until b c\n",
        ).unwrap();
        let tasks = &diagram.sections[0].tasks;
        assert_eq!(tasks[2].start, TaskStart::After(vec!["a".into(), "b".into()]));
        assert_eq!(tasks[2].dependencies, ["a", "b"]);
        assert_eq!(tasks[3].end, Some(TaskEnd::Until(vec!["b".into(), "c".into()])));

        assert!(parse_gantt("gantt\nA :a, after missing, 1d\n").is_err());
        assert!(parse_gantt("gantt\nA :a, after b, 1d\nB :b, after a, 1d\n").is_err());
        assert!(parse_gantt("gantt\nA :a, 2026-01-01, until missing\n").is_err());
    }

    #[test]
    fn gantt_generates_ids_and_preserves_sequential_task_semantics() {
        let diagram = parse_gantt(
            "gantt\nsection First\nAnchor :anchor, 2026-03-01, 2d\nGenerated :after anchor, 1d\nsection Second\nSequential :active, 3d\nDated :2026-03-10, 1d\n",
        ).unwrap();
        let tasks = diagram.sections.iter().flat_map(|section| &section.tasks).collect::<Vec<_>>();
        assert_eq!(tasks[1].id, "task1");
        assert_eq!(tasks[1].start, TaskStart::After(vec!["anchor".into()]));
        assert_eq!(tasks[2].id, "task2");
        assert_eq!(tasks[2].start, TaskStart::After(vec!["task1".into()]));
        assert!(tasks[2].tags.active);
        assert_eq!(tasks[3].id, "task3");
        assert_eq!(tasks[3].start, TaskStart::Date("2026-03-10".into()));
        assert!(parse_gantt("gantt\nFirst :2d\n").is_err());
    }

    #[test]
    fn gantt_preserves_combined_and_vertical_task_tags() {
        let diagram = parse_gantt(
            "gantt\nCombined :crit, done, milestone, combined, 2026-03-01, 0d\nDeadline :vert, active, deadline, 2026-03-05, 0d\n",
        ).unwrap();
        let tasks = &diagram.sections[0].tasks;
        assert_eq!(
            tasks[0].tags,
            GanttTaskTags {
                done: true,
                critical: true,
                milestone: true,
                ..GanttTaskTags::default()
            }
        );
        assert_eq!(
            tasks[1].tags,
            GanttTaskTags {
                active: true,
                vertical: true,
                ..GanttTaskTags::default()
            }
        );
        assert!(parse_gantt(
            "gantt\ndateFormat HH:mm\nMarker :vert, marker, 17:30, 2m\nMarker :vert, marker, 17:30, 2m\n"
        ).is_ok());
        assert!(parse_gantt(
            "gantt\nTask :task, 2026-01-01, 1d\nTask :task, 2026-01-02, 1d\n"
        ).is_err());
    }

    #[test]
    fn gantt_compiles_and_enforces_non_iso_date_formats() {
        let diagram = parse_gantt(
            "gantt\ndateFormat DD/MM/YYYY HH:mm\nsection Build\nTask :t1, 02/01/2026 06:30, 03/01/2026 18:45",
        ).unwrap();
        assert_eq!(diagram.date_format.source, "DD/MM/YYYY HH:mm");
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::Hour24));
        assert!(matches!(diagram.sections[0].tasks[0].end,
            Some(TaskEnd::Date(ref value)) if value == "03/01/2026 18:45"));
        assert!(parse_gantt("gantt\ndateFormat DD/MM/YYYY\nTask :t1, 2026-01-02, 1d")
            .unwrap_err().message.contains("does not match dateFormat"));
    }

    #[test]
    fn gantt_compiles_unpadded_time_formats() {
        let diagram = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD H:m:s\nTask :t1, 2026-03-01 4:5:6, 1s",
        ).unwrap();
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::Hour24Unpadded));
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::MinuteUnpadded));
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::SecondUnpadded));
    }

    #[test]
    fn gantt_compiles_quarter_formats() {
        let diagram = parse_gantt("gantt\ndateFormat YYYY-Q\nPlanning :p1, 2026-2, 1d").unwrap();
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::Quarter));
        assert!(parse_gantt("gantt\ndateFormat YYYY-Q\nBad :b, 2026-5, 1d").is_err());
    }

    #[test]
    fn gantt_compiles_signed_variable_width_year_formats() {
        let diagram = parse_gantt(
            "gantt\ndateFormat Y-MM-DD\nPlanning :p1, +2026-03-01, 1d",
        )
        .unwrap();
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::YearSigned));
        assert!(parse_gantt("gantt\ndateFormat Y-MM-DD\nAncient :a, -1-03-01, 1d").is_ok());
        assert!(parse_gantt("gantt\ndateFormat Y-MM-DD\nBad :b, +-03-01, 1d").is_err());
    }

    #[test]
    fn gantt_accepts_upstream_three_digit_year_fallback() {
        let diagram = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD\nVacation :trip, 202-12-01, 7d",
        )
        .unwrap();
        assert_eq!(diagram.sections[0].tasks[0].start, TaskStart::Date("202-12-01".into()));
        assert!(parse_gantt("gantt\ndateFormat YYYYMMDD\nBad :b, 202304, 1d").is_err());
    }

    #[test]
    fn gantt_compiles_text_month_literals_and_unix_formats() {
        let named = parse_gantt(
            "gantt\ndateFormat D MMMM YYYY [at] HH:mm:ss.SSS\nTask :t1, 2 January 2026 at 04:05:06.007, 1d",
        ).unwrap();
        assert!(named.date_format.parts.contains(&GanttDateFormatPart::MonthLong));
        let unix = parse_gantt("gantt\ndateFormat X\nTask :t1, 1767225600, 1767312000").unwrap();
        assert!(matches!(unix.sections[0].tasks[0].end, Some(TaskEnd::Date(_))));
        assert!(parse_gantt("gantt\ndateFormat YYYY-QQ\nTask :t1, 2026-01, 1d").is_err());
    }

    #[test]
    fn gantt_compiles_fractional_second_formats() {
        let one = parse_gantt("gantt\ndateFormat HH:mm:ss.S\nTask :t1, 00:00:00.5, 1s").unwrap();
        assert!(one.date_format.parts.contains(&GanttDateFormatPart::Millisecond1));
        let two = parse_gantt("gantt\ndateFormat HH:mm:ss.SS\nTask :t1, 00:00:00.25, 1s").unwrap();
        assert!(two.date_format.parts.contains(&GanttDateFormatPart::Millisecond2));
    }

    #[test]
    fn gantt_compiles_and_validates_ordinal_days() {
        let diagram = parse_gantt(
            "gantt\ndateFormat Do MMMM YYYY\nRelease :r1, 1st March 2026, 1d",
        ).unwrap();
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::DayOrdinal));
        assert!(parse_gantt("gantt\ndateFormat Do MMMM YYYY\nBad :b, 2st March 2026, 1d").is_err());
    }

    #[test]
    fn gantt_compiles_timezone_offset_formats() {
        let colon = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD[T]HH:mmZ\nTask :t1, 2026-01-02T04:05+02:30, 1h",
        ).unwrap();
        assert!(colon.date_format.parts.contains(&GanttDateFormatPart::TimezoneOffsetColon));

        let compact = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD[T]HH:mmZZ\nTask :t1, 2026-01-02T04:05-0730, 1h",
        ).unwrap();
        assert!(compact.date_format.parts.contains(&GanttDateFormatPart::TimezoneOffsetCompact));
        assert!(parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD[T]HH:mmZ\nTask :t1, 2026-01-02T04:05+0230, 1h",
        ).is_err());
    }

    #[test]
    fn gantt_accepts_single_component_seconds_format() {
        let diagram = parse_gantt(
            "gantt\ndateFormat ss\nsection Network Request\nRTT :rtt, 0, 20",
        ).unwrap();
        assert_eq!(diagram.date_format.parts, [GanttDateFormatPart::Second]);
        assert_eq!(diagram.sections[0].tasks[0].start, TaskStart::Date("0".into()));
        assert_eq!(diagram.sections[0].tasks[0].end, Some(TaskEnd::Date("20".into())));
    }

    #[test]
    fn gantt_compiles_twelve_hour_clock_formats() {
        let diagram = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD h:mm A\nMorning :am, 2026-03-01 9:30 AM, 1h\nNoon :pm, 2026-03-01 12:30 PM, 1h",
        ).unwrap();
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::Hour12));
        assert!(diagram.date_format.parts.contains(&GanttDateFormatPart::MeridiemUpper));

        let padded = parse_gantt(
            "gantt\ndateFormat YYYY-MM-DD hh:mm a\nEvening :pm, 2026-03-01 09:30 pm, 1h",
        ).unwrap();
        assert!(padded.date_format.parts.contains(&GanttDateFormatPart::Hour12Padded));
        assert!(padded.date_format.parts.contains(&GanttDateFormatPart::MeridiemLower));
    }

    #[test]
    fn gantt_compiles_named_weekday_formats() {
        let numeric = parse_gantt(
            "gantt\ndateFormat d YYYY-MM-DD\nRelease :r1, 0 2026-03-01, 1d",
        ).unwrap();
        assert!(numeric.date_format.parts.contains(&GanttDateFormatPart::WeekdayNumber));

        let minimum = parse_gantt(
            "gantt\ndateFormat dd YYYY-MM-DD\nRelease :r1, Su 2026-03-01, 1d",
        ).unwrap();
        assert!(minimum.date_format.parts.contains(&GanttDateFormatPart::WeekdayMin));

        let short = parse_gantt(
            "gantt\ndateFormat ddd YYYY-MM-DD\nRelease :r1, Sun 2026-03-01, 1d",
        ).unwrap();
        assert!(short.date_format.parts.contains(&GanttDateFormatPart::WeekdayShort));

        let long = parse_gantt(
            "gantt\ndateFormat dddd YYYY-MM-DD\nRelease :r1, Sunday 2026-03-01, 1d",
        ).unwrap();
        assert!(long.date_format.parts.contains(&GanttDateFormatPart::WeekdayLong));
        assert!(parse_gantt("gantt\ndateFormat d YYYY-MM-DD\nBad :b, 7 2026-03-01, 1d").is_err());
    }

    #[test]
    fn gantt_preserves_sub_day_duration_units() {
        let diagram = parse_gantt(
            "gantt\ndateFormat x\nA :a, 0, 20ms\nB :b, after a, 0.1s\nC :c, after b, 2m\nD :d, after c, 3h",
        ).unwrap();
        let tasks = &diagram.sections[0].tasks;
        assert_eq!(tasks[0].duration, GanttDuration { value: 20.0, unit: GanttDurationUnit::Milliseconds });
        assert_eq!(tasks[1].duration, GanttDuration { value: 0.1, unit: GanttDurationUnit::Seconds });
        assert_eq!(tasks[2].duration, GanttDuration { value: 2.0, unit: GanttDurationUnit::Minutes });
        assert_eq!(tasks[3].duration, GanttDuration { value: 3.0, unit: GanttDurationUnit::Hours });
    }

    #[test]
    fn pie_parses_slices() {
        let d = parse_pie(PIE_SRC).unwrap();
        assert_eq!(d.kind, ChartKind::Pie);
        assert!(d.show_data);
        assert_eq!(d.slices.len(), 2);
        assert_eq!(d.slices[0].label, "Dogs");
        assert_eq!(d.slices[0].value, 60.0);
    }

    #[test]
    fn pie_parses_title_accessibility_and_non_negative_values() {
        let d = parse_pie(
            "pie title Adoption\naccTitle: Adoption breakdown\naccDescr {\nDogs and cats\nby share\n}\n\"Dogs\": 0\n\"Cats\": 40.12",
        )
        .unwrap();
        assert_eq!(d.title.as_deref(), Some("Adoption"));
        assert_eq!(d.accessibility_title.as_deref(), Some("Adoption breakdown"));
        assert_eq!(
            d.accessibility_description.as_deref(),
            Some("Dogs and cats\nby share")
        );
        assert_eq!(d.slices[0].value, 0.0);
        assert!(!d.show_data);
    }

    #[test]
    fn pie_rejects_negative_values() {
        let error = parse_pie("pie\n\"Dogs\": -60.67").unwrap_err();
        assert!(error.message.contains("values must be non-negative"));
    }

    #[test]
    fn sankey_parses_csv_flows_and_nodes() {
        let d = parse_sankey(SANKEY_SRC).unwrap();
        assert_eq!(d.kind, ChartKind::Sankey);
        assert_eq!(d.flows.len(), 2);
        assert_eq!(d.sankey_nodes.len(), 3);
        assert_eq!(d.flows[0].target, "Heating, homes");
        assert_eq!(d.flows[0].weight, 113.726);
    }

    #[test]
    fn sankey_parses_case_insensitive_headers_and_quoted_weights() {
        let d = parse_sankey("SANKEY-BETA\nGrid,\"Heating, homes\",\"113.726\"").unwrap();
        assert_eq!(d.flows[0].source, "Grid");
        assert_eq!(d.flows[0].target, "Heating, homes");
        assert_eq!(d.flows[0].weight, 113.726);
    }

    #[test]
    fn sankey_requires_csv_rows_and_header_newline() {
        assert!(parse_sankey("sankey").is_err());
        assert!(parse_sankey("sankey A,B,1").is_err());
    }

    #[test]
    fn sankey_preserves_empty_rfc_csv_node_ids() {
        let d = parse_sankey("sankey\n,A,1\nA,,2\n\"\",B,3").unwrap();
        assert_eq!(d.flows[0].source, "");
        assert_eq!(d.flows[1].target, "");
        assert_eq!(d.flows[2].source, "");
    }

    #[test]
    fn gitgraph_parses_branch_history() {
        let d = parse_gitgraph(GITGRAPH_SRC).unwrap();
        assert_eq!(d.direction, DiagramDirection::Lr);
        assert_eq!(d.branches.len(), 2);
        assert_eq!(d.branches[1].order, Some(1));
        assert_eq!(d.events.len(), 5);
        assert!(matches!(
            &d.events[1],
            GitEvent::Checkout { branch } if branch == "develop"
        ));
        assert!(matches!(
            &d.events[4],
            GitEvent::Merge { from, id, resolved_id, parents, .. }
                if from == "develop"
                    && id.as_deref() == Some("merge-1")
                    && resolved_id == "merge-1"
                    && parents == &["root", "feature"]
        ));
    }

    #[test]
    fn gitgraph_parses_vertical_directions() {
        assert_eq!(
            parse_gitgraph("gitGraph TB:\ncommit").unwrap().direction,
            DiagramDirection::Tb
        );
        assert_eq!(
            parse_gitgraph("gitGraph BT:\ncommit").unwrap().direction,
            DiagramDirection::Bt
        );
    }

    #[test]
    fn gitgraph_branch_creation_checks_out_the_new_branch() {
        let d =
            parse_gitgraph("gitGraph\ncommit id: \"root\"\nbranch feature\ncommit id: \"work\"")
                .unwrap();
        assert!(matches!(
            &d.events[1],
            GitEvent::Checkout { branch } if branch == "feature"
        ));
        assert!(matches!(
            &d.events[2],
            GitEvent::Commit { branch, .. } if branch == "feature"
        ));
    }

    #[test]
    fn gitgraph_rejects_duplicate_branch_creation() {
        let error = parse_gitgraph("gitGraph\nbranch feature\nbranch feature").unwrap_err();
        assert!(error.message.contains("existing GitGraph branch"));
    }

    #[test]
    fn gitgraph_validates_merge_and_cherry_pick_history() {
        assert!(parse_gitgraph("gitGraph\ncommit\nmerge main").is_err());
        assert!(parse_gitgraph("gitGraph\ncommit\ncherry-pick id: \"missing\"").is_err());

        let source = "gitGraph\ncommit id: \"root\"\nbranch feature\ncommit id: \"work\"\ncheckout main\nmerge feature id: \"merged\"\nbranch release\ncherry-pick id: \"merged\"";
        let error = parse_gitgraph(source).unwrap_err();
        assert!(error.message.contains("requires a parent"));
    }

    #[test]
    fn gitgraph_parses_cherry_pick_metadata() {
        let d = parse_gitgraph(
            "gitGraph\ncommit id: \"root\"\ncommit id: \"abc123\"\nbranch release\ncherry-pick id: \"abc123\" parent: \"root\"",
        )
        .unwrap();
        assert!(matches!(
            &d.events[3],
            GitEvent::CherryPick { id, parent, branch, .. }
                if id == "abc123"
                    && parent.as_deref() == Some("root")
                    && branch == "release"
        ));
    }

    #[test]
    fn gitgraph_preserves_repeated_tags_in_source_order() {
        let d = parse_gitgraph(
            "gitGraph\ncommit id: \"root\" tag: \"v1\" tag: \"stable\"\nbranch release\ncherry-pick id: \"root\" tag: \"picked\" tag: \"backport\"\ncheckout main\nmerge release tag: \"v2\" tag: \"latest\"",
        )
        .unwrap();
        assert!(matches!(
            &d.events[0],
            GitEvent::Commit { tags, .. } if tags == &["v1", "stable"]
        ));
        assert!(matches!(
            &d.events[2],
            GitEvent::CherryPick { tags, .. } if tags == &["picked", "backport"]
        ));
        assert!(matches!(
            &d.events[4],
            GitEvent::Merge { tags, .. } if tags == &["v2", "latest"]
        ));
    }

    #[test]
    fn gitgraph_parses_all_commit_types() {
        let d = parse_gitgraph(
            "gitGraph\ncommit id: \"normal\" type: NORMAL\ncommit id: \"reverse\" type: REVERSE\ncommit id: \"highlight\" type: HIGHLIGHT",
        )
        .unwrap();
        assert!(matches!(
            &d.events[0],
            GitEvent::Commit {
                type_: GitCommitType::Normal,
                ..
            }
        ));
        assert!(matches!(
            &d.events[1],
            GitEvent::Commit {
                type_: GitCommitType::Reverse,
                ..
            }
        ));
        assert!(matches!(
            &d.events[2],
            GitEvent::Commit {
                type_: GitCommitType::Highlight,
                ..
            }
        ));
    }

    #[test]
    fn gitgraph_parses_title_and_accessibility_metadata() {
        let source = "gitGraph TB:\ntitle Release history\naccTitle: Accessible release history\naccDescr {\nTwo branches\nand one merge\n}\ncommit";
        let d = parse_gitgraph(source).unwrap();
        assert_eq!(d.title.as_deref(), Some("Release history"));
        assert_eq!(
            d.accessibility_title.as_deref(),
            Some("Accessible release history")
        );
        assert_eq!(
            d.accessibility_description.as_deref(),
            Some("Two branches\nand one merge")
        );
    }

    #[test]
    fn er_parses_entities_attributes_and_cardinalities() {
        let d = parse_er_diagram(ER_SRC).unwrap();
        assert_eq!(d.kind, StructuralKind::Er);
        assert_eq!(
            d.nodes
                .iter()
                .map(|node| node.id.as_str())
                .collect::<Vec<_>>(),
            vec!["CUSTOMER", "ORDER"]
        );
        assert_eq!(d.relationships.len(), 1);
        assert_eq!(d.relationships[0].from_mult.as_deref(), Some("1"));
        assert_eq!(d.relationships[0].to_mult.as_deref(), Some("0..*"));
        let customer = d.nodes.iter().find(|node| node.id == "CUSTOMER").unwrap();
        assert_eq!(customer.compartments[0].entries.len(), 2);
        let order = d.nodes.iter().find(|node| node.id == "ORDER").unwrap();
        assert_eq!(order.label, "Purchase");
    }

    #[test]
    fn c4_parses_elements_boundaries_and_relationships() {
        let d = parse_c4_diagram(C4_SRC).unwrap();
        assert_eq!(d.kind, StructuralKind::C4);
        assert_eq!(d.title.as_deref(), Some("Banking System"));
        assert_eq!(d.nodes.len(), 2);
        assert_eq!(d.groups.len(), 1);
        assert_eq!(d.groups[0].id, "bank");
        assert_eq!(
            d.nodes
                .iter()
                .find(|node| node.id == "web")
                .and_then(|node| node.parent_group.as_deref()),
            Some("bank")
        );
        assert_eq!(d.relationships.len(), 1);
        assert_eq!(d.relationships[0].from, "customer");
        assert_eq!(d.relationships[0].to, "web");
    }

    #[test]
    fn c4_preserves_nested_boundary_membership() {
        let d = parse_c4_diagram(
            "C4Deployment\nDeployment_Node(cloud, \"Cloud\") {\nContainer_Boundary(apps, \"Apps\") {\nContainer(api, \"API\", \"Rust\")\n}\n}",
        )
        .unwrap();
        assert_eq!(d.groups.len(), 2);
        assert_eq!(d.groups[1].parent_group.as_deref(), Some("cloud"));
        assert_eq!(d.nodes[0].parent_group.as_deref(), Some("apps"));
    }

    #[test]
    fn c4_preserves_database_and_queue_element_kinds() {
        let diagram = parse_c4_diagram(
            "C4Component\nSystemDb_Ext(catalog, \"Catalog\")\nContainerQueue(events, \"Events\", \"Kafka\")\nComponentDb(store, \"Store\", \"SQLite\")",
        )
        .unwrap();
        assert_eq!(diagram.nodes[0].node_kind, StructuralNodeKind::Database);
        assert_eq!(diagram.nodes[1].node_kind, StructuralNodeKind::Queue);
        assert_eq!(diagram.nodes[2].node_kind, StructuralNodeKind::Database);
    }

    #[test]
    fn dispatch_flowchart() {
        let src = "flowchart LR\n  A --> B";
        match parse_any_mermaid(src).unwrap() {
            MermaidDiagram::Graph(_) => {}
            _ => panic!("expected Graph"),
        }
    }

    #[test]
    fn dispatch_class_diagram() {
        let src = "classDiagram\n  class Foo";
        match parse_any_mermaid(src).unwrap() {
            MermaidDiagram::Structural(_) => {}
            _ => panic!("expected Structural"),
        }
    }

    #[test]
    fn dispatch_xychart() {
        let src = "xychart-beta\n  bar [1,2,3]";
        match parse_any_mermaid(src).unwrap() {
            MermaidDiagram::Chart(_) => {}
            _ => panic!("expected Chart"),
        }
    }

    #[test]
    fn dispatch_gantt() {
        let src = "gantt\n  dateFormat YYYY-MM-DD";
        match parse_any_mermaid(src).unwrap() {
            MermaidDiagram::Temporal(_) => {}
            _ => panic!("expected Temporal"),
        }
    }

    #[test]
    fn dispatch_pie() {
        match parse_any_mermaid(PIE_SRC).unwrap() {
            MermaidDiagram::Chart(chart) => assert_eq!(chart.kind, ChartKind::Pie),
            _ => panic!("expected Chart"),
        }
    }

    #[test]
    fn dispatch_quadrant() {
        let src = "quadrantChart\nquadrant-1 Invest\nMetal: [0.75, 0.8]";
        match parse_any_mermaid(src).unwrap() {
            MermaidDiagram::Chart(chart) => assert_eq!(chart.kind, ChartKind::Quadrant),
            _ => panic!("expected chart diagram"),
        }
    }

    #[test]
    fn dispatch_sankey() {
        match parse_any_mermaid(SANKEY_SRC).unwrap() {
            MermaidDiagram::Chart(chart) => assert_eq!(chart.kind, ChartKind::Sankey),
            _ => panic!("expected Chart"),
        }
    }

    #[test]
    fn dispatch_gitgraph() {
        match parse_any_mermaid(GITGRAPH_SRC).unwrap() {
            MermaidDiagram::Temporal(diagram) => assert_eq!(diagram.kind, TemporalKind::Git),
            _ => panic!("expected Temporal"),
        }
    }

    #[test]
    fn dispatch_er() {
        match parse_any_mermaid(ER_SRC).unwrap() {
            MermaidDiagram::Structural(diagram) => assert_eq!(diagram.kind, StructuralKind::Er),
            _ => panic!("expected Structural"),
        }
    }

    #[test]
    fn dispatch_c4() {
        match parse_any_mermaid(C4_SRC).unwrap() {
            MermaidDiagram::Structural(diagram) => assert_eq!(diagram.kind, StructuralKind::C4),
            _ => panic!("expected Structural"),
        }
    }

    #[test]
    fn sequence_parses_core_events_and_implicit_participants() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nautonumber\nparticipant A as Alice\nA->>+Bob: Hello Bob\nnote right of Bob: Ready\ndeactivate Bob\n",
        )
        .unwrap();
        assert!(diagram.auto_number);
        assert_eq!(diagram.participants.len(), 2);
        assert_eq!(diagram.participants[0].label.text, "Alice");
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::AutoNumber { visible: true, .. }
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Message { from, to, activate: true, .. }
                if from == "A" && to == "Bob"
        ));
        assert!(matches!(
            &diagram.events[2],
            SequenceEvent::Note {
                placement: SequenceNotePlacement::RightOf,
                ..
            }
        ));
        assert!(matches!(
            &diagram.events[3],
            SequenceEvent::Activation { participant, active: false } if participant == "Bob"
        ));
    }

    #[test]
    fn dispatch_sequence() {
        match parse_any_mermaid("sequenceDiagram\nAlice-->>Bob: Hello").unwrap() {
            MermaidDiagram::Sequence(diagram) => assert_eq!(diagram.events.len(), 1),
            _ => panic!("expected Sequence"),
        }
    }

    #[test]
    fn state_parses_graph_compatible_core() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\ndirection LR\nstate \"Still waiting\" as Still\n[*] --> Still\nStill --> Moving: begin motion\nMoving: In motion\nMoving --> [*]: stop\n",
        )
        .expect("state core should parse");

        assert_eq!(diagram.direction, DiagramDirection::Lr);
        assert_eq!(diagram.nodes.len(), 4);
        assert_eq!(diagram.edges.len(), 3);
        assert_eq!(
            diagram
                .nodes
                .iter()
                .find(|node| node.id == "Still")
                .unwrap()
                .label
                .text,
            "Still waiting"
        );
        assert_eq!(
            diagram.edges[1].label.as_ref().unwrap().text,
            "begin motion"
        );
        assert_eq!(
            diagram
                .nodes
                .iter()
                .find(|node| node.id == "Moving")
                .unwrap()
                .label
                .text,
            "In motion"
        );
        assert_eq!(
            diagram
                .nodes
                .iter()
                .filter(|node| node.shape == Some(DiagramShape::Ellipse))
                .count(),
            2
        );
    }

    #[test]
    fn dispatch_state_to_graph_ir() {
        match parse_any_mermaid("stateDiagram\nReady --> Running").unwrap() {
            MermaidDiagram::Graph(diagram) => assert_eq!(diagram.edges.len(), 1),
            _ => panic!("expected graph-compatible state diagram"),
        }
    }

    #[test]
    fn state_parses_choice_pseudostates() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate First <<choice>>\nstate Second [[choice]]\nReady --> First\nFirst --> Second: continue\n",
        )
        .expect("choice pseudostates should parse");

        for id in ["First", "Second"] {
            let node = diagram.nodes.iter().find(|node| node.id == id).unwrap();
            assert_eq!(node.shape, Some(DiagramShape::Diamond));
            assert_eq!(node.label.text, "");
        }
    }

    #[test]
    fn state_parses_fork_and_join_pseudostates() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate WorkFork <<fork>>\nstate WorkJoin [[join]]\nReady --> WorkFork\nWorkFork --> Running\nRunning --> WorkJoin\n",
        )
        .expect("fork and join pseudostates should parse");

        for id in ["WorkFork", "WorkJoin"] {
            let node = diagram.nodes.iter().find(|node| node.id == id).unwrap();
            assert_eq!(node.shape, Some(DiagramShape::Bar));
            assert_eq!(
                node.style.as_ref().unwrap().fill.as_deref(),
                Some("#111827")
            );
        }
    }

    #[test]
    fn state_parses_inline_styles() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nReady --> Running\nstyle Ready fill:#fee2e2,stroke:#991b1b,color:#111827,stroke-width:3px,font-size:24px,font-weight:bold,font-style:italic,font-family:\"Avenir Next\"\n",
        )
        .expect("state inline styles should parse");
        let style = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Ready")
            .unwrap()
            .style
            .as_ref()
            .unwrap();

        assert_eq!(style.fill.as_deref(), Some("#fee2e2"));
        assert_eq!(style.stroke.as_deref(), Some("#991b1b"));
        assert_eq!(style.text_color.as_deref(), Some("#111827"));
        assert_eq!(style.stroke_width, Some(3.0));
        assert_eq!(style.font_size, Some(24.0));
        assert_eq!(style.font_weight, Some(700));
        assert_eq!(style.font_italic, Some(true));
        assert_eq!(style.font_family.as_deref(), Some("Avenir Next"));
    }

    #[test]
    fn state_lowers_background_and_border_style_aliases() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclassDef emphasized background:  #bbb,border:1.5px solid red\nReady:::emphasized --> Done\n",
        )
        .expect("CSS-like state style aliases should parse");

        let ready = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Ready")
            .expect("styled state node");
        let style = ready.style.as_ref().expect("resolved state style");
        assert_eq!(style.fill.as_deref(), Some("#bbb"));
        assert_eq!(style.stroke.as_deref(), Some("red"));
        assert_eq!(style.stroke_width, Some(1.5));
    }

    #[test]
    fn state_resolves_reusable_style_classes() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclass Ready,Waiting warning\nclassDef warning fill:#fef3c7,stroke:#92400e,color:#451a03,stroke-width:2px\nReady --> Waiting\n",
        )
        .expect("state style classes should parse");

        for id in ["Ready", "Waiting"] {
            let style = diagram
                .nodes
                .iter()
                .find(|node| node.id == id)
                .unwrap()
                .style
                .as_ref()
                .unwrap();
            assert_eq!(style.fill.as_deref(), Some("#fef3c7"));
            assert_eq!(style.stroke.as_deref(), Some("#92400e"));
            assert_eq!(style.text_color.as_deref(), Some("#451a03"));
            assert_eq!(style.stroke_width, Some(2.0));
        }
    }

    #[test]
    fn state_rejects_unknown_style_classes() {
        let error = parse_state_diagram("stateDiagram-v2\nclass Ready missing\n")
            .expect_err("unknown state classes should fail");

        assert!(error.message.contains("unknown state style class"));
    }

    #[test]
    fn state_resolves_inline_class_shorthand() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclassDef quiet fill:#f8fafc,stroke:#64748b\nclassDef active fill:#dcfce7,color:#14532d\n[*]:::quiet --> Still:::quiet\nStill --> Moving:::active\nCrash:::active\n",
        )
        .expect("state inline class shorthand should parse");

        let still = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Still")
            .unwrap();
        assert_eq!(
            still.style.as_ref().unwrap().fill.as_deref(),
            Some("#f8fafc")
        );
        for id in ["Moving", "Crash"] {
            let style = diagram
                .nodes
                .iter()
                .find(|node| node.id == id)
                .unwrap()
                .style
                .as_ref()
                .unwrap();
            assert_eq!(style.fill.as_deref(), Some("#dcfce7"));
            assert_eq!(style.text_color.as_deref(), Some("#14532d"));
        }
        assert!(diagram.nodes.iter().any(|node| {
            node.shape == Some(DiagramShape::Ellipse)
                && node
                    .style
                    .as_ref()
                    .and_then(|style| style.stroke.as_deref())
                    == Some("#64748b")
        }));
    }

    #[test]
    fn state_parses_attached_notes() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nReady --> Running\nnote left of Ready: Waiting for work\nnote right of Running: Work is active\n",
        )
        .expect("attached state notes should parse");

        let notes: Vec<_> = diagram
            .nodes
            .iter()
            .filter(|node| node.shape == Some(DiagramShape::Note))
            .collect();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].label.text, "Waiting for work");
        assert_eq!(notes[1].label.text, "Work is active");
        let note_edges: Vec<_> = diagram
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::NoteAssociation)
            .collect();
        assert_eq!(note_edges.len(), 2);
        assert_eq!(note_edges[0].to, "Ready");
        assert_eq!(note_edges[1].from, "Running");
    }

    #[test]
    fn state_parses_multiline_and_floating_notes() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nReady --> Running\nnote right of Running\nFirst line\nSecond line\nend note\nnote \"Detached reminder\" as Reminder\n",
        )
        .expect("multiline and floating state notes should parse");

        let attached = diagram
            .nodes
            .iter()
            .find(|node| node.id.starts_with("__state_note_"))
            .unwrap();
        assert_eq!(attached.label.text, "First line\nSecond line");
        let floating = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Reminder")
            .unwrap();
        assert_eq!(floating.shape, Some(DiagramShape::Note));
        assert_eq!(floating.label.text, "Detached reminder");
        assert_eq!(
            diagram
                .edges
                .iter()
                .filter(|edge| edge.kind == EdgeKind::NoteAssociation)
                .count(),
            1
        );
    }

    #[test]
    fn state_attaches_notes_to_composite_groups_without_duplicate_nodes() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate \"Not Shooting State\" as NotShooting {\nIdle --> Configuring\n}\nnote right of NotShooting: This is a note on a composite state\n",
        )
        .expect("composite state note should parse");

        assert!(diagram.groups.iter().any(|group| group.id == "NotShooting"));
        assert!(!diagram.nodes.iter().any(|node| node.id == "NotShooting"));
        let association = diagram
            .edges
            .iter()
            .find(|edge| edge.kind == EdgeKind::NoteAssociation)
            .expect("composite note association");
        assert_eq!(association.from, "NotShooting");
        assert!(association.to.starts_with("__state_note_"));
    }

    #[test]
    fn state_preserves_accessibility_metadata() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\naccTitle: State lifecycle\naccDescr {\nReady transitions to running\nAcross two lines\n}\nReady --> Running\n",
        )
        .expect("state accessibility metadata should parse");

        assert_eq!(
            diagram.accessibility_title.as_deref(),
            Some("State lifecycle")
        );
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Ready transitions to running\nAcross two lines")
        );
    }

    #[test]
    fn state_preserves_click_links_and_tooltips() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclick Ready \"https://example.com/ready\" \"Open ready state\"\nclick Running href \"https://example.com/run\"\nReady --> Running\n",
        )
        .expect("state click links should parse");

        assert_eq!(diagram.links.len(), 2);
        assert_eq!(diagram.links[0].node_id, "Ready");
        assert_eq!(diagram.links[0].url, "https://example.com/ready");
        assert_eq!(
            diagram.links[0].tooltip.as_deref(),
            Some("Open ready state")
        );
        assert_eq!(diagram.links[1].node_id, "Running");
        assert_eq!(diagram.links[1].tooltip, None);
    }

    #[test]
    fn state_parses_nested_composite_groups() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate Outer {\nA --> B\nstate Inner {\nC --> D\n}\n}\n",
        )
        .expect("nested composite states should parse");

        assert_eq!(diagram.groups.len(), 2);
        assert_eq!(diagram.groups[0].id, "Outer");
        assert_eq!(diagram.groups[0].node_ids, vec!["A", "B"]);
        assert_eq!(diagram.groups[1].id, "Inner");
        assert_eq!(diagram.groups[1].parent_id.as_deref(), Some("Outer"));
        assert_eq!(diagram.groups[1].node_ids, vec!["C", "D"]);
    }

    #[test]
    fn state_preserves_composite_aliases_and_styles() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclassDef phase fill:#ecfccb,stroke:#3f6212,color:#365314\nstate \"Processing Queue\" as Processing {\nA --> B\n}\nclass Processing phase\nstyle Processing stroke-width:3px\n",
        )
        .expect("styled aliased composite state should parse");
        let group = &diagram.groups[0];

        assert_eq!(group.id, "Processing");
        assert_eq!(group.label.text, "Processing Queue");
        assert_eq!(
            group.style.as_ref().and_then(|style| style.fill.as_deref()),
            Some("#ecfccb")
        );
        assert_eq!(
            group.style.as_ref().and_then(|style| style.stroke_width),
            Some(3.0)
        );
        assert!(!diagram.nodes.iter().any(|node| node.id == "Processing"));
    }

    #[test]
    fn state_preserves_concurrent_region_membership() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate Active {\nOff --> On\n--\nIdle --> Busy\n}\n",
        )
        .expect("concurrent state regions should parse");
        let group = &diagram.groups[0];

        assert_eq!(group.regions, vec![vec!["Off", "On"], vec!["Idle", "Busy"]]);
    }

    #[test]
    fn state_transitions_keep_composite_group_endpoints() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate Active {\nIdle --> Busy\n}\nReady --> Active\nActive --> Done\n",
        )
        .expect("composite transition endpoints should parse");

        assert_eq!(diagram.edges[1].to, "Active");
        assert_eq!(diagram.edges[2].from, "Active");
        assert!(!diagram.nodes.iter().any(|node| node.id == "Active"));
    }

    #[test]
    fn state_preserves_modern_and_legacy_titles() {
        let modern = parse_state_diagram("stateDiagram-v2\ntitle Native lifecycle\nA --> B\n")
            .expect("modern state title");
        let legacy = parse_state_diagram("stateDiagram-v2\ntitle: Legacy lifecycle\nA --> B\n")
            .expect("legacy state title");

        assert_eq!(modern.title.as_deref(), Some("Native lifecycle"));
        assert_eq!(legacy.title.as_deref(), Some("Legacy lifecycle"));
    }

    #[test]
    fn state_accumulates_repeated_description_lines() {
        let diagram =
            parse_state_diagram("stateDiagram-v2\nActive: First detail\nActive: Second detail\n")
                .expect("repeated state descriptions");

        assert_eq!(diagram.nodes[0].label.text, "First detail\nSecond detail");
    }

    #[test]
    fn state_preserves_composite_local_direction() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\ndirection TB\nstate Active {\ndirection LR\nIdle --> Busy\n}\n",
        )
        .expect("composite local direction");

        assert_eq!(diagram.direction, DiagramDirection::Tb);
        assert_eq!(diagram.groups[0].direction, Some(DiagramDirection::Lr));
    }

    #[test]
    fn state_preserves_requested_scale_width() {
        let diagram = parse_state_diagram("stateDiagram-v2\nscale 640 width\nA --> B\n")
            .expect("state scale width");

        assert_eq!(diagram.requested_width, Some(640.0));
    }

    #[test]
    fn state_preserves_hide_empty_description_directive() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nhide empty description\nstate Junction <<choice>>\n",
        )
        .expect("hide empty description directive");

        assert!(diagram.hide_empty_descriptions);
        assert!(diagram.nodes[0].label.text.is_empty());
    }

    #[test]
    fn state_decodes_entities_and_line_breaks() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nReady: Metal #9829;<br>native<br/>and<br />GPU<br\t/>shaped\nQuoted: \"One<BR \t/>Two\"\n",
        )
        .expect("state text entities and line breaks");

        assert_eq!(
            diagram.nodes[0].label.text,
            "Metal ♥\nnative\nand\nGPU\nshaped"
        );
        assert_eq!(diagram.nodes[1].label.text, "One\nTwo");
    }

    #[test]
    fn state_decodes_line_break_variants_in_multiline_notes() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nState1\nnote right of State1\nLine1<br>Line2<br/>Line3<br />Line4<br\t/>Line5\nend note\n",
        )
        .expect("state note line breaks");
        let note = diagram
            .nodes
            .iter()
            .find(|node| node.shape == Some(DiagramShape::Note))
            .expect("note node");

        assert_eq!(note.label.text, "Line1\nLine2\nLine3\nLine4\nLine5");
    }

    #[test]
    fn state_treats_single_percent_and_adjacent_words_as_bare_states() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\n% not a comment\nMoving --> Still %inline\nStill%Active\n",
        )
        .expect("single-percent state syntax should parse");
        let ids: Vec<_> = diagram.nodes.iter().map(|node| node.id.as_str()).collect();

        assert_eq!(
            ids,
            [
                "%",
                "not",
                "a",
                "comment",
                "Moving",
                "Still",
                "%inline",
                "Still%Active"
            ]
        );
        assert_eq!(diagram.edges.len(), 1);
        assert_eq!(diagram.edges[0].from, "Moving");
        assert_eq!(diagram.edges[0].to, "Still");
    }

    #[test]
    fn state_applies_inline_style_to_multiple_targets() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate Active {\nA --> B\n}\nstyle A,B,Active fill:#dcfce7,stroke:#166534\n",
        )
        .expect("multi-target state style");

        assert_eq!(
            diagram.nodes[0].style.as_ref().unwrap().fill.as_deref(),
            Some("#dcfce7")
        );
        assert_eq!(
            diagram.nodes[1].style.as_ref().unwrap().stroke.as_deref(),
            Some("#166534")
        );
        assert_eq!(
            diagram.groups[0].style.as_ref().unwrap().fill.as_deref(),
            Some("#dcfce7")
        );
    }

    #[test]
    fn state_skips_hash_comments() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\n# lifecycle comment\n#abc color-looking comment\nReady --> Running # transition comment\nRunning: Metal #9829; native\nstyle Ready fill:#dbeafe\n",
        )
        .expect("hash comments should parse");

        assert_eq!(diagram.edges.len(), 1);
        assert_eq!(diagram.nodes.len(), 2);
        let ready = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Ready")
            .unwrap();
        assert_eq!(
            ready.style.as_ref().unwrap().fill.as_deref(),
            Some("#dbeafe")
        );
        let running = diagram
            .nodes
            .iter()
            .find(|node| node.id == "Running")
            .unwrap();
        assert_eq!(running.label.text, "Metal ♥ native");
    }

    #[test]
    fn state_alias_accepts_a_trailing_description() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nstate \"Processing queue\" as Processing: Awaiting native work\n",
        )
        .expect("state alias with trailing description");

        assert_eq!(diagram.nodes.len(), 1);
        assert_eq!(diagram.nodes[0].id, "Processing");
        assert_eq!(
            diagram.nodes[0].label.text,
            "Processing queue\nAwaiting native work"
        );
    }

    #[test]
    fn state_composes_multiple_classes_in_source_order() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nclassDef base fill:#dbeafe,stroke:#1d4ed8\nclassDef emphasized fill:#dcfce7,stroke-width:4px\nclass Ready,Waiting base emphasized\nReady --> Waiting\n",
        )
        .expect("multiple state classes");

        for node in &diagram.nodes {
            let style = node.style.as_ref().unwrap();
            assert_eq!(style.fill.as_deref(), Some("#dcfce7"));
            assert_eq!(style.stroke.as_deref(), Some("#1d4ed8"));
            assert_eq!(style.stroke_width, Some(4.0));
        }
    }

    #[test]
    fn state_preserves_colons_inside_descriptions_and_transition_labels() {
        let diagram = parse_state_diagram(
            "stateDiagram-v2\nReady: Status: awaiting work\nReady --> Running: Trigger: native event\n",
        )
        .expect("colon-bearing state text");

        assert_eq!(diagram.nodes[0].label.text, "Status: awaiting work");
        assert_eq!(
            diagram.edges[0].label.as_ref().unwrap().text,
            "Trigger: native event"
        );
    }

    #[test]
    fn sequence_parses_case_insensitive_keywords() {
        let diagram = parse_any_mermaid(
            "SeQuEnCeDiAgRaM\nPaRtIcIpAnT A As Alice\nA->>B: Hello\nAcTiVaTe B\nNoTe RiGhT Of B: WRAP: Ready\nDeAcTiVaTe B\n",
        )
        .expect("mixed-case sequence syntax should parse");
        let MermaidDiagram::Sequence(diagram) = diagram else {
            panic!("expected sequence diagram");
        };

        assert_eq!(diagram.participants[0].label.text, "Alice");
        assert!(matches!(
            diagram.events[1],
            SequenceEvent::Activation { active: true, .. }
        ));
        assert!(matches!(
            diagram.events[2],
            SequenceEvent::Note {
                wrap: SequenceTextWrap::Wrap,
                ..
            }
        ));
        assert!(matches!(
            diagram.events[3],
            SequenceEvent::Activation { active: false, .. }
        ));
    }

    #[test]
    fn sequence_preprocesses_init_and_wrap_directives() {
        let diagram = parse_sequence_diagram(
            "%%{init: {'logLevel': 0}}%%\nsequenceDiagram\n%%{wrap}%%\nparticipant Alice as Primary client\nAlice->>Bob: A deliberately long request\nnote right of Bob: A deliberately long note\n",
        )
        .expect("preprocessor directives should not enter the sequence grammar");

        assert_eq!(diagram.participants[0].label_wrap, SequenceTextWrap::Wrap);
        assert!(matches!(
            diagram.events[0],
            SequenceEvent::Message {
                wrap: SequenceTextWrap::Wrap,
                ..
            }
        ));
        assert!(matches!(
            diagram.events[1],
            SequenceEvent::Note {
                wrap: SequenceTextWrap::Wrap,
                ..
            }
        ));
    }

    #[test]
    fn sequence_preprocesses_leading_yaml_front_matter() {
        let diagram = parse_sequence_diagram(
            "\n---\ntitle: Front matter title\nconfig:\n  theme: neutral\n---\n%%{wrap}%%\nsequenceDiagram\nAlice->>Bob: Request\n",
        )
        .expect("front matter should not enter the sequence grammar");

        assert_eq!(diagram.title, None);
        assert!(matches!(
            diagram.events[0],
            SequenceEvent::Message {
                wrap: SequenceTextWrap::Wrap,
                ..
            }
        ));
    }

    #[test]
    fn sequence_rejects_unterminated_yaml_front_matter() {
        let error = parse_sequence_diagram(
            "\n---\ntitle: Missing closing delimiter\nsequenceDiagram\nAlice->>Bob: Request\n",
        )
        .expect_err("unterminated front matter must not consume the diagram");

        assert!(error
            .message
            .contains("unterminated Mermaid YAML front matter"));
        assert_eq!(error.line, 2);
    }

    #[test]
    fn sequence_rejects_unterminated_directives() {
        let error = parse_sequence_diagram(
            "%%{init: {'logLevel': 0}\nsequenceDiagram\nAlice->>Bob: Request\n",
        )
        .expect_err("unterminated directives must not be silently discarded");
        assert!(error.message.contains("unterminated Mermaid directive"));
        assert_eq!(error.line, 1);
    }

    #[test]
    fn sequence_parses_nested_control_blocks_and_branches() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nalt Authorized\nAlice->>Bob: Submit\nloop Retry\nBob-->>Alice: Pending\nend\nelse Rejected\nBob-->>Alice: Denied\nend\n",
        )
        .unwrap();
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::BlockStart { kind: SequenceBlockKind::Alt, label, .. } if label == "Authorized"
        ));
        assert!(matches!(
            &diagram.events[2],
            SequenceEvent::BlockStart { kind: SequenceBlockKind::Loop, label, .. } if label == "Retry"
        ));
        assert!(matches!(
            &diagram.events[5],
            SequenceEvent::BlockBranch { label, .. } if label == "Rejected"
        ));
        assert!(matches!(
            diagram.events.last(),
            Some(SequenceEvent::BlockEnd {
                kind: SequenceBlockKind::Alt
            })
        ));
    }

    #[test]
    fn sequence_rejects_unterminated_control_block() {
        let error = parse_sequence_diagram("sequenceDiagram\nopt Available\nA->>B: Ping\n")
            .expect_err("unterminated opt must fail");
        assert!(!error.message.is_empty());
        assert!(error.line >= 2);
    }

    #[test]
    fn sequence_parses_participant_lifecycle_events() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant A as Alice\nA->>B: Start\ncreate actor Worker as Background Worker\nB->>Worker: Run\ndestroy Worker\nWorker-->>B: Stop\n",
        )
        .unwrap();
        let worker = diagram
            .participants
            .iter()
            .find(|p| p.id == "Worker")
            .unwrap();
        assert_eq!(worker.kind, SequenceParticipantKind::Actor);
        assert_eq!(worker.label.text, "Background Worker");
        assert!(diagram.events.iter().any(|event| matches!(
            event,
            SequenceEvent::ParticipantCreated { participant } if participant == "Worker"
        )));
        assert!(diagram.events.iter().any(|event| matches!(
            event,
            SequenceEvent::ParticipantDestroyed { participant } if participant == "Worker"
        )));
        let destroy_index = diagram
            .events
            .iter()
            .position(|event| matches!(event, SequenceEvent::ParticipantDestroyed { .. }))
            .unwrap();
        assert!(matches!(
            diagram.events[destroy_index - 1],
            SequenceEvent::Message { ref from, .. } if from == "Worker"
        ));
    }

    #[test]
    fn sequence_rejects_unassociated_lifecycle_declarations() {
        let create_error = parse_sequence_diagram(
            "sequenceDiagram\ncreate participant Worker\nA->>B: Wrong target\n",
        )
        .expect_err("created participant must receive the associated message");
        assert!(create_error.message.contains("must receive"));

        let destroy_error =
            parse_sequence_diagram("sequenceDiagram\ndestroy Worker\nA->>B: Wrong participants\n")
                .expect_err("destroyed participant must join the associated message");
        assert!(destroy_error.message.contains("must be part"));
    }

    #[test]
    fn sequence_rejects_duplicate_created_participants() {
        let error = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Worker\ncreate actor Worker\nA->>Worker: Start\n",
        )
        .expect_err("create cannot reuse an existing participant ID");

        assert!(error.message.contains("duplicate sequence participant"));
    }

    #[test]
    fn sequence_rejects_activation_underflow() {
        let statement_error =
            parse_sequence_diagram("sequenceDiagram\nparticipant Worker\ndeactivate Worker\n")
                .expect_err("explicit deactivation requires an active participant");
        assert!(statement_error.message.contains("deactivate inactive"));

        let message_error =
            parse_sequence_diagram("sequenceDiagram\nA->>-B: Invalid sender deactivation\n")
                .expect_err("message deactivation requires an active sender");
        assert!(message_error.message.contains("deactivate inactive"));
    }

    #[test]
    fn sequence_parses_participant_boxes() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nbox hsl(270, 100%, 50%) Client tier\nactor User\nparticipant API as Banking API\nend\nbox Services\nparticipant DB\nend\n",
        )
        .unwrap();
        assert_eq!(diagram.participant_groups.len(), 2);
        assert_eq!(
            diagram.participant_groups[0].fill.as_deref(),
            Some("rgb(128, 0, 255)")
        );
        assert_eq!(
            diagram.participant_groups[0].label.as_deref(),
            Some("Client tier")
        );
        assert_eq!(diagram.participant_groups[1].fill, None);
        assert_eq!(
            diagram.participant_groups[1].label.as_deref(),
            Some("Services")
        );
        assert_eq!(diagram.participants[0].group_id.as_deref(), Some("box-1"));
        assert_eq!(diagram.participants[2].group_id.as_deref(), Some("box-2"));
    }

    #[test]
    fn sequence_rejects_participants_in_multiple_boxes() {
        let error = parse_sequence_diagram(
            "sequenceDiagram\nbox First\nparticipant API\nend\nbox Second\nparticipant API\nend\n",
        )
        .expect_err("a participant cannot move between boxes");

        assert!(error.message.contains("cannot belong to multiple boxes"));
    }

    #[test]
    fn sequence_preserves_participant_box_wrap_directives() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nbox hsl(180, 100%, 50%) wrap: A deliberately detailed client application tier\nparticipant API\nend\nbox nowrap: Core services\nparticipant DB\nend\n",
        )
        .unwrap();
        assert_eq!(
            diagram.participant_groups[0].label.as_deref(),
            Some("A deliberately detailed client application tier")
        );
        assert_eq!(
            diagram.participant_groups[0].label_wrap,
            SequenceTextWrap::Wrap
        );
        assert_eq!(
            diagram.participant_groups[1].label.as_deref(),
            Some("Core services")
        );
        assert_eq!(
            diagram.participant_groups[1].label_wrap,
            SequenceTextWrap::NoWrap
        );
    }

    #[test]
    fn sequence_rejects_messages_inside_participant_boxes() {
        let error = parse_sequence_diagram(
            "sequenceDiagram\nbox Services\nparticipant API\nAPI->>DB: Query\nend\n",
        )
        .expect_err("box bodies only allow participant declarations");
        assert!(!error.message.is_empty());
    }

    #[test]
    fn sequence_parses_participant_stereotypes_and_alias_precedence() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant API@{ \"type\": \"boundary\", \"alias\": \"Internal\" } as Public API\nparticipant C@{ type: control }\nparticipant E@{ type: entity }\nparticipant DB@{ type: 'database', alias: \"Ledger, \\\"primary\\\"\" }\nparticipant L@{ type: collections, alias: 'Collector''s lane' }\nparticipant Q@{ type: queue }\n",
        )
        .unwrap();
        assert_eq!(
            diagram.participants[0].kind,
            SequenceParticipantKind::Boundary
        );
        assert_eq!(diagram.participants[0].label.text, "Public API");
        assert_eq!(
            diagram.participants[1].kind,
            SequenceParticipantKind::Control
        );
        assert_eq!(
            diagram.participants[2].kind,
            SequenceParticipantKind::Entity
        );
        assert_eq!(
            diagram.participants[3].kind,
            SequenceParticipantKind::Database
        );
        assert_eq!(diagram.participants[3].label.text, "Ledger, \"primary\"");
        assert_eq!(
            diagram.participants[4].kind,
            SequenceParticipantKind::Collections
        );
        assert_eq!(diagram.participants[4].label.text, "Collector's lane");
        assert_eq!(diagram.participants[5].kind, SequenceParticipantKind::Queue);
    }

    #[test]
    fn sequence_parses_half_arrow_families() {
        let diagram = parse_sequence_diagram(
            r#"sequenceDiagram
A-|\B: filled top
B--|/A: dotted filled bottom
A-\\B: stick top
B//-A: reverse stick top
"#,
        )
        .unwrap();
        let arrows: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::Message {
                    arrowhead,
                    line_style,
                    ..
                } => Some((arrowhead, line_style)),
                _ => None,
            })
            .collect();
        assert_eq!(arrows[0].0, &SequenceArrowhead::FilledTop);
        assert_eq!(
            arrows[1],
            (&SequenceArrowhead::FilledBottom, &SequenceLineStyle::Dotted)
        );
        assert_eq!(arrows[2].0, &SequenceArrowhead::StickTop);
        assert_eq!(arrows[3].0, &SequenceArrowhead::ReverseStickTop);
    }

    #[test]
    fn sequence_parses_central_connection_endpoints() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nAlice->>()John: destination\nAlice()->>John: source\nJohn()->>()Alice: both\n",
        )
        .unwrap();
        let connections: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::Message {
                    central_connection, ..
                } => Some(central_connection),
                _ => None,
            })
            .collect();
        assert_eq!(
            connections,
            vec![
                &SequenceCentralConnection::Destination,
                &SequenceCentralConnection::Source,
                &SequenceCentralConnection::Both,
            ]
        );
    }

    #[test]
    fn sequence_central_connections_open_endpoint_activations() {
        parse_sequence_diagram(
            "sequenceDiagram\nAlice()->>Bob: source\ndeactivate Alice\nAlice->>()Bob: destination\ndeactivate Bob\nAlice()->>()Bob: both\ndeactivate Alice\ndeactivate Bob\n",
        )
        .expect("central endpoint activations should balance explicit deactivations");
    }

    #[test]
    fn sequence_rejects_activation_suffixes_on_central_connections() {
        for source in [
            "sequenceDiagram\nAlice()->>+Bob: invalid source suffix\n",
            "sequenceDiagram\nAlice->>()-Bob: invalid destination suffix\n",
            "sequenceDiagram\nAlice()->>()+Bob: invalid dual suffix\n",
        ] {
            parse_sequence_diagram(source)
                .expect_err("central connections have their own activation semantics");
        }
    }

    #[test]
    fn sequence_parses_autonumber_start_and_increment() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nautonumber 10.5 2.25\nAlice->>Bob: First\nBob->>Alice: Second\n",
        )
        .unwrap();
        assert!(diagram.auto_number);
        assert_eq!(diagram.auto_number_start, 10.5);
        assert_eq!(diagram.auto_number_step, 2.25);
        assert!(matches!(
            diagram.events.first(),
            Some(SequenceEvent::AutoNumber {
                visible: true,
                start: Some(10.5),
                step: Some(2.25),
            })
        ));
    }

    #[test]
    fn sequence_autonumber_start_defaults_increment_to_one() {
        let diagram =
            parse_sequence_diagram("sequenceDiagram\nautonumber 20\nAlice->>Bob: First\n").unwrap();

        assert!(matches!(
            diagram.events[0],
            SequenceEvent::AutoNumber {
                visible: true,
                start: Some(20.0),
                step: Some(1.0),
            }
        ));
    }

    #[test]
    fn sequence_rejects_autonumber_thousandths_and_unseparated_values() {
        let precision_error =
            parse_sequence_diagram("sequenceDiagram\nautonumber 10.001\nAlice->>Bob: First\n")
                .expect_err("thousandths must not split into start and step values");
        assert!(precision_error.message.contains("at most two"));

        let separation_error =
            parse_sequence_diagram("sequenceDiagram\nautonumber 10.1.01\nAlice->>Bob: First\n")
                .expect_err("start and step values require whitespace");
        assert!(separation_error.message.contains("whitespace"));
    }

    #[test]
    fn sequence_preserves_ordered_autonumber_toggles() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nautonumber\nA->>B: One\nautonumber off\nA->>B: Hidden\nautonumber 20 5\nA->>B: Twenty\n",
        )
        .unwrap();
        let controls: Vec<_> = diagram
            .events
            .iter()
            .filter(|event| matches!(event, SequenceEvent::AutoNumber { .. }))
            .collect();
        assert_eq!(controls.len(), 3);
        assert!(matches!(
            controls[1],
            SequenceEvent::AutoNumber { visible: false, .. }
        ));
        assert!(matches!(
            controls[2],
            SequenceEvent::AutoNumber {
                visible: true,
                start: Some(20.0),
                step: Some(5.0)
            }
        ));
    }

    #[test]
    fn sequence_parses_nested_rect_background_colors() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nrect rgba(0, 0, 255, .1)\nAlice->>Bob: Outer\nrect hsla(30, 100%, 50%, .25)\nBob->>Alice: Inner\nend\nend\n",
        )
        .unwrap();
        let fills: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::BlockStart {
                    kind: SequenceBlockKind::Rect,
                    fill,
                    ..
                } => fill.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills,
            vec!["rgba(0, 0, 255, .1)", "rgba(255, 128, 0, 0.25)"]
        );
    }

    #[test]
    fn sequence_parses_default_and_named_rect_backgrounds() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nrect\nAlice->>Bob: Default\nend\nrect green\nBob->>Alice: Named\nend\n",
        )
        .unwrap();
        let fills: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::BlockStart {
                    kind: SequenceBlockKind::Rect,
                    fill,
                    ..
                } => Some(fill.as_deref()),
                _ => None,
            })
            .collect();

        assert_eq!(fills, vec![None, Some("green")]);
    }

    #[test]
    fn sequence_parses_simple_and_json_actor_links() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Alice\nlink Alice: Health Dashboard @ https://example.com/health\nlinks Alice: {\"Wiki\": \"https://example.com/wiki\", \"Repo\": \"https://example.com/repo\"}\n",
        )
        .unwrap();
        let alice = &diagram.participants[0];
        assert_eq!(alice.links.len(), 3);
        assert!(alice.links.iter().any(
            |link| link.label == "Health Dashboard" && link.url == "https://example.com/health"
        ));
        assert!(alice.links.iter().any(|link| link.label == "Wiki"));
        assert!(alice.links.iter().any(|link| link.label == "Repo"));
    }

    #[test]
    fn sequence_parses_and_merges_actor_properties() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Alice\nproperties Alice: {\"role\": \"admin\", \"active\": true, \"limits\": {\"daily\": 5}}\nproperties Alice: {\"role\": \"owner\"}\n",
        )
        .unwrap();
        let properties = &diagram.participants[0].properties;
        assert_eq!(properties.len(), 3);
        assert!(properties
            .iter()
            .any(|property| property.name == "role" && property.value_json == "\"owner\""));
        assert!(properties
            .iter()
            .any(|property| property.name == "active" && property.value_json == "true"));
        assert!(properties.iter().any(|property| {
            property.name == "limits" && property.value_json == "{\"daily\":5}"
        }));
    }

    #[test]
    fn sequence_parses_actor_details_reference() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Alice\ndetails Alice: alice-info\n",
        )
        .unwrap();
        assert_eq!(
            diagram.participants[0].details_reference.as_deref(),
            Some("alice-info")
        );
    }

    #[test]
    fn sequence_parses_accessibility_title_and_description() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\naccTitle: Transfer flow\naccDescr: Banking interaction\nAlice->>Bob: Hello\n",
        )
        .unwrap();
        assert_eq!(
            diagram.accessibility_title.as_deref(),
            Some("Transfer flow")
        );
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Banking interaction")
        );
    }

    #[test]
    fn sequence_parses_legacy_colon_title() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\ntitle: Native transfer sequence\nAlice->>Bob: Hello\n",
        )
        .unwrap();
        assert_eq!(diagram.title.as_deref(), Some("Native transfer sequence"));
    }

    #[test]
    fn sequence_decodes_numeric_and_named_entities_in_text() {
        let diagram =
            parse_sequence_diagram("sequenceDiagram\nAlice->>Bob: I #9829; you #infin; times\n")
                .unwrap();
        assert!(matches!(
            diagram.events.first(),
            Some(SequenceEvent::Message { label, .. }) if label == "I ♥ you ∞ times"
        ));
    }

    #[test]
    fn sequence_ignores_hash_comments_around_semantic_text() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\n# participant setup\nparticipant A # declaration comment\nA->>B: Hello # message comment\n",
        )
        .unwrap();
        assert_eq!(diagram.participants.len(), 2);
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { label, .. } if label == "Hello"
        ));
    }

    #[test]
    fn sequence_preserves_punctuation_and_keywords_in_semantic_text() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nAlice->Bob: -:<>, end + @value\nnote right of Bob: -:<>, end\nloop -:<>, end\nBob-->Alice: retry->now\nend\n",
        )
        .unwrap();
        let labels: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::Message { label, .. }
                | SequenceEvent::Note { text: label, .. }
                | SequenceEvent::BlockStart { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();

        assert_eq!(
            labels,
            vec!["-:<>, end + @value", "-:<>, end", "-:<>, end", "retry->now"]
        );
    }

    #[test]
    fn sequence_converts_html_breaks_to_semantic_newlines() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nAlice->>Bob: First line<br/>Second line\nnote over Alice,Bob: Note one<br />Note two\n",
        )
        .unwrap();
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { label, .. } if label == "First line\nSecond line"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Note { text, .. } if text == "Note one\nNote two"
        ));
    }

    #[test]
    fn sequence_preserves_message_and_note_wrap_directives() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nAlice->>Bob: wrap: A deliberately long message\nnote over Alice,Bob: nowrap: A deliberately long note\n",
        )
        .unwrap();
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { label, wrap: SequenceTextWrap::Wrap, .. }
                if label == "A deliberately long message"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Note { text, wrap: SequenceTextWrap::NoWrap, .. }
                if text == "A deliberately long note"
        ));
    }

    #[test]
    fn sequence_preserves_compact_wrap_punctuation_and_empty_messages() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nAlice->>Bob:wrap: Wrapped\nnote right of Bob:nowrap: Fixed\nBob->>Alice: -:<>,;# comment\nAlice->>Bob:\n",
        )
        .unwrap();

        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { label, wrap: SequenceTextWrap::Wrap, .. }
                if label == "Wrapped"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Note { text, wrap: SequenceTextWrap::NoWrap, .. }
                if text == "Fixed"
        ));
        assert!(matches!(
            &diagram.events[2],
            SequenceEvent::Message { label, .. } if label == "-:<>,"
        ));
        assert!(matches!(
            &diagram.events[3],
            SequenceEvent::Message { label, .. } if label.is_empty()
        ));
    }

    #[test]
    fn sequence_preserves_participant_alias_wrap_directives() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant API as wrap: A deliberately detailed public application programming interface\nactor User as nowrap: Banking User\n",
        )
        .unwrap();
        assert_eq!(
            diagram.participants[0].label.text,
            "A deliberately detailed public application programming interface"
        );
        assert_eq!(diagram.participants[0].label_wrap, SequenceTextWrap::Wrap);
        assert_eq!(diagram.participants[1].label.text, "Banking User");
        assert_eq!(diagram.participants[1].label_wrap, SequenceTextWrap::NoWrap);
    }

    #[test]
    fn sequence_decodes_line_break_variants_in_participant_aliases() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant 1 as One<br>Two\nparticipant 2 as Three<br/>Four\nparticipant 3 as Five<br />Six\nparticipant 4 as Seven<br \t/>Eight\n",
        )
        .unwrap();

        let labels: Vec<_> = diagram
            .participants
            .iter()
            .map(|participant| participant.label.text.as_str())
            .collect();
        assert_eq!(
            labels,
            ["One\nTwo", "Three\nFour", "Five\nSix", "Seven\nEight"]
        );
    }

    #[test]
    fn sequence_preserves_control_block_wrap_directives() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nalt wrap: A deliberately detailed acceptance path\nA->>B: Yes\nelse nowrap: A deliberately detailed rejection path\nB-->>A: No\nend\n",
        )
        .unwrap();
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::BlockStart {
                label,
                wrap: SequenceTextWrap::Wrap,
                ..
            } if label == "A deliberately detailed acceptance path"
        ));
        assert!(matches!(
            &diagram.events[2],
            SequenceEvent::BlockBranch {
                label,
                wrap: SequenceTextWrap::NoWrap,
            } if label == "A deliberately detailed rejection path"
        ));
    }

    #[test]
    fn sequence_preserves_punctuation_and_empty_control_labels() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nalt -:<>,;# comment\nA->>B: One\nelse ,<>:-#; comment\nB-->>A: Two\nend\npar;A->>B: Three\nand # comment\nB-->>A: Four\nend\n",
        )
        .unwrap();

        let labels: Vec<_> = diagram
            .events
            .iter()
            .filter_map(|event| match event {
                SequenceEvent::BlockStart { label, .. }
                | SequenceEvent::BlockBranch { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(labels, ["-:<>,", ",<>:-", "", ""]);
    }

    #[test]
    fn sequence_preserves_multiword_actor_identifiers() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Customer Portal as Customer\nparticipant Order Service\nCustomer Portal->>Order Service: Submit\nnote over Customer Portal,Order Service: Accepted\nactivate Order Service\ndeactivate Order Service\n",
        )
        .unwrap();
        assert_eq!(diagram.participants[0].id, "Customer Portal");
        assert_eq!(diagram.participants[0].label.text, "Customer");
        assert_eq!(diagram.participants[1].id, "Order Service");
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { from, to, .. }
                if from == "Customer Portal" && to == "Order Service"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Note { participants, .. }
                if participants == &["Customer Portal", "Order Service"]
        ));
    }

    #[test]
    fn sequence_preserves_hyphenated_actor_identifiers() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Customer-Portal as Customer\nparticipant Order-Service\nCustomer-Portal->>+Order-Service: Submit\nnote over Customer-Portal,Order-Service: Accepted\nOrder-Service-->>-Customer-Portal: Done\nactivate Order-Service\ndeactivate Order-Service\n",
        )
        .unwrap();
        assert_eq!(diagram.participants[0].id, "Customer-Portal");
        assert_eq!(diagram.participants[1].id, "Order-Service");
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { from, to, .. }
                if from == "Customer-Portal" && to == "Order-Service"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Note { participants, .. }
                if participants == &["Customer-Portal", "Order-Service"]
        ));
        assert!(matches!(
            &diagram.events[2],
            SequenceEvent::Message { from, to, deactivate: true, .. }
                if from == "Order-Service" && to == "Customer-Portal"
        ));
    }

    #[test]
    fn sequence_preserves_equals_sign_participant_identifiers() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\nparticipant Alice=Wonderland\nparticipant Bob\nAlice=Wonderland->Bob:Hello Bob, how are - you?\nBob-->Alice=Wonderland:I am good thanks!\n",
        )
        .unwrap();
        assert_eq!(diagram.participants[0].id, "Alice=Wonderland");
        assert_eq!(diagram.participants[0].label.text, "Alice=Wonderland");
        assert!(matches!(
            &diagram.events[0],
            SequenceEvent::Message { from, to, .. }
                if from == "Alice=Wonderland" && to == "Bob"
        ));
        assert!(matches!(
            &diagram.events[1],
            SequenceEvent::Message { from, to, .. }
                if from == "Bob" && to == "Alice=Wonderland"
        ));
    }

    #[test]
    fn sequence_parses_multiline_accessibility_description() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram\naccDescr {\n  Transfers funds\n  between accounts\n}\nAlice->>Bob: Hello\n",
        )
        .unwrap();
        assert_eq!(
            diagram.accessibility_description.as_deref(),
            Some("Transfers funds\n  between accounts")
        );
    }

    #[test]
    fn sequence_parses_semicolon_terminated_statements_and_blocks() {
        let diagram = parse_sequence_diagram(
            "sequenceDiagram;participant Alice;participant Bob;loop Retry;Alice->>Bob: Ping;end;",
        )
        .unwrap();
        assert_eq!(diagram.participants.len(), 2);
        assert!(matches!(
            diagram.events.as_slice(),
            [
                SequenceEvent::BlockStart { .. },
                SequenceEvent::Message { label, .. },
                SequenceEvent::BlockEnd { .. }
            ] if label == "Ping"
        ));
    }

    #[test]
    fn treemap_parses_init_configuration_into_semantic_ir() {
        let diagram = parse_treemap(
            "%%{init: {\"treemap\": {\"padding\": 4, \"diagramPadding\": 12, \"showValues\": false, \"nodeWidth\": 64, \"nodeHeight\": 48, \"borderWidth\": 2, \"valueFontSize\": 10, \"labelFontSize\": 16, \"sectionStrokeColor\": \"#111111\", \"sectionStrokeWidth\": \"2px\", \"sectionFillColor\": \"#222222\", \"leafStrokeColor\": \"#333333\", \"leafStrokeWidth\": 3, \"leafFillColor\": \"#444444\", \"labelColor\": \"#555555\", \"valueColor\": \"#666666\", \"titleColor\": \"#777777\", \"titleFontSize\": \"18px\", \"valueFormat\": \"$0,0\", \"useMaxWidth\": false}, \"themeVariables\": {\"cScale0\": \"#123456\", \"cScalePeer0\": \"#654321\", \"cScaleLabel0\": \"#abcdef\"}}}%%\ntreemap\n\"Root\": 1200",
        ).unwrap();
        assert_eq!(diagram.config.padding, 4.0);
        assert_eq!(diagram.config.diagram_padding, 12.0);
        assert!(!diagram.config.show_values);
        assert_eq!((diagram.config.node_width, diagram.config.node_height), (64.0, 48.0));
        assert_eq!((diagram.config.value_font_size, diagram.config.label_font_size), (10.0, 16.0));
        assert_eq!(diagram.config.section_stroke_color.as_deref(), Some("#111111"));
        assert_eq!(diagram.config.section_stroke_width, Some(2.0));
        assert_eq!(diagram.config.section_fill_color.as_deref(), Some("#222222"));
        assert_eq!(diagram.config.leaf_stroke_color.as_deref(), Some("#333333"));
        assert_eq!(diagram.config.leaf_stroke_width, Some(3.0));
        assert_eq!(diagram.config.leaf_fill_color.as_deref(), Some("#444444"));
        assert_eq!(diagram.config.label_color.as_deref(), Some("#555555"));
        assert_eq!(diagram.config.value_color.as_deref(), Some("#666666"));
        assert_eq!(diagram.config.title_color.as_deref(), Some("#777777"));
        assert_eq!(diagram.config.title_font_size, Some(18.0));
        assert_eq!(diagram.config.value_format, "$0,0");
        assert!(!diagram.config.use_max_width);
        assert_eq!(diagram.config.theme.fills[0], "#123456");
        assert_eq!(diagram.config.theme.strokes[0], "#654321");
        assert_eq!(diagram.config.theme.labels[0], "#abcdef");
    }

    #[test]
    fn treemap_parses_yaml_configuration_and_uses_defaults_for_invalid_values() {
        let diagram = parse_treemap(
            "---\nconfig:\n  treemap:\n    padding: -1\n    nodeWidth: 72\n    showValues: false\n    valueFormat: '.2f'\nthemeVariables:\n  cScale11: '#102030'\n  cScalePeer11: '#405060'\n  cScaleLabel11: '#708090'\n---\ntreemap\n\"Root\": 5",
        ).unwrap();
        assert_eq!(diagram.config.padding, 10.0);
        assert_eq!(diagram.config.node_width, 72.0);
        assert!(!diagram.config.show_values);
        assert_eq!(diagram.config.value_format, ".2f");
        assert_eq!(diagram.config.theme.fills[11], "#102030");
        assert_eq!(diagram.config.theme.strokes[11], "#405060");
        assert_eq!(diagram.config.theme.labels[11], "#708090");
    }

    #[test]
    fn treemap_resolves_class_definitions_declared_after_nodes() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Styled node\": 5:::accent\nclassDef accent fill:#fef3c7,fill-opacity:0.7,stroke:#b45309,stroke-opacity:0.5,opacity:0.8,stroke-width:3px,stroke-dasharray:5 2,stroke-dashoffset:-1px,border-radius:9px,color:#78350f,font-size:16px,font-weight:bolder,font-style:oblique,font-family:Avenir,text-align:right,text-transform:full-width,text-decoration:underline overline line-through,text-decoration-color:#2563eb,text-decoration-style:wavy,text-decoration-thickness:3px,text-underline-offset:25%,line-height:150%",
        ).unwrap();
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.fill.as_deref(), Some("#fef3c7"));
        assert_eq!(style.node.stroke.as_deref(), Some("#b45309"));
        assert_eq!(style.node.text_color.as_deref(), Some("#78350f"));
        assert_eq!(style.node.stroke_width, Some(3.0));
        assert_eq!(style.node.stroke_dash.as_deref(), Some(&[5.0, 2.0][..]));
        assert_eq!(style.font_size, Some(diagram_ir::TreemapFontSize::Pixels(16.0)));
        assert_eq!(style.node.font_size, None);
        assert_eq!(style.node.font_weight, Some(700));
        assert_eq!(style.node.font_italic, Some(true));
        assert_eq!(style.node.font_family.as_deref(), Some("Avenir"));
        assert_eq!(style.border_radius, Some(diagram_ir::TreemapBorderRadius::Pixels(9.0)));
        assert_eq!(style.node.corner_radius, None);
        assert_eq!((style.opacity, style.fill_opacity, style.stroke_opacity), (Some(0.8), Some(0.7), Some(0.5)));
        assert_eq!(style.stroke_dash_offset, Some(-1.0));
        assert_eq!(style.text_align, Some(diagram_ir::TreemapTextAlign::End));
        assert_eq!(style.text_transform, Some(diagram_ir::TreemapTextTransform::FullWidth));
        assert_eq!(style.text_decoration, Some(diagram_ir::TreemapTextDecoration {
            underline: true, overline: true, line_through: true,
        }));
        assert_eq!(style.text_decoration_color, Some(diagram_ir::TreemapTextDecorationColor::Color("#2563eb".into())));
        assert_eq!(style.text_decoration_style, Some(diagram_ir::TreemapTextDecorationStyle::Wavy));
        assert_eq!(style.text_decoration_thickness, Some(diagram_ir::TreemapTextDecorationThickness::Pixels(3.0)));
        assert_eq!(style.text_underline_offset, Some(diagram_ir::TreemapTextUnderlineOffset::Factor(0.25)));
        assert_eq!(style.line_height, Some(diagram_ir::TreemapLineHeight::Factor(1.5)));
    }

    #[test]
    fn treemap_parses_justified_text_alignment() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-align:justify",
        ).expect("justified text alignment must parse");
        assert_eq!(
            diagram.nodes[1].style.as_ref().and_then(|style| style.text_align),
            Some(diagram_ir::TreemapTextAlign::Justify),
        );
    }

    #[test]
    fn treemap_parses_full_size_kana_text_transform() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-transform:full-size-kana",
        ).expect("full-size-kana text transform must parse");
        assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_transform),
            Some(diagram_ir::TreemapTextTransform::FullSizeKana));
    }

    #[test]
    fn treemap_rejects_unsupported_text_decoration() {
        let error = parse_treemap(
            "treemap\n\"Root\"\n  \"Styled node\": 5:::accent\nclassDef accent text-decoration:blink",
        ).expect_err("unsupported text decoration must fail");
        assert!(error.message.contains("unsupported treemap text-decoration"));
    }

    #[test]
    fn treemap_parses_text_decoration_shorthand() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:underline overline wavy #2563eb 12.5%",
        ).expect("text decoration shorthand must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.text_decoration, Some(diagram_ir::TreemapTextDecoration {
            underline: true, overline: true, line_through: false,
        }));
        assert_eq!(style.text_decoration_style, Some(diagram_ir::TreemapTextDecorationStyle::Wavy));
        assert_eq!(style.text_decoration_color, Some(diagram_ir::TreemapTextDecorationColor::Color("#2563eb".into())));
        assert_eq!(style.text_decoration_thickness, Some(diagram_ir::TreemapTextDecorationThickness::Factor(0.125)));

        let none = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:none",
        ).expect("none shorthand must parse");
        assert_eq!(none.nodes[1].style.as_ref().and_then(|style| style.text_decoration),
            Some(diagram_ir::TreemapTextDecoration::default()));
    }

    #[test]
    fn treemap_parses_text_decoration_line_longhand() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration-line:underline line-through",
        ).expect("text decoration line longhand must parse");
        assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_decoration),
            Some(diagram_ir::TreemapTextDecoration {
                underline: true, overline: false, line_through: true,
            }));
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration-line:none underline",
        ).is_err());
    }

    #[test]
    fn treemap_preserves_current_decoration_color_semantics() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:underline,text-decoration-color:currentColor",
        ).expect("currentColor must parse");
        assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_decoration_color.clone()),
            Some(diagram_ir::TreemapTextDecorationColor::CurrentColor));
    }

    #[test]
    fn treemap_rejects_invalid_text_decoration_thickness() {
        for value in ["0", "0px", "0%", "0em", "thick"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration-thickness:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_text_decoration_thickness_forms() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextDecorationThickness::Auto),
            ("from-font", diagram_ir::TreemapTextDecorationThickness::FromFont),
            ("2.5px", diagram_ir::TreemapTextDecorationThickness::Pixels(2.5)),
            ("12.5%", diagram_ir::TreemapTextDecorationThickness::Factor(0.125)),
            ("0.2em", diagram_ir::TreemapTextDecorationThickness::Factor(0.2)),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:underline,text-decoration-thickness:{value}");
            let diagram = parse_treemap(&source).expect("supported decoration thickness must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_decoration_thickness), Some(expected));
        }
    }

    #[test]
    fn treemap_parses_text_underline_offset_forms() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextUnderlineOffset::Auto),
            ("3.5px", diagram_ir::TreemapTextUnderlineOffset::Pixels(3.5)),
            ("-25%", diagram_ir::TreemapTextUnderlineOffset::Factor(-0.25)),
            ("0.4em", diagram_ir::TreemapTextUnderlineOffset::Factor(0.4)),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:underline,text-underline-offset:{value}");
            let diagram = parse_treemap(&source).expect("supported underline offset must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_underline_offset), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-underline-offset:2rem",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_underline_positions() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextUnderlinePosition::Auto),
            ("from-font", diagram_ir::TreemapTextUnderlinePosition::FromFont),
            ("under", diagram_ir::TreemapTextUnderlinePosition::Under),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-decoration:underline,text-underline-position:{value}");
            let diagram = parse_treemap(&source).expect("supported underline position must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_underline_position), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-underline-position:left",
        ).is_err());
    }

    #[test]
    fn treemap_parses_line_height_forms_and_rejects_non_positive_values() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapLineHeight::Factor(1.2)),
            ("1.5", diagram_ir::TreemapLineHeight::Factor(1.5)),
            ("150%", diagram_ir::TreemapLineHeight::Factor(1.5)),
            ("24px", diagram_ir::TreemapLineHeight::Pixels(24.0)),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent line-height:{value}");
            let diagram = parse_treemap(&source).expect("supported line height must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.line_height), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent line-height:0",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_indent_lengths_and_percentages() {
        for (value, expected, hanging, each_line) in [
            ("0", diagram_ir::TreemapTextIndent::Pixels(0.0), false, false),
            ("hanging 18px", diagram_ir::TreemapTextIndent::Pixels(18.0), true, false),
            ("-10% each-line", diagram_ir::TreemapTextIndent::Factor(-0.1), false, true),
            ("each-line 5% hanging", diagram_ir::TreemapTextIndent::Factor(0.05), true, true),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-indent:{value}");
            let diagram = parse_treemap(&source).expect("supported text indent must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_indent), Some(expected));
            assert_eq!(diagram.nodes[1].style.as_ref().is_some_and(|style| style.text_indent_hanging), hanging);
            assert_eq!(diagram.nodes[1].style.as_ref().is_some_and(|style| style.text_indent_each_line), each_line);
        }
        for value in ["2", "1em", "auto", "10px hanging hanging", "each-line"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-indent:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_white_space_modes() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapWhiteSpace::Normal),
            ("nowrap", diagram_ir::TreemapWhiteSpace::NoWrap),
            ("pre", diagram_ir::TreemapWhiteSpace::Pre),
            ("pre-wrap", diagram_ir::TreemapWhiteSpace::PreWrap),
            ("pre-line", diagram_ir::TreemapWhiteSpace::PreLine),
            ("break-spaces", diagram_ir::TreemapWhiteSpace::BreakSpaces),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent white-space:{value}");
            let diagram = parse_treemap(&source).expect("supported white-space mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.white_space), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent white-space:collapse",
        ).is_err());
    }

    #[test]
    fn treemap_parses_white_space_collapse_modes() {
        for (value, expected) in [
            ("collapse", diagram_ir::TreemapWhiteSpace::Normal),
            ("preserve", diagram_ir::TreemapWhiteSpace::PreWrap),
            ("preserve-breaks", diagram_ir::TreemapWhiteSpace::PreLine),
            ("preserve-spaces", diagram_ir::TreemapWhiteSpace::PreserveSpaces),
            ("break-spaces", diagram_ir::TreemapWhiteSpace::BreakSpaces),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent white-space-collapse:{value}");
            let diagram = parse_treemap(&source).expect("supported whitespace collapsing must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.white_space), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent white-space-collapse:discard",
        ).is_err());
    }

    #[test]
    fn treemap_parses_letter_spacing_lengths() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapLetterSpacing::Normal),
            ("2.5px", diagram_ir::TreemapLetterSpacing::Pixels(2.5)),
            ("-0.1em", diagram_ir::TreemapLetterSpacing::Factor(-0.1)),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent letter-spacing:{value}");
            let diagram = parse_treemap(&source).expect("supported letter spacing must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.letter_spacing), Some(expected));
        }
        for value in ["2", "10%", "0.25rem", "wide"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent letter-spacing:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_word_spacing_lengths() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapWordSpacing::Normal),
            ("4px", diagram_ir::TreemapWordSpacing::Pixels(4.0)),
            ("-0.25em", diagram_ir::TreemapWordSpacing::Factor(-0.25)),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-spacing:{value}");
            let diagram = parse_treemap(&source).expect("supported word spacing must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.word_spacing), Some(expected));
        }
        for value in ["4", "1rem", "calc(1px)"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-spacing:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_last_line_alignment() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextAlignLast::Auto),
            ("left", diagram_ir::TreemapTextAlignLast::Start),
            ("start", diagram_ir::TreemapTextAlignLast::Start),
            ("center", diagram_ir::TreemapTextAlignLast::Center),
            ("right", diagram_ir::TreemapTextAlignLast::End),
            ("end", diagram_ir::TreemapTextAlignLast::End),
            ("justify", diagram_ir::TreemapTextAlignLast::Justify),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-align-last:{value}");
            let diagram = parse_treemap(&source).expect("supported last-line alignment must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_align_last), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-align-last:match-parent",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_justify_modes() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextJustify::Auto),
            ("none", diagram_ir::TreemapTextJustify::None),
            ("inter-word", diagram_ir::TreemapTextJustify::InterWord),
            ("inter-character", diagram_ir::TreemapTextJustify::InterCharacter),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-justify:{value}");
            let diagram = parse_treemap(&source).expect("supported text justification must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_justify), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-justify:distribute",
        ).is_err());
    }

    #[test]
    fn treemap_parses_overflow_wrap_modes() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapOverflowWrap::Normal),
            ("break-word", diagram_ir::TreemapOverflowWrap::BreakWord),
            ("anywhere", diagram_ir::TreemapOverflowWrap::Anywhere),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent overflow-wrap:{value}");
            let diagram = parse_treemap(&source).expect("supported overflow wrapping must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.overflow_wrap), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent overflow-wrap:pretty",
        ).is_err());
    }

    #[test]
    fn treemap_parses_word_wrap_alias() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapOverflowWrap::Normal),
            ("break-word", diagram_ir::TreemapOverflowWrap::BreakWord),
            ("anywhere", diagram_ir::TreemapOverflowWrap::Anywhere),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-wrap:{value}");
            let diagram = parse_treemap(&source).expect("supported word-wrap alias must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.overflow_wrap), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-wrap:pretty",
        ).is_err());
    }

    #[test]
    fn treemap_parses_word_break_modes() {
        for (value, expected) in [
            ("normal", diagram_ir::TreemapWordBreak::Normal),
            ("break-all", diagram_ir::TreemapWordBreak::BreakAll),
            ("keep-all", diagram_ir::TreemapWordBreak::KeepAll),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-break:{value}");
            let diagram = parse_treemap(&source).expect("supported word-break mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.word_break), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent word-break:auto-phrase",
        ).is_err());
    }

    #[test]
    fn treemap_parses_line_break_modes() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapLineBreak::Auto),
            ("loose", diagram_ir::TreemapLineBreak::Loose),
            ("normal", diagram_ir::TreemapLineBreak::Normal),
            ("strict", diagram_ir::TreemapLineBreak::Strict),
            ("anywhere", diagram_ir::TreemapLineBreak::Anywhere),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent line-break:{value}");
            let diagram = parse_treemap(&source).expect("supported line-break mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.line_break), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent line-break:initial",
        ).is_err());
    }

    #[test]
    fn treemap_parses_manual_hyphenation_modes() {
        for (value, expected) in [
            ("none", diagram_ir::TreemapHyphens::None),
            ("manual", diagram_ir::TreemapHyphens::Manual),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent hyphens:{value}");
            let diagram = parse_treemap(&source).expect("supported hyphenation mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.hyphens), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent hyphens:auto",
        ).is_err());
    }

    #[test]
    fn treemap_parses_hyphenate_characters() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapHyphenateCharacter::Auto),
            ("\"‐\"", diagram_ir::TreemapHyphenateCharacter::Character("‐".into())),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent hyphenate-character:{value}");
            let diagram = parse_treemap(&source).expect("supported hyphenate character must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.hyphenate_character.clone()), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent hyphenate-character:\"\"",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_overflow_modes() {
        for (value, expected) in [
            ("clip", diagram_ir::TreemapTextOverflow::Clip),
            ("ellipsis", diagram_ir::TreemapTextOverflow::Ellipsis),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-overflow:{value}");
            let diagram = parse_treemap(&source).expect("supported text-overflow mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_overflow), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-overflow:fade",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_wrap_modes() {
        for (value, expected) in [
            ("wrap", diagram_ir::TreemapTextWrapMode::Wrap),
            ("nowrap", diagram_ir::TreemapTextWrapMode::NoWrap),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap-mode:{value}");
            let diagram = parse_treemap(&source).expect("supported text-wrap mode must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_wrap_mode), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap-mode:balance",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_wrap_styles() {
        for (value, expected) in [
            ("auto", diagram_ir::TreemapTextWrapStyle::Auto),
            ("balance", diagram_ir::TreemapTextWrapStyle::Balance),
            ("pretty", diagram_ir::TreemapTextWrapStyle::Pretty),
            ("stable", diagram_ir::TreemapTextWrapStyle::Stable),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap-style:{value}");
            let diagram = parse_treemap(&source).expect("supported text-wrap style must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_wrap_style), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap-style:avoid-orphans",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_wrap_shorthand() {
        for (value, expected_mode, expected_style) in [
            ("wrap", diagram_ir::TreemapTextWrapMode::Wrap, diagram_ir::TreemapTextWrapStyle::Auto),
            ("nowrap", diagram_ir::TreemapTextWrapMode::NoWrap, diagram_ir::TreemapTextWrapStyle::Auto),
            ("balance", diagram_ir::TreemapTextWrapMode::Wrap, diagram_ir::TreemapTextWrapStyle::Balance),
            ("pretty", diagram_ir::TreemapTextWrapMode::Wrap, diagram_ir::TreemapTextWrapStyle::Pretty),
            ("stable", diagram_ir::TreemapTextWrapMode::Wrap, diagram_ir::TreemapTextWrapStyle::Stable),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap:{value}");
            let diagram = parse_treemap(&source).expect("supported text-wrap shorthand must parse");
            let style = diagram.nodes[1].style.as_ref().expect("class style must resolve");
            assert_eq!(style.text_wrap_mode, Some(expected_mode));
            assert_eq!(style.text_wrap_style, Some(expected_style));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-wrap:avoid-orphans",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_directions() {
        for (value, expected) in [
            ("ltr", diagram_ir::TreemapTextDirection::LeftToRight),
            ("rtl", diagram_ir::TreemapTextDirection::RightToLeft),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent direction:{value}");
            let diagram = parse_treemap(&source).expect("supported text direction must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.direction), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent direction:auto",
        ).is_err());
    }

    #[test]
    fn treemap_parses_font_stretch_keywords() {
        for (value, expected) in [
            ("ultra-condensed", diagram_ir::TreemapFontStretch::UltraCondensed),
            ("extra-condensed", diagram_ir::TreemapFontStretch::ExtraCondensed),
            ("condensed", diagram_ir::TreemapFontStretch::Condensed),
            ("semi-condensed", diagram_ir::TreemapFontStretch::SemiCondensed),
            ("normal", diagram_ir::TreemapFontStretch::Normal),
            ("semi-expanded", diagram_ir::TreemapFontStretch::SemiExpanded),
            ("expanded", diagram_ir::TreemapFontStretch::Expanded),
            ("extra-expanded", diagram_ir::TreemapFontStretch::ExtraExpanded),
            ("ultra-expanded", diagram_ir::TreemapFontStretch::UltraExpanded),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-stretch:{value}");
            let diagram = parse_treemap(&source).expect("font stretch keyword must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.font_stretch), Some(expected));
        }
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-stretch:wide",
        ).is_err());
        let percentage = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-stretch:80%",
        ).expect("positive percentage font stretch must parse");
        assert_eq!(percentage.nodes[1].style.as_ref().and_then(|style| style.font_stretch),
            Some(diagram_ir::TreemapFontStretch::Percentage(80.0)));
        assert!(parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-stretch:0%",
        ).is_err());
    }

    #[test]
    fn treemap_parses_text_shadow_layers() {
        for (value, expected) in [
            ("none", diagram_ir::TreemapTextShadow::None),
            ("#334155 2px -3px", diagram_ir::TreemapTextShadow::Shadows(vec![
                diagram_ir::TreemapTextShadowLayer {
                    offset_x: 2.0, offset_y: -3.0, blur_radius: 0.0,
                    color: diagram_ir::TreemapTextShadowColor::Color("#334155".into()),
                },
            ])),
            ("1px 2px 4px, -2px 0 currentColor", diagram_ir::TreemapTextShadow::Shadows(vec![
                diagram_ir::TreemapTextShadowLayer {
                    offset_x: 1.0, offset_y: 2.0, blur_radius: 4.0,
                    color: diagram_ir::TreemapTextShadowColor::CurrentColor,
                },
                diagram_ir::TreemapTextShadowLayer {
                    offset_x: -2.0, offset_y: 0.0, blur_radius: 0.0,
                    color: diagram_ir::TreemapTextShadowColor::CurrentColor,
                },
            ])),
        ] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-shadow:{value},color:#123456");
            let diagram = parse_treemap(&source).expect("supported text shadow must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.text_shadow.clone()), Some(expected));
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.node.text_color.as_deref()), Some("#123456"));
        }
        for value in ["2px", "1px 2px -3px red", "1px 2px red blue", "none, 1px 2px red"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent text-shadow:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_bounded_integer_tab_sizes() {
        for value in [0, 4, 256] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent tab-size:{value}");
            let diagram = parse_treemap(&source).expect("supported tab size must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.tab_size), Some(value));
        }
        for value in ["-1", "2.5", "257", "4px"] {
            let source = format!("treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent tab-size:{value}");
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_resolves_relative_font_weights() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Heavy\": 1:::heavy\n  \"Light\": 1:::light\nclassDef heavy font-weight:bolder\nclassDef light font-weight:lighter",
        ).expect("relative font weights must parse");
        assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.node.font_weight), Some(700));
        assert_eq!(diagram.nodes[2].style.as_ref().and_then(|style| style.node.font_weight), Some(300));
    }

    #[test]
    fn treemap_preserves_variable_font_weights() {
        for weight in [1, 575, 1000] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-weight:{weight}"
            );
            let diagram = parse_treemap(&source).expect("CSS variable font weight must parse");
            assert_eq!(
                diagram.nodes[1].style.as_ref().and_then(|style| style.node.font_weight),
                Some(weight)
            );
        }
        for weight in ["0", "1001", "575.5", "heavy"] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-weight:{weight}"
            );
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_relative_font_sizes() {
        for (value, expected) in [
            ("18px", diagram_ir::TreemapFontSize::Pixels(18.0)),
            ("1.25rem", diagram_ir::TreemapFontSize::Pixels(20.0)),
            ("1.5em", diagram_ir::TreemapFontSize::Factor(1.5)),
            ("125%", diagram_ir::TreemapFontSize::Factor(1.25)),
        ] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-size:{value}"
            );
            let diagram = parse_treemap(&source).expect("relative font size must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.font_size), Some(expected));
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.node.font_size), None);
        }
        for value in ["0", "-1em", "0%", "giant"] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-size:{value}"
            );
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_font_size_keywords() {
        for (value, expected) in [
            ("xx-small", diagram_ir::TreemapFontSize::Pixels(9.0)),
            ("small", diagram_ir::TreemapFontSize::Pixels(13.0)),
            ("medium", diagram_ir::TreemapFontSize::Pixels(16.0)),
            ("large", diagram_ir::TreemapFontSize::Pixels(18.0)),
            ("xxx-large", diagram_ir::TreemapFontSize::Pixels(48.0)),
            ("smaller", diagram_ir::TreemapFontSize::Factor(5.0 / 6.0)),
            ("larger", diagram_ir::TreemapFontSize::Factor(1.2)),
        ] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-size:{value}"
            );
            let diagram = parse_treemap(&source).expect("font-size keyword must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.font_size), Some(expected));
        }
    }

    #[test]
    fn treemap_parses_percentage_opacity() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent opacity:80%,fill-opacity:70%,stroke-opacity:50%",
        ).expect("percentage opacity must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!((style.opacity, style.fill_opacity, style.stroke_opacity),
            (Some(0.8), Some(0.7), Some(0.5)));
        for value in ["-1%", "101%", "50px"] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent opacity:{value}"
            );
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_parses_percentage_border_radii() {
        for (value, expected) in [
            ("9px", diagram_ir::TreemapBorderRadius::Pixels(9.0)),
            ("0", diagram_ir::TreemapBorderRadius::Pixels(0.0)),
            ("25%", diagram_ir::TreemapBorderRadius::Factor(0.25)),
        ] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent border-radius:{value}"
            );
            let diagram = parse_treemap(&source).expect("border radius must parse");
            assert_eq!(diagram.nodes[1].style.as_ref().and_then(|style| style.border_radius), Some(expected));
        }
        for value in ["-1px", "-1%", "round"] {
            let source = format!(
                "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent border-radius:{value}"
            );
            assert!(parse_treemap(&source).is_err());
        }
    }

    #[test]
    fn treemap_preserves_current_color_for_node_paint() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:#123456,fill:currentColor,stroke:CURRENTCOLOR",
        ).expect("currentColor node paint must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("#123456"));
        assert_eq!(style.node.fill.as_deref(), Some("currentColor"));
        assert_eq!(style.node.stroke.as_deref(), Some("CURRENTCOLOR"));
    }

    #[test]
    fn treemap_preserves_css_alpha_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:#369c,fill:#336699cc,stroke:transparent",
        ).expect("CSS alpha colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("#369c"));
        assert_eq!(style.node.fill.as_deref(), Some("#336699cc"));
        assert_eq!(style.node.stroke.as_deref(), Some("transparent"));
    }

    #[test]
    fn treemap_preserves_css_rgb_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:rgb(20% 40% 60% / 80%),fill:rgb(51 102 153 / 80%)",
        ).expect("CSS rgb colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("rgb(20% 40% 60% / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("rgb(51 102 153 / 80%)"));
    }

    #[test]
    fn treemap_preserves_css_hsl_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:hsl(210deg 50% 40% / 80%),fill:hsl(0.5turn 60% 70% / 75%)",
        ).expect("CSS hsl colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("hsl(210deg 50% 40% / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("hsl(0.5turn 60% 70% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_hwb_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:hwb(210 20% 40% / 80%),fill:hwb(0.5turn 10% 20% / 75%)",
        ).expect("CSS hwb colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("hwb(210 20% 40% / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("hwb(0.5turn 10% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_lab_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:lab(29.2345% 39.3825 20.0664 / 80%),fill:lch(52.2345% 72.2 56.2 / 75%)",
        ).expect("CSS Lab colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("lab(29.2345% 39.3825 20.0664 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("lch(52.2345% 72.2 56.2 / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_oklab_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:oklab(40.1% 0.1143 0.045 / 80%),fill:oklch(62% 0.1442 326.31 / 75%)",
        ).expect("CSS OKLab colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("oklab(40.1% 0.1143 0.045 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("oklch(62% 0.1442 326.31 / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_srgb_profiles() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(srgb 0.2 0.4 0.6 / 80%),fill:color(srgb-linear 0.0331 0.1329 0.3185 / 75%)",
        ).expect("CSS color() sRGB profiles must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(srgb 0.2 0.4 0.6 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(srgb-linear 0.0331 0.1329 0.3185 / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_display_p3_profile() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(display-p3 0.2 0.4 0.6 / 80%),fill:color(display-p3 80% 20% 20% / 75%)",
        ).expect("CSS color() Display P3 profile must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(display-p3 0.2 0.4 0.6 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(display-p3 80% 20% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_a98_rgb_profile() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(a98-rgb 0.2 0.4 0.6 / 80%),fill:color(a98-rgb 80% 20% 20% / 75%)",
        ).expect("CSS color() A98 RGB profile must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(a98-rgb 0.2 0.4 0.6 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(a98-rgb 80% 20% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_prophoto_rgb_profile() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(prophoto-rgb 0.2 0.4 0.6 / 80%),fill:color(prophoto-rgb 80% 20% 20% / 75%)",
        ).expect("CSS color() ProPhoto RGB profile must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(prophoto-rgb 0.2 0.4 0.6 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(prophoto-rgb 80% 20% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_rec2020_profile() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(rec2020 0.2 0.4 0.6 / 80%),fill:color(rec2020 80% 20% 20% / 75%)",
        ).expect("CSS color() Rec. 2020 profile must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(rec2020 0.2 0.4 0.6 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(rec2020 80% 20% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_color_xyz_profiles() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color(xyz-d65 0.2 0.3 0.4 / 80%),fill:color(xyz-d50 40% 30% 20% / 75%)",
        ).expect("CSS color() XYZ profiles must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color(xyz-d65 0.2 0.3 0.4 / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(xyz-d50 40% 30% 20% / 75%)"));
    }

    #[test]
    fn treemap_preserves_css_missing_color_components() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:oklch(62% 0.1442 none / 80%),fill:color(display-p3 none 40% 60% / 75%),stroke:rgb(none 20% 40%)",
        ).expect("CSS missing color components must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("oklch(62% 0.1442 none / 80%)"));
        assert_eq!(style.node.fill.as_deref(), Some("color(display-p3 none 40% 60% / 75%)"));
        assert_eq!(style.node.stroke.as_deref(), Some("rgb(none 20% 40%)"));
    }

    #[test]
    fn treemap_preserves_css_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in srgb, red 20%, transparent),fill:color-mix(in srgb, rgb(255, 0, 0) 25%, blue)",
        ).expect("CSS color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in srgb, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in srgb, rgb(255, 0, 0) 25%, blue)"));
    }

    #[test]
    fn treemap_preserves_css_linear_srgb_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in srgb-linear, red 20%, transparent),fill:color-mix(in srgb-linear, black, white)",
        ).expect("CSS linear-sRGB color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in srgb-linear, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in srgb-linear, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_display_p3_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in display-p3, red 20%, transparent),fill:color-mix(in display-p3, black, white)",
        ).expect("CSS Display P3 color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in display-p3, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in display-p3, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_a98_rgb_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in a98-rgb, red 20%, transparent),fill:color-mix(in a98-rgb, black, white)",
        ).expect("CSS A98 RGB color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in a98-rgb, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in a98-rgb, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_prophoto_rgb_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in prophoto-rgb, red 20%, transparent),fill:color-mix(in prophoto-rgb, black, white)",
        ).expect("CSS ProPhoto RGB color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in prophoto-rgb, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in prophoto-rgb, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_rec2020_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in rec2020, red 20%, transparent),fill:color-mix(in rec2020, black, white)",
        ).expect("CSS Rec. 2020 color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in rec2020, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in rec2020, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_xyz_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in xyz, red 20%, transparent),fill:color-mix(in xyz-d50, black, white),stroke:color-mix(in xyz-d65, red, blue)",
        ).expect("CSS XYZ color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in xyz, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in xyz-d50, black, white)"));
        assert_eq!(style.node.stroke.as_deref(), Some("color-mix(in xyz-d65, red, blue)"));
    }

    #[test]
    fn treemap_preserves_css_hsl_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in hsl, red 20%, transparent),fill:color-mix(in hsl, black, white)",
        ).expect("CSS HSL color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in hsl, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in hsl, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_hue_interpolation_methods() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in hsl longer hue, red, blue),fill:color-mix(in oklch increasing hue, red, blue),stroke:color-mix(in lch decreasing hue, red, blue)",
        ).expect("CSS hue interpolation methods must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in hsl longer hue, red, blue)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in oklch increasing hue, red, blue)"));
        assert_eq!(style.node.stroke.as_deref(), Some("color-mix(in lch decreasing hue, red, blue)"));
    }

    #[test]
    fn treemap_preserves_css_hwb_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in hwb, red 20%, transparent),fill:color-mix(in hwb, black, white)",
        ).expect("CSS HWB color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in hwb, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in hwb, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_lab_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in lab, red 20%, transparent),fill:color-mix(in lab, black, white)",
        ).expect("CSS Lab color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in lab, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in lab, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_lch_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in lch, red 20%, transparent),fill:color-mix(in lch, black, white)",
        ).expect("CSS LCH color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in lch, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in lch, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_oklab_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in oklab, red 20%, transparent),fill:color-mix(in oklab, black, white)",
        ).expect("CSS OKLab color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in oklab, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in oklab, black, white)"));
    }

    #[test]
    fn treemap_preserves_css_oklch_color_mix() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:color-mix(in oklch, red 20%, transparent),fill:color-mix(in oklch, black, white)",
        ).expect("CSS OKLCH color-mix() must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("color-mix(in oklch, red 20%, transparent)"));
        assert_eq!(style.node.fill.as_deref(), Some("color-mix(in oklch, black, white)"));
    }

    #[test]
    fn treemap_preserves_basic_named_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:teal,fill:orange,stroke:navy",
        ).expect("basic named colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("teal"));
        assert_eq!(style.node.fill.as_deref(), Some("orange"));
        assert_eq!(style.node.stroke.as_deref(), Some("navy"));
    }

    #[test]
    fn treemap_preserves_extended_named_colors() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent color:cornflowerblue,fill:papayawhip,stroke:rebeccapurple",
        ).expect("extended named colors must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.text_color.as_deref(), Some("cornflowerblue"));
        assert_eq!(style.node.fill.as_deref(), Some("papayawhip"));
        assert_eq!(style.node.stroke.as_deref(), Some("rebeccapurple"));
    }

    #[test]
    fn treemap_preserves_none_node_paint() {
        let diagram = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::unpainted\nclassDef unpainted fill:none,stroke:NONE",
        ).expect("none node paint must parse");
        let style = diagram.nodes[1].style.as_ref().expect("resolved treemap style");
        assert_eq!(style.node.fill.as_deref(), Some("none"));
        assert_eq!(style.node.stroke.as_deref(), Some("NONE"));
    }

    #[test]
    fn treemap_rejects_unsupported_font_style() {
        let error = parse_treemap(
            "treemap\n\"Root\"\n  \"Leaf\": 1:::accent\nclassDef accent font-style:slanted",
        ).expect_err("unsupported font style must fail");
        assert!(error.message.contains("normal, italic, or oblique"));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use diagram_ir::{DiagramDirection, DiagramShape, EdgeKind};

    fn find_node<'a>(diagram: &'a GraphDiagram, id: &str) -> &'a GraphNode {
        diagram
            .nodes
            .iter()
            .find(|node| node.id == id)
            .expect("missing node")
    }

    #[test]
    fn version_exists() {
        assert_eq!(crate::VERSION, "0.172.0");
    }

    #[test]
    fn parses_minimal_flowchart() {
        let diagram = parse_to_diagram("flowchart LR\nA --> B\n").unwrap();
        assert_eq!(diagram.direction, DiagramDirection::Lr);
        assert_eq!(diagram.nodes.len(), 2);
        assert_eq!(diagram.edges.len(), 1);
        assert_eq!(diagram.edges[0].from, "A");
        assert_eq!(diagram.edges[0].to, "B");
        assert_eq!(diagram.edges[0].kind, EdgeKind::Directed);
    }

    #[test]
    fn parses_flowchart_accessibility_metadata_into_graph_ir() {
        let diagram = parse_to_diagram(
            "flowchart LR\naccTitle: CLI remote command routing\naccDescr: The root command leads to remote, then to four operations.\nA --> B\n",
        )
        .unwrap();

        assert_eq!(diagram.accessibility_title.as_deref(), Some("CLI remote command routing"));
        assert_eq!(diagram.accessibility_description.as_deref(), Some("The root command leads to remote, then to four operations."));
        assert_eq!(diagram.edges.len(), 1);
    }

    #[test]
    fn rejects_empty_flowchart_accessibility_metadata() {
        let error = parse_to_diagram("flowchart LR\naccTitle:   \nA --> B\n").unwrap_err();
        assert!(error.message.contains("requires non-empty text"));
    }

    #[test]
    fn rejects_duplicate_flowchart_accessibility_metadata() {
        let error = parse_to_diagram(
            "flowchart LR\naccTitle: first\naccTitle: second\nA --> B\n",
        )
        .unwrap_err();
        assert!(error.message.contains("accTitle may appear only once"));
    }

    #[test]
    fn parses_graph_keyword_and_undirected_edge() {
        let diagram = parse_to_diagram("graph RL\nA --- B\n").unwrap();
        assert_eq!(diagram.direction, DiagramDirection::Rl);
        assert_eq!(diagram.edges[0].kind, EdgeKind::Undirected);
    }

    #[test]
    fn parses_shapes_and_labels() {
        let diagram = parse_to_diagram(
            "flowchart TB\nA[Start] --> B{Ship?}\nB -->|yes| C((Done))\nD(Retry)\n",
        )
        .unwrap();

        assert_eq!(find_node(&diagram, "A").label.text, "Start");
        assert_eq!(find_node(&diagram, "A").shape, Some(DiagramShape::Rect));
        assert_eq!(find_node(&diagram, "B").label.text, "Ship?");
        assert_eq!(find_node(&diagram, "B").shape, Some(DiagramShape::Diamond));
        assert_eq!(find_node(&diagram, "C").shape, Some(DiagramShape::Ellipse));
        assert_eq!(
            find_node(&diagram, "D").shape,
            Some(DiagramShape::RoundedRect)
        );
        assert_eq!(
            diagram.edges[1].label.as_ref().map(|l| l.text.as_str()),
            Some("yes")
        );
    }

    #[test]
    fn edge_chains_expand() {
        let diagram = parse_to_diagram("flowchart LR\nA --> B --> C[Done]\n").unwrap();
        assert_eq!(diagram.nodes.len(), 3);
        assert_eq!(diagram.edges.len(), 2);
        assert_eq!(diagram.edges[0].from, "A");
        assert_eq!(diagram.edges[0].to, "B");
        assert_eq!(diagram.edges[1].from, "B");
        assert_eq!(diagram.edges[1].to, "C");
        assert_eq!(find_node(&diagram, "C").label.text, "Done");
    }

    #[test]
    fn comments_and_semicolons_are_supported() {
        let diagram =
            parse_to_diagram("%% header\nflowchart TD; A[Start]; A --> B[Finish]\n").unwrap();
        assert_eq!(diagram.direction, DiagramDirection::Tb);
        assert_eq!(diagram.nodes.len(), 2);
        assert_eq!(diagram.edges.len(), 1);
    }

    #[test]
    fn invalid_source_reports_location() {
        let err = parse_to_diagram("flowchart LR\nA -->\n").unwrap_err();
        assert!(err.line >= 2);
        assert!(err.col >= 1);
    }

    // -------------------------------------------------------------------
    // Recursion-depth guard (DoS hardening) -- see MAX_RULE_DEPTH's own
    // doc comment: this grammar has no self-referential production at
    // all, so there is no adversarial *nesting* shape to probe. The only
    // "chain" shape (`edge_stmt`'s own `edge_segment { edge_segment }`
    // repetition) is iterative, not recursive -- this test confirms a
    // very long edge chain still parses cleanly even with the cap
    // applied, i.e. that DEFAULT_MAX_RULE_DEPTH does not falsely reject
    // wide (as opposed to deep) input.
    // -------------------------------------------------------------------

    #[test]
    fn a_very_long_edge_chain_still_parses_cleanly() {
        let mut src = String::from("flowchart LR\nA");
        for _ in 0..5000 {
            src.push_str(" --> A");
        }
        src.push('\n');
        let diagram = parse_to_diagram(&src).expect("wide edge chain must not trip the cap");
        assert_eq!(diagram.edges.len(), 5000);
    }
}
