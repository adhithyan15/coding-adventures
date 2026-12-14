//! Grammar-driven lexers for Mermaid diagram families.

pub const VERSION: &str = "0.84.0";

use grammar_tools::token_grammar::parse_token_grammar;
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::Token;

const TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/mermaid.tokens");
const PIE_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/pie.tokens");
const SANKEY_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/sankey.tokens");
const GITGRAPH_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/gitgraph.tokens");
const ER_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/er.tokens");
const C4_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/c4.tokens");
const SEQUENCE_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/sequence.tokens");
const STATE_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/state.tokens");
const QUADRANT_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/quadrant.tokens");
const JOURNEY_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/journey.tokens");
const TIMELINE_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/timeline.tokens");
const MINDMAP_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/mindmap.tokens");
const BLOCK_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/block.tokens");
const PACKET_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/packet.tokens");
const KANBAN_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/kanban.tokens");
const ARCHITECTURE_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/architecture.tokens");
const RADAR_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/radar.tokens");
const EVENTMODELING_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/eventmodeling.tokens");
const TREEMAP_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/treemap.tokens");
const VENN_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/venn.tokens");
const ISHIKAWA_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/ishikawa.tokens");
const WARDLEY_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/wardley.tokens");
const CYNEFIN_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/cynefin.tokens");
const TREEVIEW_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/treeview.tokens");
const SWIMLANE_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/swimlane.tokens");
const RAILROAD_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/railroad.tokens");
const RAILROAD_EBNF_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-ebnf.tokens");
const RAILROAD_ABNF_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-abnf.tokens");
const RAILROAD_PEG_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/railroad-peg.tokens");
const INFO_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/info.tokens");
const ZENUML_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/zenuml.tokens");
const REQUIREMENT_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/requirement.tokens");
const XYCHART_TOKEN_GRAMMAR_SOURCE: &str =
    include_str!("../../../../grammars/mermaid/xychart.tokens");
const GANTT_TOKEN_GRAMMAR_SOURCE: &str = include_str!("../../../../grammars/mermaid/gantt.tokens");

fn create_lexer<'a>(source: &'a str, grammar_source: &str, grammar_name: &str) -> GrammarLexer<'a> {
    let grammar = parse_token_grammar(grammar_source)
        .unwrap_or_else(|e| panic!("Failed to parse {grammar_name}: {e}"));
    GrammarLexer::new(source, &grammar)
}

pub fn create_mermaid_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, TOKEN_GRAMMAR_SOURCE, "mermaid.tokens")
}

pub fn create_mermaid_pie_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, PIE_TOKEN_GRAMMAR_SOURCE, "pie.tokens")
}

pub fn create_mermaid_sankey_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, SANKEY_TOKEN_GRAMMAR_SOURCE, "sankey.tokens")
}

pub fn create_mermaid_gitgraph_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, GITGRAPH_TOKEN_GRAMMAR_SOURCE, "gitgraph.tokens")
}

pub fn create_mermaid_er_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, ER_TOKEN_GRAMMAR_SOURCE, "er.tokens")
}

pub fn create_mermaid_c4_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, C4_TOKEN_GRAMMAR_SOURCE, "c4.tokens")
}

pub fn create_mermaid_sequence_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, SEQUENCE_TOKEN_GRAMMAR_SOURCE, "sequence.tokens")
}

pub fn create_mermaid_state_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, STATE_TOKEN_GRAMMAR_SOURCE, "state.tokens")
}

pub fn create_mermaid_quadrant_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, QUADRANT_TOKEN_GRAMMAR_SOURCE, "quadrant.tokens")
}

pub fn create_mermaid_journey_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, JOURNEY_TOKEN_GRAMMAR_SOURCE, "journey.tokens")
}

pub fn create_mermaid_timeline_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, TIMELINE_TOKEN_GRAMMAR_SOURCE, "timeline.tokens")
}

pub fn create_mermaid_mindmap_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, MINDMAP_TOKEN_GRAMMAR_SOURCE, "mindmap.tokens")
}

pub fn create_mermaid_block_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, BLOCK_TOKEN_GRAMMAR_SOURCE, "block.tokens")
}

pub fn create_mermaid_packet_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, PACKET_TOKEN_GRAMMAR_SOURCE, "packet.tokens")
}

pub fn create_mermaid_kanban_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, KANBAN_TOKEN_GRAMMAR_SOURCE, "kanban.tokens")
}

pub fn create_mermaid_architecture_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, ARCHITECTURE_TOKEN_GRAMMAR_SOURCE, "architecture.tokens")
}

pub fn create_mermaid_radar_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, RADAR_TOKEN_GRAMMAR_SOURCE, "radar.tokens")
}

pub fn create_mermaid_eventmodeling_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(
        source,
        EVENTMODELING_TOKEN_GRAMMAR_SOURCE,
        "eventmodeling.tokens",
    )
}

pub fn create_mermaid_treemap_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, TREEMAP_TOKEN_GRAMMAR_SOURCE, "treemap.tokens")
}

pub fn create_mermaid_venn_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, VENN_TOKEN_GRAMMAR_SOURCE, "venn.tokens")
}
pub fn create_mermaid_ishikawa_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, ISHIKAWA_TOKEN_GRAMMAR_SOURCE, "ishikawa.tokens")
}
pub fn create_mermaid_wardley_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, WARDLEY_TOKEN_GRAMMAR_SOURCE, "wardley.tokens")
}
pub fn create_mermaid_cynefin_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, CYNEFIN_TOKEN_GRAMMAR_SOURCE, "cynefin.tokens")
}

pub fn create_mermaid_treeview_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, TREEVIEW_TOKEN_GRAMMAR_SOURCE, "treeview.tokens")
}

pub fn create_mermaid_swimlane_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, SWIMLANE_TOKEN_GRAMMAR_SOURCE, "swimlane.tokens")
}

pub fn create_mermaid_railroad_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, RAILROAD_TOKEN_GRAMMAR_SOURCE, "railroad.tokens")
}

pub fn create_mermaid_railroad_ebnf_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(
        source,
        RAILROAD_EBNF_TOKEN_GRAMMAR_SOURCE,
        "railroad-ebnf.tokens",
    )
}

pub fn create_mermaid_railroad_abnf_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(
        source,
        RAILROAD_ABNF_TOKEN_GRAMMAR_SOURCE,
        "railroad-abnf.tokens",
    )
}

pub fn create_mermaid_railroad_peg_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(
        source,
        RAILROAD_PEG_TOKEN_GRAMMAR_SOURCE,
        "railroad-peg.tokens",
    )
}

pub fn create_mermaid_info_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, INFO_TOKEN_GRAMMAR_SOURCE, "info.tokens")
}

pub fn create_mermaid_zenuml_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, ZENUML_TOKEN_GRAMMAR_SOURCE, "zenuml.tokens")
}

pub fn create_mermaid_requirement_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(
        source,
        REQUIREMENT_TOKEN_GRAMMAR_SOURCE,
        "requirement.tokens",
    )
}

pub fn create_mermaid_xychart_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, XYCHART_TOKEN_GRAMMAR_SOURCE, "xychart.tokens")
}

pub fn create_mermaid_gantt_lexer(source: &str) -> GrammarLexer<'_> {
    create_lexer(source, GANTT_TOKEN_GRAMMAR_SOURCE, "gantt.tokens")
}

pub fn tokenize_mermaid(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_lexer(source);
    lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid tokenization failed: {e}"))
}

pub fn tokenize_mermaid_pie(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_pie_lexer(source);
    lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid pie tokenization failed: {e}"))
}

pub fn tokenize_mermaid_sankey(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_sankey_lexer(source);
    lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid Sankey tokenization failed: {e}"))
}

pub fn tokenize_mermaid_gitgraph(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_gitgraph_lexer(source);
    lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid GitGraph tokenization failed: {e}"))
}

pub fn tokenize_mermaid_er(source: &str) -> Vec<Token> {
    try_tokenize_mermaid_er(source)
        .unwrap_or_else(|e| panic!("Mermaid ER tokenization failed: {e}"))
}

