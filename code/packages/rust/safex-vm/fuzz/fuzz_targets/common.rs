//! What the targets share: the fuzzer's bytes as a source of decisions, and
//! running every operation.

use safex_vm::{CheckedPattern, Limits, TemplatePart};

/// The bytes, read from the front. Exhausted input answers zero, so every
/// generator built on it terminates.
pub struct Bytes<'a>(pub &'a [u8]);

impl Bytes<'_> {
    pub fn byte(&mut self) -> u8 {
        let Some((&first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        first
    }

    /// A number in `0..n`.
    pub fn pick(&mut self, n: u64) -> u64 {
        if n <= 1 {
            return 0;
        }
        let mut value = u64::from(self.byte());
        if n > 256 {
            value = value << 8 | u64::from(self.byte());
        }
        value % n
    }
}

/// Small budgets: the fuzzer should spend its time on shapes, not sizes.
pub fn limits() -> Limits {
    Limits {
        max_ast_nodes: 512,
        max_repeat: 1_000,
        max_compile_steps: 20_000,
        max_instructions: 2_000,
        max_ambiguity_check_steps: 100_000,
        max_ambiguity_check_bytes: 4 << 20,
        max_input_bytes: 4_096,
        max_match_steps: 500_000,
        max_iteration_steps: 500_000,
        max_vm_workspace_bytes: 4 << 20,
        max_matches: 1_000,
        max_output_bytes: 8_192,
        max_result_bytes: 1 << 20,
        max_template_parts: 64,
        ..Limits::default()
    }
}

/// Run every operation; each may fail with a typed error, none may panic.
/// What does succeed must hang together.
pub fn operations(checked: &CheckedPattern, text: &str) {
    let _ = checked.is_match(text);
    let _ = checked.find(text);
    let all = checked.find_all(text);
    let pieces = checked.split(text);
    let template: Vec<TemplatePart> = checked
        .capture_names()
        .iter()
        .take(8)
        .cloned()
        .map(TemplatePart::Capture)
        .chain([TemplatePart::Literal("$1".into())])
        .collect();
    let _ = checked.replace(text, &template);
    if let (Ok(all), Ok(pieces)) = (all, pieces) {
        assert_eq!(pieces.len(), all.len() + 1);
        let mut rebuilt = pieces[0].to_string();
        for (found, piece) in all.iter().zip(&pieces[1..]) {
            rebuilt.push_str(&text[found.span.clone()]);
            rebuilt.push_str(piece);
        }
        assert_eq!(rebuilt, text);
    }
}
