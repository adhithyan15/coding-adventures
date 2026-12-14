//! # Negative controls: mutants of the writer's output
//!
//! A vote that cannot fail proves nothing.  Before trusting a green Yosys run
//! the script feeds the same equivalence check a handful of **deliberately
//! wrong** copies of the writer's output and requires every one of them to be
//! rejected:
//!
//! | Mutant | The wrong text |
//! |---|---|
//! | `mux_swap` | the first `MUX2` line with its two data operands swapped |
//! | `and_to_or` | the first `&` in the cells section turned into `\|` |
//! | `d_inverted` | the first flop's `D` operand inverted |
//! | `reset_value` | the first asynchronous reset loads 1, not 0 |
//! | `set_value` | the first asynchronous set loads 0, not 1 |
//!
//! They are text rewrites of the **output**, not of the writer, so they test
//! the vote, not the code that wrote the file.  A mutant that does not apply
//! to a file (no `MUX2`, no set) is simply absent for it.  The mutants are
//! only used for designs whose every cell is read (see `plan`), so that a
//! rewrite can never land in dead logic the equivalence check cannot see.

/// `(name, mutated text)` for every mutant that applies to `verilog`.
pub fn mutate(verilog: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = verilog.lines().collect();
    let mut out = Vec::new();
    let mut push = |name: &str, edit: Option<(usize, String)>| {
        if let Some((at, new)) = edit {
            let mut text = String::with_capacity(verilog.len());
            for (i, l) in lines.iter().enumerate() {
                text.push_str(if i == at { &new } else { l });
                text.push('\n');
            }
            out.push((name.to_string(), text));
        }
    };
    push("mux_swap", mux_swap(&lines));
    push("and_to_or", and_to_or(&lines));
    push("d_inverted", d_inverted(&lines));
    push(
        "reset_value",
        branch_value(&lines, "if (", "1'b0;", "1'b1;"),
    );
    push(
        "set_value",
        branch_value(&lines, "else if (", "1'b1;", "1'b0;"),
    );
    out
}

/// `assign y = c ? b : a;`  ->  `assign y = c ? a : b;`
fn mux_swap(lines: &[&str]) -> Option<(usize, String)> {
    for (i, l) in lines.iter().enumerate() {
        if !l.trim_start().starts_with("assign ") {
            continue;
        }
        let Some((head, rest)) = l.split_once(" ? ") else {
            continue;
        };
        let Some((b, a)) = rest.strip_suffix(';').and_then(|r| r.split_once(" : ")) else {
            continue;
        };
        return Some((i, format!("{head} ? {} : {} ;", a.trim(), b.trim())));
    }
    None
}

/// The first ` & ` between `// cells` and the next section comment.
fn and_to_or(lines: &[&str]) -> Option<(usize, String)> {
    let start = lines.iter().position(|l| l.trim() == "// cells")?;
    for (i, l) in lines.iter().enumerate().skip(start + 1) {
        if l.trim_start().starts_with("//") {
            break;
        }
        if l.contains(" & ") && !l.contains("~(") {
            return Some((i, l.replacen(" & ", " | ", 1)));
        }
    }
    None
}

/// The first non-constant `q <= <identifier>;` of the flip-flops section.
fn d_inverted(lines: &[&str]) -> Option<(usize, String)> {
    let start = lines.iter().position(|l| l.trim() == "// flip-flops")?;
    for (i, l) in lines.iter().enumerate().skip(start + 1) {
        if let Some((head, rhs)) = l.split_once(" <= ") {
            if rhs.starts_with('\\') {
                return Some((i, format!("{head} <= ~{rhs}")));
            }
        }
    }
    None
}

/// A branch line (`if (` / `else if (`) followed by `<name> <= <from>`:
/// change the loaded constant.
fn branch_value(lines: &[&str], opener: &str, from: &str, to: &str) -> Option<(usize, String)> {
    for i in 0..lines.len().saturating_sub(1) {
        let t = lines[i].trim_start();
        let is_branch = if opener == "if (" {
            t.starts_with("if (")
        } else {
            t.starts_with("else if (")
        };
        if is_branch {
            if let Some(head) = lines[i + 1].strip_suffix(from) {
                return Some((i + 1, format!("{head}{to}")));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "module \\t (\n);\n  // cells\n  assign \\#9 = \\#2 & \\#3 ;\n  assign \\#10 = \\#4 ? \\#5 : \\#6 ;\n  // set strobes\n  assign \\#7s = \\#4 & ~\\#3 ;\n  // flip-flops\n  always @(posedge \\clk or posedge \\r or posedge \\#7s )\n    if (\\r )\n      \\#7 <= 1'b0;\n    else if (\\#7s )\n      \\#7 <= 1'b1;\n    else\n      \\#7 <= \\d ;\nendmodule\n";

    #[test]
    fn every_mutant_applies_once_and_changes_one_line() {
        let m = mutate(SAMPLE);
        let names: Vec<&str> = m.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "mux_swap",
                "and_to_or",
                "d_inverted",
                "reset_value",
                "set_value"
            ]
        );
        for (name, text) in &m {
            let diff = text
                .lines()
                .zip(SAMPLE.lines())
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(diff, 1, "{name} changes exactly one line");
            assert_eq!(text.lines().count(), SAMPLE.lines().count());
        }
        assert!(m[0].1.contains("\\#4 ? \\#6 : \\#5 ;"), "{}", m[0].1);
        assert!(m[1].1.contains("\\#2 | \\#3 ;"));
        assert!(m[2].1.contains("<= ~\\d ;"));
        assert!(m[3].1.contains("\\#7 <= 1'b1;"));
        assert!(m[4].1.contains("\\#7 <= 1'b0;"));
    }

    #[test]
    fn the_strobe_and_is_not_an_and_mutant() {
        // The `&` of the set-strobes section is outside the cells section.
        let no_cells = SAMPLE.replace("assign \\#9 = \\#2 & \\#3 ;", "assign \\#9 = \\#2 ^ \\#3 ;");
        assert!(mutate(&no_cells).iter().all(|(n, _)| n != "and_to_or"));
    }

    #[test]
    fn an_empty_file_has_no_mutant() {
        assert!(mutate("module \\t ;\nendmodule\n").is_empty());
    }
}