pub fn try_tokenize_mermaid_er(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_er_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn tokenize_mermaid_c4(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_c4_lexer(source);
    lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid C4 tokenization failed: {e}"))
}

pub fn tokenize_mermaid_sequence(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_sequence_lexer(source);
    let mut tokens = lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid sequence tokenization failed: {e}"));
    let grammar = parse_token_grammar(SEQUENCE_TOKEN_GRAMMAR_SOURCE)
        .expect("sequence.tokens was already validated while creating the lexer");
    let statement_keywords = [
        "participant",
        "actor",
        "create",
        "destroy",
        "link",
        "links",
        "properties",
        "details",
        "accTitle",
        "accDescr",
        "box",
        "activate",
        "deactivate",
        "note",
        "title",
        "autonumber",
        "loop",
        "rect",
        "opt",
        "alt",
        "else",
        "par",
        "par_over",
        "and",
        "critical",
        "option",
        "break",
        "end",
    ];
    let mut line_start = true;
    let mut context: Option<String> = None;
    for token in &mut tokens {
        let token_name = token.type_name.as_deref();
        if matches!(
            token.type_,
            lexer::token::TokenType::Newline | lexer::token::TokenType::Semicolon
        ) {
            line_start = true;
            context = None;
            continue;
        }
        if token_name == Some("HEADER") {
            line_start = false;
            continue;
        }
        let keyword = grammar
            .keywords
            .iter()
            .find(|keyword| keyword.eq_ignore_ascii_case(&token.value))
            .cloned();
        if line_start {
            if let Some(keyword) =
                keyword.filter(|value| statement_keywords.contains(&value.as_str()))
            {
                token.value.clone_from(&keyword);
                context = Some(keyword);
            }
            line_start = false;
        } else if let Some(keyword) = keyword {
            let allowed = match context.as_deref() {
                Some("create") => matches!(keyword.as_str(), "participant" | "actor"),
                Some("participant" | "actor") => keyword == "as",
                Some("note") => matches!(keyword.as_str(), "left" | "right" | "over"),
                Some("note-placement") => keyword == "of",
                Some("autonumber") => keyword == "off",
                _ => false,
            };
            if allowed {
                token.value.clone_from(&keyword);
                if keyword == "as" {
                    token.type_name = Some("AS".to_string());
                }
                context = match (context.as_deref(), keyword.as_str()) {
                    (Some("create"), "participant" | "actor") => Some(keyword),
                    (Some("note"), "left" | "right") => Some("note-placement".to_string()),
                    _ => None,
                };
            }
        }
        if token.type_name.as_deref() == Some("WRAP_DIRECTIVE") {
            token.value.make_ascii_lowercase();
        }
    }
    tokens.retain(|token| token.type_name.as_deref() != Some("HASH_COMMENT"));
    tokens
}

pub fn tokenize_mermaid_state(source: &str) -> Vec<Token> {
    let mut lexer = create_mermaid_state_lexer(source);
    let tokens = lexer
        .tokenize()
        .unwrap_or_else(|e| panic!("Mermaid state tokenization failed: {e}"));
    let mut filtered = Vec::with_capacity(tokens.len());
    let mut semantic_hash_context = false;
    let mut suppress_line = false;
    for token in tokens {
        if matches!(
            token.type_,
            lexer::token::TokenType::Newline
                | lexer::token::TokenType::Semicolon
                | lexer::token::TokenType::Eof
        ) {
            semantic_hash_context = false;
            suppress_line = false;
            filtered.push(token);
            continue;
        }
        if suppress_line {
            continue;
        }

        let token_name = token.type_name.as_deref();
        if token.type_ == lexer::token::TokenType::Colon
            || matches!(token_name, Some("ACC_TITLE" | "ACC_DESCR"))
            || token.value.eq_ignore_ascii_case("title")
        {
            semantic_hash_context = true;
        }
        match token_name {
            Some("HASH_COMMENT") => continue,
            Some("HASH_COLOR" | "ENTITY") if !semantic_hash_context => {
                suppress_line = true;
                continue;
            }
            _ => filtered.push(token),
        }
    }
    filtered
}

pub fn tokenize_mermaid_quadrant(source: &str) -> Vec<Token> {
    try_tokenize_mermaid_quadrant(source)
        .unwrap_or_else(|e| panic!("Mermaid quadrant tokenization failed: {e}"))
}

pub fn try_tokenize_mermaid_quadrant(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_quadrant_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_journey(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_journey_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_timeline(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_timeline_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_mindmap(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_mindmap_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_block(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_block_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_packet(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_packet_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_kanban(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_kanban_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_architecture(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_architecture_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_radar(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_radar_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_eventmodeling(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_eventmodeling_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_treemap(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_treemap_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_venn(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_venn_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}
pub fn try_tokenize_mermaid_ishikawa(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_ishikawa_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}
pub fn try_tokenize_mermaid_wardley(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_wardley_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}
pub fn try_tokenize_mermaid_cynefin(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_cynefin_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_treeview(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_treeview_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_swimlane(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_swimlane_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_railroad(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_railroad_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_railroad_ebnf(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_railroad_ebnf_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_railroad_abnf(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_railroad_abnf_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_railroad_peg(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_railroad_peg_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_info(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_info_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_zenuml(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_zenuml_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_xychart(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_xychart_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_gantt(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_gantt_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

pub fn try_tokenize_mermaid_requirement(source: &str) -> Result<Vec<Token>, String> {
    let mut lexer = create_mermaid_requirement_lexer(source);
    lexer.tokenize().map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_flowchart_accessibility_metadata_as_typed_lines() {
        let tokens = tokenize_mermaid(
            "flowchart LR\naccTitle: CLI remote command routing\naccDescr: Selects a remote operation\nA --> B\n",
        );
        let metadata = tokens
            .iter()
            .filter(|token| matches!(token.type_name.as_deref(), Some("ACCESSIBILITY_TITLE" | "ACCESSIBILITY_DESCRIPTION")))
            .map(|token| (token.type_name.as_deref().unwrap(), token.value.trim().to_string()))
            .collect::<Vec<_>>();
        assert_eq!(metadata, [
            ("ACCESSIBILITY_TITLE", "accTitle: CLI remote command routing".to_string()),
            ("ACCESSIBILITY_DESCRIPTION", "accDescr: Selects a remote operation".to_string()),
        ]);
    }

    #[test]
    fn tokenizes_block_statements_as_complete_lines() {
        let tokens = try_tokenize_mermaid_block(
            "block-beta\ncolumns 2\nA[Parser] B(IR)\nA --> B\n",
        )
        .unwrap();
        let lines = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("STATEMENT_LINE"))
            .map(|token| token.value.as_str())
            .collect::<Vec<_>>();
        assert_eq!(lines, ["columns 2", "A[Parser] B(IR)", "A --> B"]);
    }

    #[test]
    fn tokenizes_recursive_block_group_boundaries() {
        let tokens = try_tokenize_mermaid_block(
            "block\n  block:pipeline:2\n    block\n      endpoint\n    end\n  end\n",
        )
        .unwrap();
        let types = tokens.iter().filter_map(|token| token.type_name.as_deref()).collect::<Vec<_>>();
        assert_eq!(types.iter().filter(|token| **token == "GROUP_START").count(), 1);
        assert_eq!(types.iter().filter(|token| **token == "HEADER").count(), 2);
        assert_eq!(types.iter().filter(|token| **token == "GROUP_END").count(), 2);
        assert!(tokens.iter().any(|token| token.value.trim() == "endpoint"));
    }

    #[test]
    fn tokenizes_labeled_block_group_start_as_one_grammar_token() {
        let tokens = try_tokenize_mermaid_block(
            "block\nblock:pipeline[\"Processing Pipeline\"]:2\nA\nend\n",
        )
        .unwrap();
        let group = tokens
            .iter()
            .find(|token| token.type_name.as_deref() == Some("GROUP_START"))
            .unwrap();
        assert_eq!(group.value.trim(), "block:pipeline[\"Processing Pipeline\"]:2");
    }

    #[test]
    fn tokenizes_block_arrow_nodes_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block(
            "block\nflow<[\"Flow\"]>(up, down)\n",
        )
        .unwrap();
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("ARROW_NODE_LINE")
                && token.value.trim() == "flow<[\"Flow\"]>(up, down)"
        }));
    }

    #[test]
    fn tokenizes_block_styled_connections_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block("block\nA -.-> B\nB ==> C\n").unwrap();
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("DOTTED_CONNECTION_LINE")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("THICK_CONNECTION_LINE")));
    }

    #[test]
    fn tokenizes_block_bidirectional_connections_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block("block\nA <--> B\nB <-.-> C\nC <==> D\n").unwrap();
        assert_eq!(tokens.iter().filter(|token| {
            token.type_name.as_deref() == Some("BIDIRECTIONAL_CONNECTION_LINE")
        }).count(), 3);
    }

    #[test]
    fn tokenizes_block_circle_and_cross_connections_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block("block\nA o--x |handoff| B\nB x==o C\nC o-.-o D\nD --x A\n").unwrap();
        assert_eq!(tokens.iter().filter(|token| {
            token.type_name.as_deref() == Some("MARKED_CONNECTION_LINE")
        }).count(), 4);
    }

    #[test]
    fn tokenizes_compact_block_terminal_markers_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block(
            "block\nsource-node--otarget-one\ntarget-one==xtarget-two\ntarget-two-.-otarget-three\n",
        )
        .unwrap();
        assert_eq!(tokens.iter().filter(|token| {
            token.type_name.as_deref() == Some("COMPACT_MARKED_CONNECTION_LINE")
        }).count(), 3);
    }

    #[test]
    fn tokenizes_inline_block_node_connections_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block(
            "block\nid1[\"first\"] --> id2[\"second\"]\nstart(\"Start\")==>stop(\"Stop\")\n",
        )
        .unwrap();
        assert_eq!(
            tokens
                .iter()
                .filter(|token| {
                    token.type_name.as_deref() == Some("INLINE_NODE_CONNECTION_LINE")
                })
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_block_default_class_definition_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block(
            "block\nclassDef default fill:#e0f2fe,stroke:#0369a1,color:#0c4a6e\nA\n",
        )
        .unwrap();
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("DEFAULT_CLASSDEF_LINE")
        }));
    }

    #[test]
    fn tokenizes_quoted_labels_between_inline_block_nodes() {
        let tokens = try_tokenize_mermaid_block(
            "block\nid1[\"first\"] -- \"solid\" --> id2[\"second\"]\nid2 == \"thick\" ==> id3\nid3 -. \"dotted\" -.-> id1\n",
        )
        .unwrap();
        assert_eq!(tokens.iter().filter(|token| {
            token.type_name.as_deref() == Some("INLINE_LABELED_NODE_CONNECTION_LINE")
        }).count(), 3);
    }

    #[test]
    fn tokenizes_block_tilde_links_through_the_pinned_grammar() {
        let tokens = try_tokenize_mermaid_block(
            "block\nsource[Start] ~~~ target(Stop)\nleft ~~~~ right\n",
        )
        .unwrap();
        assert_eq!(tokens.iter().filter(|token| {
            token.type_name.as_deref() == Some("TILDE_NODE_CONNECTION_LINE")
        }).count(), 2);
    }

    #[test]
    fn tokenizes_packet_fields_as_complete_lines() {
        let tokens = try_tokenize_mermaid_packet(
            "packet-beta\n0-7: \"Header\"\n8-31: \"Payload\"\n",
        )
        .unwrap();
        let lines = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("STATEMENT_LINE"))
            .map(|token| token.value.as_str())
            .collect::<Vec<_>>();
        assert_eq!(lines, ["0-7: \"Header\"", "8-31: \"Payload\""]);
    }

    #[test]
    fn tokenizes_kanban_indentation_as_complete_lines() {
        let tokens =
            try_tokenize_mermaid_kanban("kanban\n  Todo\n    task[Write tests]\n").unwrap();
        let values = tokens.iter().map(|token| token.value.as_str()).collect::<Vec<_>>();
        assert!(values.contains(&"  Todo"));
        assert!(values.contains(&"    task[Write tests]"));
    }

    #[test]
    fn tokenizes_architecture_statements_as_complete_lines() {
        let tokens = try_tokenize_mermaid_architecture(
            "architecture-beta\nservice api(server)[API]\napi:R --> L:db\n",
        )
        .unwrap();
        let values = tokens.iter().map(|token| token.value.as_str()).collect::<Vec<_>>();
        assert!(values.contains(&"service api(server)[API]"));
        assert!(values.contains(&"api:R --> L:db"));
    }

    #[test]
    fn tokenizes_radar_axes_and_curves_as_complete_statements() {
        let tokens = try_tokenize_mermaid_radar(
            "radar-beta\naxis speed[\"Speed\"], quality\ncurve product{80, 60}, baseline{\n50,\n40\n}\nshowLegend false, ticks 4\ngraticule polygon\n",
        )
        .unwrap();
        let values = tokens.iter().map(|token| token.value.as_str()).collect::<Vec<_>>();
        assert!(values.contains(&"axis speed[\"Speed\"], quality"));
        assert!(values.contains(&"curve product{80, 60}, baseline{\n50,\n40\n}"));
        assert!(values.contains(&"showLegend false, ticks 4"));
        assert!(values.contains(&"graticule polygon"));
    }

    #[test]
    fn tokenizes_eventmodeling_frames_as_complete_statements() {
        let tokens = try_tokenize_mermaid_eventmodeling(
            "eventmodeling\nentity Sales.CartUI\nentity AddItem\ntf 01 ui CartUI\ntf 02 cmd AddItem ->> 01 [[AddItemData]]\ntf 03 evt ItemAdded `text`\"accepted\"\ndata AddItemData `json`{\n  \"quantity\": 2\n}\nnote 02 `md` {\n  Order reviewed\n}\ngwt 02\n  given evt CartCreated\n  when ui CartUI\n  then evt ItemAdded\n",
        )
        .unwrap();
        let values = tokens.iter().map(|token| token.value.as_str()).collect::<Vec<_>>();
        assert!(values.contains(&"entity Sales.CartUI"));
        assert!(values.contains(&"entity AddItem"));
        assert!(values.contains(&"tf 01 ui CartUI"));
        assert!(values.contains(&"tf 02 cmd AddItem ->> 01"));
        assert!(values.contains(&"[[AddItemData]]"));
        assert!(values.contains(&"tf 03 evt ItemAdded `text`\"accepted\""));
        assert!(values.contains(&"data AddItemData `json`{\n  \"quantity\": 2\n}"));
        assert!(values.contains(&"note 02 `md` {\n  Order reviewed\n}"));
        assert!(values.contains(&"gwt 02\n  given evt CartCreated\n  when ui CartUI\n  then evt ItemAdded"));
    }

    #[test]
    fn tokenizes_mindmap_indentation_and_shapes_as_complete_lines() {
        let tokens = try_tokenize_mermaid_mindmap(
            "mindmap\n  root((Native))\n    Parser[Grammar first]\n",
        )
        .unwrap();
        let lines = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("NODE_LINE"))
            .map(|token| token.value.as_str())
            .collect::<Vec<_>>();
        assert_eq!(lines, ["  root((Native))", "    Parser[Grammar first]"]);
    }
    use lexer::token::TokenType;

    fn custom_name(token: &Token) -> Option<&str> {
        token.type_name.as_deref()
    }

    #[test]
    fn version_exists() {
        assert_eq!(VERSION, "0.84.0");
    }

    #[test]
    fn tokenizes_railroad_ebnf_expressions() {
        let tokens = try_tokenize_mermaid_railroad_ebnf(
            "railroad-ebnf-beta\nexpression = term, (\"+\" term)*;",
        )
        .expect("railroad EBNF should tokenize");
        assert!(tokens.iter().any(|token| custom_name(token) == Some("HEADER")));
        assert!(tokens.iter().any(|token| token.type_ == TokenType::Star));
        assert!(tokens.iter().any(|token| token.type_ == TokenType::Semicolon));
    }

    #[test]
    fn tokenizes_railroad_abnf_repetitions() {
        let tokens = try_tokenize_mermaid_railroad_abnf(
            "railroad-abnf-beta\nrule = 2*4DIGIT / *\"x\";",
        )
        .expect("railroad ABNF should tokenize");
        assert!(tokens.iter().any(|token| custom_name(token) == Some("HEADER")));
        assert!(tokens.iter().any(|token| custom_name(token) == Some("REPEAT")));
        assert!(tokens.iter().any(|token| token.type_ == TokenType::Star));
    }

    #[test]
    fn tokenizes_railroad_peg_operators() {
        let tokens = try_tokenize_mermaid_railroad_peg(
            "railroad-peg-beta\nrule <- !\"x\" (item / .)+;",
        )
        .expect("railroad PEG should tokenize");
        assert!(tokens.iter().any(|token| custom_name(token) == Some("HEADER")));
        assert!(tokens.iter().any(|token| custom_name(token) == Some("ASSIGN")));
        assert!(tokens.iter().any(|token| custom_name(token) == Some("NOT")));
        assert!(tokens.iter().any(|token| token.type_ == TokenType::Dot));
    }

    #[test]
    fn tokenizes_xychart_statements_case_insensitively() {
        let tokens = try_tokenize_mermaid_xychart(
            "XYCHART horizontal\nX-AXIS \"Quarter\" [Q1, Q2]\nLINE Forecast [1, 2]\n",
        )
        .unwrap();
        let names: Vec<_> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        for expected in [
            "HEADER",
            "ORIENTATION",
            "X_AXIS_STATEMENT",
            "LINE_STATEMENT",
        ] {
            assert!(names.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_gantt_core_statements_case_insensitively() {
        let tokens = try_tokenize_mermaid_gantt(
            "GANTT\nTITLE Project\naccTitle: Timeline\nSECTION Build\nTask :done, t1, 2026-01-01, 2d\nCLICK t1 href \"https://example.com\" call inspect(t1)\n",
        )
        .unwrap();
        let names: Vec<_> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        assert!(names.contains(&"HEADER"));
        assert!(names.contains(&"TITLE_STATEMENT"));
        assert!(names.contains(&"ACC_TITLE_STATEMENT"));
        assert!(names.contains(&"SECTION_STATEMENT"));
        assert!(names.contains(&"TASK_STATEMENT"));
        assert!(names.contains(&"CLICK_STATEMENT"));
    }

    #[test]
    fn tokenizes_gantt_calendar_and_axis_controls() {
        let tokens = try_tokenize_mermaid_gantt(
            "gantt\naxisFormat %m/%d\ntickInterval 1week\nexcludes weekends, 2026-01-01\nincludes 2026-01-03\ninclusiveEndDates\ntopAxis\ntodayMarker off\nweekday monday\nweekend friday\n",
        ).unwrap();
        let names = tokens.iter().filter_map(|token| token.type_name.as_deref()).collect::<Vec<_>>();
        for expected in [
            "AXIS_FORMAT_STATEMENT", "TICK_INTERVAL_STATEMENT", "EXCLUDES_STATEMENT",
            "INCLUDES_STATEMENT", "INCLUSIVE_END_DATES", "TOP_AXIS",
            "TODAY_MARKER_STATEMENT", "WEEKDAY_STATEMENT", "WEEKEND_STATEMENT",
        ] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
    }

    #[test]
    fn tokenizes_gantt_today_marker_hex_colors() {
        let tokens = try_tokenize_mermaid_gantt(
            "gantt\ntodayMarker stroke-width:5px,stroke:#00f,opacity:0.5\n",
        ).unwrap();
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("TODAY_MARKER_STATEMENT")
                && token.value.ends_with("stroke:#00f,opacity:0.5")
        }));
    }

    #[test]
    fn journey_tokenizes_sections_and_scored_tasks() {
        let tokens = try_tokenize_mermaid_journey(
            "JoUrNeY\naccTitle: Checkout\naccDescr {\nNative journey\n}\ntitle Checkout\nsection Payment<br/>Flow\nPay: 2: Alice, Bob",
        )
        .expect("journey tokenization");
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("HEADER")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("SECTION_STATEMENT")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("TASK_STATEMENT")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("ACC_TITLE_STATEMENT")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("ACC_DESCR_BLOCK")));
    }

    #[test]
    fn journey_rejects_scores_outside_the_documented_range() {
        for score in ["0", "6", "15"] {
            let source = format!("journey\nsection Work\nTask: {score}: Me");
            assert!(
                try_tokenize_mermaid_journey(&source).is_err(),
                "score {score}"
            );
        }
    }

    #[test]
    fn quadrant_tokenizes_native_statements() {
        let tokens = tokenize_mermaid_quadrant(
            "quadrantChart\ntitle Native portfolio\nx-axis Low --> High\nquadrant-1 Invest\nMetal: [0.75, 0.8]\n",
        );
        let names: Vec<_> = tokens.iter().filter_map(custom_name).collect();
        assert!(names.contains(&"HEADER"));
        assert!(names.contains(&"TITLE_STATEMENT"));
        assert!(names.contains(&"AXIS_STATEMENT"));
        assert!(names.contains(&"QUADRANT_STATEMENT"));
        assert!(names.contains(&"POINT_STATEMENT"));
    }

    #[test]
    fn quadrant_tokenizes_point_classes_and_styles() {
        let tokens = tokenize_mermaid_quadrant(
            "quadrantChart\nclassDef native color: #ff0000, radius: 10\nMetal:::native: [0.75, 0.8] stroke-width: 3px\n",
        );
        let names: Vec<_> = tokens.iter().filter_map(custom_name).collect();
        assert!(names.contains(&"CLASSDEF_STATEMENT"));
        assert!(names.contains(&"POINT_STATEMENT"));
    }

    #[test]
    fn quadrant_tokenizes_accessibility_metadata() {
        let tokens = tokenize_mermaid_quadrant(
            "quadrantChart\naccTitle: Portfolio matrix\naccDescr {\nNative renderer priorities\nacross backends\n}\n",
        );
        let names: Vec<_> = tokens.iter().filter_map(custom_name).collect();
        assert!(names.contains(&"ACC_TITLE_STATEMENT"));
        assert!(names.contains(&"ACC_DESCR_BLOCK"));
    }

    #[test]
    fn quadrant_tokenizes_keywords_case_insensitively() {
        let tokens = tokenize_mermaid_quadrant(
            "QuAdRaNtChArT\nTiTlE Native portfolio\nX-AxIs Low ---> High\nQuAdRaNt-1 Invest\nClAsSdEf native radius: 10\n",
        );
        let names: Vec<_> = tokens.iter().filter_map(custom_name).collect();
        for expected in [
            "HEADER",
            "TITLE_STATEMENT",
            "AXIS_STATEMENT",
            "QUADRANT_STATEMENT",
            "CLASSDEF_STATEMENT",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
        }
    }

    #[test]
    fn quadrant_skips_leading_and_inline_comments() {
        let tokens = tokenize_mermaid_quadrant(
            "%% chart comment\nquadrantChart\nx-axis Low --> High %% axis comment\nMetal: [0.75, 0.8] %% point comment\n",
        );
        assert!(!tokens.iter().any(|token| token.value.contains("comment")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("AXIS_STATEMENT")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("POINT_STATEMENT")));
    }

    #[test]
    fn tokenizes_state_transitions_and_aliases() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\ndirection LR\nstate \"Still waiting\" as Still\n[*] --> Still\nStill --> [*]: done\n",
        );
        let names: Vec<_> = tokens.iter().filter_map(custom_name).collect();
        assert!(names.contains(&"HEADER"));
        assert_eq!(names.iter().filter(|name| **name == "ARROW").count(), 2);
        assert_eq!(
            names.iter().filter(|name| **name == "EDGE_STATE").count(),
            2
        );
        assert!(tokens
            .iter()
            .any(|token| token.value == "Still waiting" || token.value == "\"Still waiting\""));
    }

    #[test]
    fn tokenizes_state_choice_markers() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nstate First <<choice>>\nstate Second [[choice]]\n",
        );
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("CHOICE"))
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_state_fork_and_join_markers() {
        let tokens =
            tokenize_mermaid_state("stateDiagram-v2\nstate Fork <<fork>>\nstate Join [[join]]\n");
        let markers: Vec<_> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("FORK_JOIN"))
            .map(|token| token.value.as_str())
            .collect();
        assert_eq!(markers, vec!["<<fork>>", "[[join]]"]);
    }

    #[test]
    fn tokenizes_state_inline_styles() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nstyle Ready fill:#fee2e2,stroke:#991b1b,color:#111827\n",
        );
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("HASH_COLOR"))
                .count(),
            3
        );
        assert_eq!(tokens.iter().filter(|token| token.value == ",").count(), 2);
    }

    #[test]
    fn tokenizes_state_class_styles() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nclassDef warning fill:#fef3c7,stroke:#92400e\nclass Ready,Waiting warning\n",
        );
        assert!(tokens.iter().any(|token| token.value == "classDef"));
        assert!(tokens.iter().any(|token| token.value == "class"));
        assert_eq!(tokens.iter().filter(|token| token.value == ",").count(), 2);
    }

    #[test]
    fn tokenizes_state_inline_class_shorthand() {
        let tokens = tokenize_mermaid_state("stateDiagram-v2\nStill:::quiet --> Moving:::active\n");
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("STYLE_SEPARATOR"))
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_state_attached_notes() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nnote left of Ready: Waiting for work\nnote right of Running: Active\n",
        );
        assert_eq!(
            tokens.iter().filter(|token| token.value == "note").count(),
            2
        );
        assert_eq!(tokens.iter().filter(|token| token.value == "of").count(), 2);
        assert_eq!(tokens.iter().filter(|token| token.value == ":").count(), 2);
    }

    #[test]
    fn tokenizes_state_multiline_and_floating_notes() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nnote left of Ready\nFirst line\nSecond line\nend note\nnote \"Floating\" as N1\n",
        );
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("END_NOTE"))
                .count(),
            1
        );
        assert!(tokens
            .iter()
            .any(|token| token.type_ == TokenType::String && token.value == "Floating"));
    }

    #[test]
    fn tokenizes_state_line_break_variants_as_single_tokens() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nReady: One<br>Two<br/>Three<br />Four<br\t/>Five\n",
        );
        let breaks: Vec<_> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("LINE_BREAK"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(breaks, ["<br>", "<br/>", "<br />", "<br\t/>"]);
    }

    #[test]
    fn tokenizes_internal_percent_state_identifiers_without_splitting() {
        let tokens =
            tokenize_mermaid_state("stateDiagram-v2\nMoving --> Still%Active\n% standalone\n");
        let values: Vec<_> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert!(values.contains(&"Still%Active"));
        assert!(values.contains(&"%"));
    }

    #[test]
    fn tokenizes_state_accessibility_metadata() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\naccTitle: State lifecycle\naccDescr: Ready to running\naccDescr {\nMultiline description\n}\n",
        );
        for name in ["ACC_TITLE", "ACC_DESCR", "ACC_DESCR_START"] {
            assert!(
                tokens
                    .iter()
                    .any(|token| token.type_name.as_deref() == Some(name)),
                "missing {name} token"
            );
        }
        assert!(tokens.iter().any(|token| token.value == "}"));
    }

    #[test]
    fn tokenizes_state_click_links() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nclick Ready \"https://example.com\" \"Open ready state\"\nclick Running href \"https://example.com/run\"\n",
        );
        assert_eq!(
            tokens.iter().filter(|token| token.value == "click").count(),
            2
        );
        assert!(tokens.iter().any(|token| token.value == "href"));
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_ == TokenType::String)
                .count(),
            3
        );
    }

    #[test]
    fn tokenizes_state_composite_braces() {
        let tokens =
            tokenize_mermaid_state("stateDiagram-v2\nstate Processing {\nQueued --> Running\n}\n");
        assert!(tokens.iter().any(|token| token.value == "{"));
        assert!(tokens.iter().any(|token| token.value == "}"));
    }

    #[test]
    fn tokenizes_state_concurrent_region_divider() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nstate Active {\nOff --> On\n--\nIdle --> Busy\n}\n",
        );

        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("CONCURRENT")));
    }

    #[test]
    fn tokenizes_state_hide_empty_description_directive() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nhide empty description\nstate Junction <<choice>>\n",
        );

        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("HIDE_EMPTY")));
    }

    #[test]
    fn tokenizes_state_entities_before_hash_colors() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\nReady: Metal #9829; native\nstyle Ready fill:#dbeafe\n",
        );

        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("ENTITY")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("HASH_COLOR")));
    }

    #[test]
    fn skips_state_hash_comments_without_consuming_entities_or_colors() {
        let tokens = tokenize_mermaid_state(
            "stateDiagram-v2\n# standalone comment\n#abc color-looking comment\nReady: Metal #9829; native\nReady --> Running # inline comment\nRunning --> Done #123; entity-looking comment\nstyle Ready fill:#dbeafe\n# final comment",
        );

        assert!(!tokens.iter().any(|token| token.value.contains("comment")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("ENTITY")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("HASH_COLOR")));
        assert_eq!(tokens.last().unwrap().type_, TokenType::Eof);
    }

    #[test]
    fn tokenizes_header_shapes_and_edges() {
        let tokens = tokenize_mermaid("flowchart LR\nA[Start] -->|yes| B{Ship?}\n");

        assert_eq!(tokens[0].type_, TokenType::Keyword);
        assert_eq!(tokens[0].value, "flowchart");
        assert_eq!(custom_name(&tokens[1]), Some("DIRECTION"));
        assert_eq!(tokens[1].value, "LR");
        assert_eq!(tokens[2].type_, TokenType::Newline);

        assert_eq!(tokens[3].type_, TokenType::Name);
        assert_eq!(tokens[3].value, "A");
        assert_eq!(custom_name(&tokens[4]), Some("RECT"));
        assert_eq!(tokens[4].value, "[Start]");

        assert_eq!(custom_name(&tokens[5]), Some("ARROW"));
        assert_eq!(custom_name(&tokens[6]), Some("EDGE_LABEL"));
        assert_eq!(tokens[6].value, "|yes|");

        assert_eq!(tokens[7].type_, TokenType::Name);
        assert_eq!(tokens[7].value, "B");
        assert_eq!(custom_name(&tokens[8]), Some("DIAMOND"));
        assert_eq!(tokens[8].value, "{Ship?}");
    }

    #[test]
    fn tokenizes_swimlane_labeled_dotted_endpoint_markers() {
        let tokens = try_tokenize_mermaid_swimlane(
            "swimlane-beta LR\na o-. circle .-o b\nb x-. cross .-x c\nc -. open .- d\n",
        ).expect("labeled dotted endpoint markers should tokenize");

        assert_eq!(tokens.iter().filter(|token|
            custom_name(token) == Some("DOTTED_LABEL_EDGE_LINE")
        ).count(), 3);
    }

    #[test]
    fn tokenizes_swimlane_arbitrary_minimum_link_lengths() {
        let tokens = try_tokenize_mermaid_swimlane(
            "swimlane-beta LR\na -----> b\nb ------ c\nc =====> d\nd ====== e\ne -....-> f\nf -....- g\n  ------> h\n",
        ).expect("arbitrary minimum-length links should tokenize");

        let names = tokens.iter().filter_map(custom_name).collect::<Vec<_>>();
        assert_eq!(names.iter().filter(|name| **name == "EDGE_LINE").count(), 4);
        assert_eq!(names.iter().filter(|name| **name == "DOTTED_LABEL_EDGE_LINE").count(), 2);
        assert_eq!(names.iter().filter(|name| **name == "CONTINUATION_LINE").count(), 1);
    }

    #[test]
    fn tokenizes_swimlane_long_endpoint_markers() {
        try_tokenize_mermaid_swimlane(
            "swimlane-beta LR\na o----> b\nb x-----o c\nc <====> d\nd o=====x e\ne <-...-> f\nf x-....-o g\n",
        ).expect("long endpoint-marked links should tokenize");
    }

    #[test]
    fn tokenizes_swimlane_positional_link_styles() {
        let tokens = try_tokenize_mermaid_swimlane(
            "swimlane-beta LR\na --> b\nlinkStyle default stroke:#64748b\nlinkStyle 0, 2 stroke:#dc2626;\n",
        ).expect("positional link styles should tokenize");

        assert_eq!(tokens.iter().filter(|token|
            custom_name(token) == Some("LINK_STYLE_LINE")
        ).count(), 2);
    }

    #[test]
    fn tokenizes_swimlane_positional_link_curves() {
        let tokens = try_tokenize_mermaid_swimlane(
            "swimlane-beta LR\na --> b\nlinkStyle default interpolate basis\nlinkStyle 0, 2 interpolate stepBefore;\n",
        ).expect("positional link curves should tokenize");

        assert_eq!(tokens.iter().filter(|token|
            custom_name(token) == Some("LINK_STYLE_LINE")
        ).count(), 2);
    }

    #[test]
    fn comments_are_skipped() {
        let tokens =
            tokenize_mermaid("%% heading comment\nflowchart TD\n%% edge comment\nA --- B\n");
        let values: Vec<&str> = tokens
            .iter()
            .filter(|t| t.type_ != TokenType::Eof)
            .map(|t| t.value.as_str())
            .collect();

        assert!(!values.iter().any(|v| v.contains("comment")));
        assert!(values.contains(&"flowchart"));
        assert!(values.contains(&"TD"));
        assert!(values.contains(&"A"));
        assert!(values.contains(&"B"));
    }

    #[test]
    fn shape_tokens_preserve_delimiters() {
        let tokens =
            tokenize_mermaid("flowchart TB\nA((Circle)); B(Round); C[Rect]; D{Decision}\n");
        let custom_tokens: Vec<(&str, &str)> = tokens
            .iter()
            .filter_map(|t| t.type_name.as_deref().map(|name| (name, t.value.as_str())))
            .collect();
        let semicolon_count = tokens
            .iter()
            .filter(|t| t.type_ == TokenType::Semicolon)
            .count();

        assert!(custom_tokens.contains(&("CIRCLE", "((Circle))")));
        assert!(custom_tokens.contains(&("ROUND", "(Round)")));
        assert!(custom_tokens.contains(&("RECT", "[Rect]")));
        assert!(custom_tokens.contains(&("DIAMOND", "{Decision}")));
        assert_eq!(semicolon_count, 3);
    }

    #[test]
    fn tokenizes_pie_sections() {
        let tokens = tokenize_mermaid_pie("pie showData\n\"Dogs\" : 60\n\"Cats\" : 40.5\n");
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(
            values,
            vec!["pie", "showData", "\\n", "Dogs", ":", "60", "\\n", "Cats", ":", "40.5", "\\n"]
        );
    }

    #[test]
    fn tokenizes_sankey_csv_rows() {
        let tokens = tokenize_mermaid_sankey(
            "sankey-beta\nGrid,\"Heating, homes\",113.726\nGrid,Losses,56\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(
            values,
            vec![
                "sankey-beta",
                "\\n",
                "Grid",
                ",",
                "Heating, homes",
                ",",
                "113.726",
                "\\n",
                "Grid",
                ",",
                "Losses",
                ",",
                "56",
                "\\n"
            ]
        );
    }

    #[test]
    fn tokenizes_gitgraph_commands_and_attributes() {
        let tokens = tokenize_mermaid_gitgraph(
            "gitGraph LR:\ncommit id: \"c1\" msg: \"Start\"\nbranch develop\ncheckout develop\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(values[0], "gitGraph");
        assert!(values.contains(&"LR"));
        assert!(values.contains(&"commit"));
        assert!(values.contains(&"c1"));
        assert!(values.contains(&"develop"));
    }

    #[test]
    fn tokenizes_er_relationships_and_attributes() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER ||--o{ ORDER : places\nCUSTOMER {\nstring name PK\n}\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert!(values.contains(&"erDiagram"));
        assert!(values.contains(&"||"));
        assert!(values.contains(&"--"));
        assert!(values.contains(&"o{"));
        assert!(values.contains(&"PK"));
    }

    #[test]
    fn tokenizes_er_accessibility_metadata() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\naccTitle: Account model\naccDescr {\n  Customers and accounts\n}\n",
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();

        assert!(names.contains(&"ACC_TITLE"));
        assert!(names.contains(&"ACC_DESCR_BLOCK"));
    }

    #[test]
    fn tokenizes_er_backtick_escaped_attributes() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nHOTEL {\n  `my.type` address\n  string `geo.accuracy` PK\n}\n",
        );
        let escaped: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ESCAPED_ATTRIBUTE"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(escaped, ["`my.type`", "`geo.accuracy`"]);
    }

    #[test]
    fn tokenizes_er_comma_separated_attribute_type_parameters() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBUILDING {\n  public.geometry(point,4326) location\n}\n",
        );
        let parameterized: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("COMMA_ATTRIBUTE_TYPE"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(parameterized, ["public.geometry(point,4326)"]);
    }

    #[test]
    fn tokenizes_er_split_attribute_blocks_with_title_field() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBOOK {\n  string title\n}\nBOOK {\n  string author\n}\n",
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert_eq!(values.iter().filter(|value| **value == "{").count(), 2);
        assert!(names.contains(&"TITLE_KW"));
    }

    #[test]
    fn tokenizes_er_statement_keywords_inside_attribute_blocks() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nSETTINGS {\n  string direction\n  string classDef\n  string class\n  string style\n}\n",
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();

        for expected in ["DIRECTION_KW", "CLASSDEF_KW", "CLASS_KW", "STYLE_KW"] {
            assert!(names.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_er_multi_class_composition() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nclassDef warm,cool fill:#fef3c7\nclass CUSTOMER,ORDER warm,cool\nPRODUCT:::warm,cool\nCUSTOMER:::warm ||--o{ ORDER:::cool : allows\n",
        );
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();
        let separators: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("STYLE_SEPARATOR"))
            .map(|token| token.value.as_str())
            .collect();

        for value in ["warm", "cool", "CUSTOMER", "ORDER", "PRODUCT"] {
            assert!(values.contains(&value));
        }
        assert_eq!(separators, [":::", ":::", ":::"]);
    }

    #[test]
    fn tokenizes_er_direct_style_composition() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER\nORDER\nstyle CUSTOMER,ORDER fill:#dbeafe,stroke:#1d4ed8\nstyle CUSTOMER color:#14532d\n",
        );
        let names: Vec<&str> = tokens.iter().filter_map(|token| token.type_name.as_deref()).collect();
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert_eq!(names.iter().filter(|name| **name == "STYLE_KW").count(), 2);
        assert!(values.contains(&"CUSTOMER"));
        assert!(values.contains(&"ORDER"));
        for color in ["#dbeafe", "#1d4ed8", "#14532d"] {
            assert!(values.contains(&color));
        }
    }

    #[test]
    fn tokenizes_er_bracketed_attribute_name_suffix() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBOOK {\n  string author-ref[name](1)\n}\n",
        );
        let suffixes: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ATTRIBUTE_SUFFIX"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(suffixes, ["(1)"]);
    }

    #[test]
    fn tokenizes_er_keywords_case_insensitively() {
        let tokens = tokenize_mermaid_er(
            "ErDiAgRaM\nTiTlE Library model\nDiReCtIoN lR\nBOOK OnE oR mOrE To OnLy OnE AUTHOR : written by\n",
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();

        for expected in [
            "HEADER",
            "TITLE_KW",
            "DIRECTION_KW",
            "DIRECTION",
            "ONE_OR_MORE",
            "IDENTIFYING",
            "ONLY_ONE",
        ] {
            assert!(names.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_er_attribute_keys_case_insensitively() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nACCOUNT {\n  string id pk\n  string owner_id fK, Uk\n}\n",
        );
        let keys: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ATTRIBUTE_KEY"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(keys, ["pk", "fK", "Uk"]);
    }

    #[test]
    fn tokenizes_er_numeric_cardinalities_without_consuming_numeric_entities() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER 1--one or more DELIVERY-ADDRESS : has\nROOT many to 1 1 : numeric child\n",
        );
        let numbers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ == TokenType::Number)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(numbers, ["1", "1", "1"]);
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("IDENTIFIER") && token.value == "DELIVERY-ADDRESS"
        }));
    }

    #[test]
    fn tokenizes_er_numeric_entities_after_one_cardinality() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\na many to 1 1: label\na many to 1 12: label\n",
        );
        let numbers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ == TokenType::Number)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(numbers, ["1", "1", "1", "12"]);
    }

    #[test]
    fn distinguishes_er_entity_strings_from_general_quoted_text() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\n\"Customer Account\" ||--|| ORDER : \"100% complete\"\n",
        );
        let quoted: Vec<(&str, &str)> = tokens
            .iter()
            .filter_map(|token| {
                if token.type_name.as_deref() == Some("ENTITY_STRING") {
                    Some(("ENTITY_STRING", token.value.as_str()))
                } else if token.type_ == TokenType::String {
                    Some(("STRING", token.value.as_str()))
                } else {
                    None
                }
            })
            .collect();

        assert_eq!(
            quoted,
            [
                ("ENTITY_STRING", "Customer Account"),
                ("STRING", "100% complete")
            ]
        );
    }

    #[test]
    fn tokenizes_er_bare_and_quoted_entity_name_forms() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nDUCK-BILLED_PLATYPUS ||--|| \"Blo@rf?\" : maps\n_foo\n\"a~`!@#$^&*()-=+[]{}|/;:'.?¡⁄™€£‹¢›∞\"\n",
        );
        let identifiers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("IDENTIFIER"))
            .map(|token| token.value.as_str())
            .collect();
        let quoted: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ENTITY_STRING"))
            .map(|token| token.value.as_str())
            .collect();

        assert!(identifiers.contains(&"DUCK-BILLED_PLATYPUS"));
        assert!(identifiers.contains(&"_foo"));
        assert_eq!(quoted, ["Blo@rf?", "a~`!@#$^&*()-=+[]{}|/;:'.?¡⁄™€£‹¢›∞"]);
    }

    #[test]
    fn tokenizes_er_duplicate_entity_declarations() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER\nORDER\nCUSTOMER ||--o{ ORDER : places\nCUSTOMER\nORDER\n",
        );
        let identifiers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("IDENTIFIER"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(identifiers.iter().filter(|value| **value == "CUSTOMER").count(), 3);
        assert_eq!(identifiers.iter().filter(|value| **value == "ORDER").count(), 3);
    }

    #[test]
    fn tokenizes_er_relationship_label_forms() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nACCOUNT ||--|| PROFILE : \"\"\nPROFILE ||--o{ ORDER : \"contains\"\nORDER }o..|| PRODUCT : assigned\n",
        );
        let labels: Vec<&str> = tokens
            .iter()
            .filter(|token| {
                token.type_ == TokenType::String
                    || token.type_name.as_deref() == Some("ENTITY_STRING")
            })
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(labels, ["", "contains"]);
        assert!(tokens.iter().any(|token| token.value == "assigned"));
    }

    #[test]
    fn tokenizes_er_cyclical_relationships() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nA ||--|{ B : likes\nB ||--|{ C : likes\nC ||--|{ A : likes\n",
        );
        let identifying = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("IDENTIFYING"))
            .count();
        let one_or_more = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ONE_OR_MORE"))
            .count();

        assert_eq!(identifying, 3);
        assert_eq!(one_or_more, 3);
        assert_eq!(tokens.iter().filter(|token| token.value == "likes").count(), 3);
    }

    #[test]
    fn tokenizes_er_complex_topology() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER }|..|{ DELIVERY-ADDRESS : has\nCUSTOMER ||--o{ ORDER : places\nCUSTOMER ||--o{ INVOICE : \"liable for\"\nDELIVERY-ADDRESS ||--o{ ORDER : receives\nINVOICE ||--|{ ORDER : covers\nORDER ||--|{ ORDER-ITEM : includes\nPRODUCT-CATEGORY ||--|{ PRODUCT : contains\nPRODUCT ||--o{ ORDER-ITEM : \"ordered in\"\n",
        );
        let relationships = tokens
            .iter()
            .filter(|token| {
                matches!(
                    token.type_name.as_deref(),
                    Some("IDENTIFYING" | "NON_IDENTIFYING")
                )
            })
            .count();

        assert_eq!(relationships, 8);
        for expected in ["DELIVERY-ADDRESS", "ORDER-ITEM", "PRODUCT-CATEGORY"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
    }

    #[test]
    fn tokenizes_er_variable_node_width_fixture() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nPRIVATE_FINANCIAL_INSTITUTION {\n  string name\n  int turnover\n}\nPRIVATE_FINANCIAL_INSTITUTION ||..|{ EMPLOYEE : employs\nEMPLOYEE { bool officer_of_firm }\n",
        );

        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.value == "PRIVATE_FINANCIAL_INSTITUTION")
                .count(),
            2
        );
        for expected in ["turnover", "EMPLOYEE", "officer_of_firm", "employs"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
    }

    #[test]
    fn tokenizes_er_mixed_special_entity_topology() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER ||--o{ 1 : places\n1 ||--|{ u : contains\n1.5\nu ||--|| 2.5 : processes\n2.5 {\n  string id\n  float value\n}\nu {\n  varchar(50) name\n  int count\n}\n",
        );

        for expected in ["CUSTOMER", "1", "u", "1.5", "2.5", "varchar(50)"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
        assert_eq!(
            tokens
                .iter()
                .filter(|token| matches!(
                    token.type_name.as_deref(),
                    Some("IDENTIFYING" | "NON_IDENTIFYING")
                ))
                .count(),
            3
        );
    }

    #[test]
    fn tokenizes_er_keyword_substring_in_entity_alias() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\np[Photograph] {\n  varchar(12) jobId\n  date dateCreated\n}\n",
        );

        assert!(tokens.iter().any(|token| token.value == "Photograph"));
        assert!(!tokens.iter().any(|token| token.value == "graph"));
        for expected in ["p", "varchar(12)", "jobId", "dateCreated"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
    }

    #[test]
    fn tokenizes_er_disconnected_recursive_topology() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nDEAD_PARROT\nHERMIT\nRECLUSE\nSOCIALITE }o--o{ SOCIALITE : \"interacts with\"\nRECLUSE }o--o{ SOCIALITE : avoids\n",
        );

        for expected in ["DEAD_PARROT", "HERMIT", "RECLUSE", "SOCIALITE", "interacts with"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
        assert_eq!(tokens.iter().filter(|token| token.value == "SOCIALITE").count(), 3);
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("IDENTIFYING"))
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_er_attribute_constraint_lists_and_comments() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER {\n  int customer_number PK, FK \"comment1\"\n  datetime customer_status_start_datetime PK,UK, FK\n  datetime customer_status_end_datetime PK , UK \"comment3\"\n  string customer_firstname\n  string customer_lastname \"comment5\"\n}\n",
        );

        assert_eq!(
            tokens
                .iter()
                .filter(|token| matches!(token.value.as_str(), "PK" | "FK" | "UK"))
                .count(),
            7
        );
        for expected in ["comment1", "comment3", "comment5"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
    }

    #[test]
    fn tokenizes_er_key_prefix_attribute_names() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBOOK {\n  int fk_title FK\n  string pk_author PK\n  string uk_address UK\n  float pk_price PK \"comment\"\n}\n",
        );

        for expected in ["fk_title", "pk_author", "uk_address", "pk_price"] {
            assert!(tokens.iter().any(|token| token.value == expected));
        }
        assert_eq!(tokens.iter().filter(|token| token.value == "PK").count(), 2);
        assert_eq!(tokens.iter().filter(|token| token.value == "FK").count(), 1);
        assert_eq!(tokens.iter().filter(|token| token.value == "UK").count(), 1);
    }

    #[test]
    fn tokenizes_er_attribute_type_forms() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER {\n  type~T~ genericValue\n  string[] readers FK\n  character(10) isbn PK, FK\n  string? alias UK\n}\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        for expected in ["type~T~", "string", "character(10)", "?"] {
            assert!(values.contains(&expected));
        }
        assert_eq!(
            values
                .iter()
                .filter(|value| matches!(**value, "FK" | "PK" | "UK"))
                .count(),
            4
        );
    }

    #[test]
    fn tokenizes_er_aliases_and_class_shorthand_after_relationships() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nORDER ||--o{ customer : placed_by\ncustomer[\"Customer Account\"]:::primary {\n  string id PK\n}\n",
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert!(names.contains(&"ENTITY_STRING"));
        assert!(names.contains(&"STYLE_SEPARATOR"));
        for expected in ["[", "Customer Account", "]", ":::"] {
            assert!(values.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_er_parent_cardinality_and_u_entity_name() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nPROJECT u--o{ TEAM_MEMBER : parent\nu ||--|| ORDER : places\n",
        );
        let parent_tokens: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("MD_PARENT"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(parent_tokens, ["u", "u"]);
        assert!(tokens.iter().any(|token| token.value == "PROJECT"));
        assert!(tokens.iter().any(|token| token.value == "TEAM_MEMBER"));
    }

    #[test]
    fn tokenizes_er_empty_and_compact_attribute_blocks() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBOOK{}\nAUTHOR         {}\nBOOK{string title PK \"Display title\"}\n",
        );
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert_eq!(values.iter().filter(|value| **value == "{").count(), 3);
        assert_eq!(values.iter().filter(|value| **value == "}").count(), 3);
        for expected in ["string", "title", "PK", "Display title"] {
            assert!(values.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_er_relationship_role_line_breaks_as_quoted_text() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nPERSON ||--o| ACCOUNT : \"has<br/>one\"\n",
        );
        let roles: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ENTITY_STRING"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(roles, ["has<br/>one"]);
    }

    #[test]
    fn tokenizes_er_prototype_safe_identifiers() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\n__proto__ ||--|| constructor : links\nconstructor ||--|| prototype : links\n",
        );
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        for expected in ["__proto__", "constructor", "prototype"] {
            assert!(values.contains(&expected));
        }
    }

    #[test]
    fn tokenizes_er_empty_quoted_relationship_role() {
        let tokens = tokenize_mermaid_er("erDiagram\nCUSTOMER ||--|{ ORDER : \"\"\n");
        let roles: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ == TokenType::String)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(roles, [""]);
    }

    #[test]
    fn tokenizes_er_numeric_entity_identifiers() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\n1\n2.5 {\n  string value\n}\n99.99\n2.5 ||--|| 99.99 : \"\"\n",
        );
        let numbers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ == TokenType::Number)
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(numbers, ["1", "2.5", "99.99", "2.5", "99.99"]);
    }

    #[test]
    fn tokenizes_er_recursive_relationships() {
        let tokens = tokenize_mermaid_er("erDiagram\nNODE ||--o{ NODE : \"leads to\"\n");
        let node_ids = tokens.iter().filter(|token| token.value == "NODE").count();

        assert_eq!(node_ids, 2);
        assert!(tokens.iter().any(|token| token.value == "leads to"));
    }

    #[test]
    fn tokenizes_er_parallel_relationships() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCAR ||--o{ PERSON : \"insured for\"\nCAR }o--|| PERSON : \"owned by\"\n",
        );
        let car_ids = tokens.iter().filter(|token| token.value == "CAR").count();
        let person_ids = tokens
            .iter()
            .filter(|token| token.value == "PERSON")
            .count();

        assert_eq!(car_ids, 2);
        assert_eq!(person_ids, 2);
        assert!(tokens.iter().any(|token| token.value == "insured for"));
        assert!(tokens.iter().any(|token| token.value == "owned by"));
    }

    #[test]
    fn tokenizes_er_leading_asterisk_attribute_names() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nBOOK {\n  string *title\n  id *the_Primary_Key PK\n}\n",
        );
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert!(values.contains(&"*title"));
        assert!(values.contains(&"*the_Primary_Key"));
    }

    #[test]
    fn tokenizes_er_attribute_name_boundaries() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nENTITY {\n  string name1\n  int value2\n}\n",
        );
        let identifiers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("IDENTIFIER"))
            .map(|token| token.value.as_str())
            .collect();

        assert!(identifiers.contains(&"name1"));
        assert!(identifiers.contains(&"value2"));
        assert!(try_tokenize_mermaid_er("erDiagram\nBOOK {\n  string (author\n}\n").is_err());
        assert!(try_tokenize_mermaid_er("erDiagram\nBOOK {\n  string )author\n}\n").is_err());
    }

    #[test]
    fn tokenizes_er_attribute_type_boundaries() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nENTITY {\n  PKType primary\n  PK id\n  1 numeric\n}\n",
        );

        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("IDENTIFIER") && token.value == "PKType"
        }));
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("ATTRIBUTE_KEY") && token.value == "PK"
        }));
        assert!(tokens.iter().any(|token| token.type_ == TokenType::Number && token.value == "1"));
    }

    #[test]
    fn tokenizes_er_attribute_comment_line_break_variants() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nENTITY {\n  string first \"Primary<br>identifier\"\n  string second \"Second<br/>line\"\n  string third \"Third<br />line\"\n}\n",
        );
        let comments: Vec<&str> = tokens
            .iter()
            .filter(|token| token.value.contains("<br"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(
            comments,
            [
                "Primary<br>identifier",
                "Second<br/>line",
                "Third<br />line"
            ]
        );
    }

    #[test]
    fn tokenizes_er_entity_alias_line_break_variants() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nFIRST[\"Primary<br>Entity\"]\nSECOND[\"Second<br/>Entity\"]\nTHIRD[\"Third<br />Entity\"]\n",
        );
        let aliases: Vec<&str> = tokens
            .iter()
            .filter(|token| token.value.contains("<br"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(
            aliases,
            [
                "Primary<br>Entity",
                "Second<br/>Entity",
                "Third<br />Entity"
            ]
        );
    }

    #[test]
    fn tokenizes_er_title_line_break_variants() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\ntitle \"Domain<br>Model<br/>Across<br />Lines\"\nENTITY\n",
        );
        let title_values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.value.contains("<br"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(title_values, ["Domain<br>Model<br/>Across<br />Lines"]);
    }

    #[test]
    fn tokenizes_er_unicode_symbol_identifiers() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\n_**testẽζ➕Ø😀㌕ぼ**_\nperson[😀]\nperson ||--o| a : __hẽ😀__\n",
        );
        let identifiers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("IDENTIFIER"))
            .map(|token| token.value.as_str())
            .collect();

        assert!(identifiers.contains(&"_**testẽζ➕Ø😀㌕ぼ**_"));
        assert!(identifiers.contains(&"😀"));
        assert!(identifiers.contains(&"__hẽ😀__"));

        let compact = tokenize_mermaid_er("erDiagram\nA||--||B:has\n");
        assert!(compact.iter().any(|token| token.value == "--"));
        assert_eq!(
            compact
                .iter()
                .filter(|token| token.value == "||")
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_er_mixed_relationship_operators() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nCUSTOMER 1.-one or more DELIVERY_ADDRESS : mixed left\nCUSTOMER 1-.one or more POSTAL_ADDRESS : mixed right\n",
        );
        let operators: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("NON_IDENTIFYING"))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(operators, [".-", "-."]);
    }

    #[test]
    fn tokenizes_complete_er_symbolic_cardinality_matrix() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nA ||--|{ B : a\nC |o..o{ D : b\nE }|--|| F : c\nG }o..o| H : d\n",
        );
        let cardinalities: Vec<&str> = tokens
            .iter()
            .filter(|token| matches!(
                token.type_name.as_deref(),
                Some("ZERO_OR_ONE" | "ZERO_OR_MORE" | "ONE_OR_MORE" | "ONLY_ONE")
            ))
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(cardinalities, ["||", "|{", "|o", "o{", "}|", "||", "}o", "o|"]);
    }

    #[test]
    fn tokenizes_er_cardinality_word_and_numeric_aliases() {
        let tokens = tokenize_mermaid_er(
            "erDiagram\nA one or zero to many B : a\nC many(0) to many(1) D : b\nE only one optionally to 1+ F : c\nG 0+ optionally to 1 H : d\n",
        );
        let cardinalities: Vec<&str> = tokens
            .iter()
            .filter(|token| {
                token.type_ == TokenType::Number
                    || matches!(
                        token.type_name.as_deref(),
                        Some("ZERO_OR_ONE" | "ZERO_OR_MORE" | "ONE_OR_MORE" | "ONLY_ONE")
                    )
            })
            .map(|token| token.value.as_str())
            .collect();

        assert_eq!(
            cardinalities,
            ["one or zero", "many", "many(0)", "many(1)", "only one", "1+", "0+", "1"]
        );
    }

    #[test]
    fn tokenizes_c4_macros_and_keyed_arguments() {
        let tokens = tokenize_mermaid_c4(
            "C4Context\nPerson(user, \"Customer\", $sprite=\"person\")\nRel(user, bank, \"Uses\")\nUpdateElementStyle(user, $shape=RoundedBoxShape())\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert!(values.contains(&"C4Context"));
        assert!(values.contains(&"Person"));
        assert!(values.contains(&"$sprite"));
        assert!(values.contains(&"Rel"));
        assert!(values.contains(&"RoundedBoxShape()"));
    }

    #[test]
    fn keeps_c4_macro_prefixed_aliases_as_identifiers() {
        let tokens = tokenize_mermaid_c4(
            "C4Context\nPerson(customerA, \"Customer\")\nSystem(SystemAA, \"Bank\")\nRel(SystemAA, customerA, \"Uses\")\n",
        );
        for alias in ["customerA", "SystemAA"] {
            assert!(tokens.iter().any(|token| {
                token.type_name.as_deref() == Some("IDENTIFIER") && token.value == alias
            }));
        }
        assert!(!tokens.iter().any(|token| token.value == "AA"));
    }

    #[test]
    fn does_not_tokenize_unsupported_c4_rel_b_as_a_macro() {
        let tokens = tokenize_mermaid_c4("C4Context\nRel_B(a, b, \"Uses\")\n");
        assert!(!tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("RELATION_MACRO") && token.value == "Rel_B"
        }));
    }

    #[test]
    fn tokenizes_c4_legacy_accessibility_description() {
        let tokens = tokenize_mermaid_c4(
            "C4Context\naccDescription Customer banking landscape\nPerson(user, \"Customer\")\n",
        );
        let description = tokens
            .iter()
            .find(|token| token.type_name.as_deref() == Some("ACC_DESCRIPTION"))
            .expect("legacy C4 accessibility description token");

        assert_eq!(description.value, "accDescription Customer banking landscape");
    }

    #[test]
    fn tokenizes_sequence_participants_messages_and_notes() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant A as Alice\nA->>+Bob: Hello Bob\nnote right of Bob: Ready\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();

        assert!(values.contains(&"sequenceDiagram"));
        assert!(values.contains(&"->>"));
        assert!(values.contains(&"+"));
        assert!(values.contains(&"note"));
        assert!(values.contains(&"Ready"));
    }

    #[test]
    fn tokenizes_sequence_keywords_case_insensitively() {
        let tokens = tokenize_mermaid_sequence(
            "SeQuEnCeDiAgRaM\nPaRtIcIpAnT A As Alice\nNoTe RiGhT Of A: WRAP: Ready\n",
        );
        let values: Vec<&str> = tokens.iter().map(|token| token.value.as_str()).collect();

        assert!(values.contains(&"participant"));
        assert!(values.contains(&"as"));
        assert!(values.contains(&"note"));
        assert!(values.contains(&"right"));
        assert!(values.contains(&"of"));
        assert!(values.contains(&"wrap:"));
    }

    #[test]
    fn tokenizes_sequence_control_blocks() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nalt Ready\nA->>B: Go\nelse Waiting\nloop Retry\nB-->>A: Wait\nend\nend\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();
        assert!(values.contains(&"alt"));
        assert!(values.contains(&"else"));
        assert!(values.contains(&"loop"));
        assert_eq!(values.iter().filter(|value| **value == "end").count(), 2);
    }

    #[test]
    fn tokenizes_sequence_participant_lifecycle() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\ncreate participant Worker as Background Worker\ndestroy Worker\n",
        );
        let values: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ != TokenType::Eof)
            .map(|token| token.value.as_str())
            .collect();
        assert!(values.contains(&"create"));
        assert!(values.contains(&"destroy"));
        assert!(values.contains(&"Worker"));
    }

    #[test]
    fn tokenizes_sequence_box_color_as_one_token() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nbox rgba(33,66,99,0.5) Services\nparticipant API\nend\n",
        );
        assert!(tokens
            .iter()
            .any(|token| token.value == "rgba(33,66,99,0.5)"));
    }

    #[test]
    fn tokenizes_sequence_hsl_colors_as_one_token() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nbox hsl(180, 100%, 50%) Services\nparticipant API\nend\nrect hsla(30, 100%, 50%, 0.25)\nAPI->>DB: Query\nend\n",
        );
        let colors: Vec<_> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("COLOR"))
            .map(|token| token.value.as_str())
            .collect();
        assert_eq!(
            colors,
            vec!["hsl(180, 100%, 50%)", "hsla(30, 100%, 50%, 0.25)"]
        );
    }

    #[test]
    fn tokenizes_sequence_participant_configuration() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant API@{ \"type\": \"boundary\", \"alias\": \"Public API\" }\n",
        );
        assert!(tokens.iter().any(|token| token.value == "API"));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("CONFIG")));
    }

    #[test]
    fn tokenizes_sequence_half_arrows() {
        let tokens = tokenize_mermaid_sequence(
            r#"sequenceDiagram
A-|\B: filled top
A-|/B: filled bottom
A-\\B: stick top
A-//B: stick bottom
A/|-B: reverse filled top
A\\-B: reverse stick bottom
"#,
        );
        let names: Vec<&str> = tokens
            .iter()
            .filter_map(|token| token.type_name.as_deref())
            .collect();
        assert!(names.contains(&"SOLID_FILLED_TOP"));
        assert!(names.contains(&"SOLID_FILLED_BOTTOM"));
        assert!(names.contains(&"SOLID_STICK_TOP"));
        assert!(names.contains(&"SOLID_STICK_BOTTOM"));
        assert!(names.contains(&"SOLID_REVERSE_FILLED_TOP"));
        assert!(names.contains(&"SOLID_REVERSE_STICK_BOTTOM"));
    }

    #[test]
    fn tokenizes_sequence_central_connections() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nAlice->>()John: destination\nAlice()->>John: source\nJohn()->>()Alice: both\n",
        );
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("CENTRAL"))
                .count(),
            4
        );
    }

    #[test]
    fn tokenizes_sequence_autonumber_decimals() {
        let tokens = tokenize_mermaid_sequence("sequenceDiagram\nautonumber 10.5 2.25\n");
        let numbers: Vec<&str> = tokens
            .iter()
            .filter(|token| token.type_ == TokenType::Number)
            .map(|token| token.value.as_str())
            .collect();
        assert_eq!(numbers, vec!["10.5", "2.25"]);
    }

    #[test]
    fn tokenizes_sequence_actor_links() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nlink Alice: Dashboard @ https://example.com/alice\nlinks Bob: {\"Wiki\": \"https://example.com/wiki\"}\n",
        );
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("URL")));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("JSON_OBJECT")));
    }

    #[test]
    fn tokenizes_sequence_actor_properties() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nproperties Alice: {\"role\": \"admin\", \"active\": true}\n",
        );
        assert!(tokens.iter().any(|token| token.value == "properties"));
        assert!(tokens
            .iter()
            .any(|token| token.type_name.as_deref() == Some("JSON_OBJECT")));
    }

    #[test]
    fn tokenizes_sequence_actor_details_reference() {
        let tokens = tokenize_mermaid_sequence("sequenceDiagram\ndetails Alice: alice-info\n");
        assert!(tokens.iter().any(|token| token.value == "details"));
        assert!(tokens.iter().any(|token| token.value == "alice"));
        assert!(tokens.iter().any(|token| token.value == "-"));
        assert!(tokens.iter().any(|token| token.value == "info"));
    }

    #[test]
    fn tokenizes_sequence_accessibility_statements() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\naccTitle: Transfer flow\naccDescr: Banking interaction\n",
        );
        assert!(tokens.iter().any(|token| token.value == "accTitle"));
        assert!(tokens.iter().any(|token| token.value == "accDescr"));
    }

    #[test]
    fn tokenizes_multiline_sequence_accessibility_description() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\naccDescr {\n  Transfers funds\n  between accounts\n}\n",
        );
        assert!(tokens.iter().any(|token| {
            token.type_name.as_deref() == Some("ACC_DESCR_BLOCK")
                && token.value.contains("between accounts")
        }));
    }

    #[test]
    fn tokenizes_sequence_semicolon_terminators() {
        let tokens =
            tokenize_mermaid_sequence("sequenceDiagram;participant Alice;Alice->>Bob: Hello;");
        assert_eq!(tokens.iter().filter(|token| token.value == ";").count(), 3);
    }

    #[test]
    fn tokenizes_sequence_entities_without_splitting_the_semicolon() {
        let tokens =
            tokenize_mermaid_sequence("sequenceDiagram\nAlice->>Bob: I #9829; you #infin; times\n");
        let entities: Vec<_> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("ENTITY"))
            .map(|token| token.value.as_str())
            .collect();
        assert_eq!(entities, vec!["#9829;", "#infin;"]);
        assert!(!tokens.iter().any(|token| token.value == ";"));
    }

    #[test]
    fn skips_sequence_hash_comments_without_dropping_entities() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\n# heading comment\nA->>B: I #9829; diagrams # trailing comment\n",
        );
        assert!(!tokens.iter().any(|token| token.value.contains("comment")));
        assert!(tokens.iter().any(|token| token.value == "#9829;"));
    }

    #[test]
    fn tokenizes_sequence_line_break_variants() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant Alice as One<br>Two<br/>Three<br />Four\nAlice->>Bob: One<br>Two<br/>Three<br />Four\n",
        );
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_name.as_deref() == Some("LINE_BREAK"))
                .count(),
            6
        );
        assert!(tokens
            .iter()
            .any(|token| token.value == "as" && token.type_name.as_deref() == Some("AS")));
    }

    #[test]
    fn tokenizes_sequence_wrap_directives() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nAlice->>Bob:wrap: A long message\nnote over Alice,Bob: nowrap: A note\n",
        );
        let directives: Vec<_> = tokens
            .iter()
            .filter(|token| token.type_name.as_deref() == Some("WRAP_DIRECTIVE"))
            .map(|token| token.value.as_str())
            .collect();
        assert_eq!(directives, vec!["wrap:", "nowrap:"]);
        assert_eq!(
            tokens
                .iter()
                .filter(|token| token.type_ == lexer::token::TokenType::Colon)
                .count(),
            2
        );
    }

    #[test]
    fn tokenizes_multiword_sequence_actor_references() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant Customer Portal\nCustomer Portal->>Order Service: Submit\n",
        );
        let values: Vec<_> = tokens.iter().map(|token| token.value.as_str()).collect();
        assert!(values.windows(2).any(|pair| pair == ["Customer", "Portal"]));
        assert!(values.windows(2).any(|pair| pair == ["Order", "Service"]));
    }

    #[test]
    fn tokenizes_hyphenated_sequence_actor_references() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant Customer-Portal\nCustomer-Portal->>Order-Service: Submit\n",
        );
        assert_eq!(tokens.iter().filter(|token| token.value == "-").count(), 3);
    }

    #[test]
    fn tokenizes_equals_sign_sequence_actor_references() {
        let tokens = tokenize_mermaid_sequence(
            "sequenceDiagram\nparticipant Alice=Wonderland\nAlice=Wonderland->>Bob: Submit\n",
        );
        assert_eq!(tokens.iter().filter(|token| token.value == "=").count(), 2);
    }

    #[test]
    fn tokenizes_wardley_flow_links_as_grammar_lines() {
        let tokens = try_tokenize_mermaid_wardley(
            "wardley-beta\nA -.-> B\nA +> B\nA +'demand'<> B\n",
        ).unwrap();
        let links = tokens.iter().filter(|token| token.type_name.as_deref() == Some("LINK_LINE"))
            .map(|token| token.value.trim()).collect::<Vec<_>>();
        assert_eq!(links, ["A -.-> B", "A +> B", "A +'demand'<> B"]);
    }

    #[test]
    fn tokenizes_wardley_accessibility_metadata_as_grammar_lines() {
        let tokens = try_tokenize_mermaid_wardley(
            "wardley-beta\naccTitle: Strategy map\naccDescr: Components and dependencies\n",
        ).unwrap();
        assert!(tokens.iter().any(|token| token.type_name.as_deref() == Some("ACC_TITLE_LINE")));
        assert!(tokens.iter().any(|token| token.type_name.as_deref() == Some("ACC_DESCR_LINE")));
    }
}
