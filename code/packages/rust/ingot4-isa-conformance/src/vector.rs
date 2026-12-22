//! The conformance-vector file format: parse text into [`Vector`]s.
//!
//! A vector is "one instruction, one starting state, one expected next state", written by hand
//! from the PF46 instruction table.  The files are plain text so a reviewer can check each one
//! against the spec without running anything:
//!
//! ```text
//! # a comment runs to the end of the line
//! vector ADD.carry-in-and-out
//!   spec     PF46 4.2 row 4 (ADD): {CY,ACC} <- ACC + Rn + CY
//!   width    12                       # optional, 12 by default (8 = Tiny Tapeout profile)
//!   rom      83                       # byte0 [byte1]; byte1 defaults to 00
//!   before   pc=0x100 acc=0xF r3=0x1 cy=1
//!   after    pc=0x101 acc=0x1 cy=1 # 15 + 1 + 1 = 17 = 0b1_0001
//!   consumed 1                        # ROM bytes the instruction takes (0 when halted)
//!   clocks   1                        # optional: PF46 4.2 "Clocks" column
//!   oracles  model sim gate net       # optional: who can vote (default: all four)
//!   why      ...                      # required whenever `oracles` is restricted
//! ```
//!
//! ### Fields
//!
//! `pc acc cy r0..r15 sp s0 s1 s2 halted test`.  `s0..s2` are the return-address slots in the
//! **oracle numbering** of PF46 section 5 (push writes slot `sp` then `sp <- sp + 1`).  `test`
//! is the `TEST` pin and only appears in `before`.  Numbers are decimal, `0x` hex or `0b` binary.
//!
//! ### `before` / `after`
//!
//! `before` lists the fields that are not at their reset value (PF46 section 5: all zero);
//! every unlisted field is 0.  `after` lists the fields the instruction is *expected to
//! change or set*; every unlisted field must be **unchanged** from `before`, which is PF46's
//! own reading of the instruction table: a row's semantics column names what the instruction
//! does, and everything else holds still.  `pc` must always be listed in `after`, so no vector
//! can pass by forgetting that the instruction moves the program counter.

use cpu_lockstep::ArchState;

/// A machine a vector can be run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// The `ingot4-isa` step model, the thing under test.
    Model,
    /// `intel4004-simulator`, the behavioural 4004 oracle.
    Sim,
    /// `intel4004-gatelevel`, the gate-level 4004 oracle.
    Gate,
    /// The Ingot-4 netlist on the HNL simulator.
    Net,
}

impl Who {
    /// All four, in the order reports print them.
    pub const ALL: [Who; 4] = [Who::Model, Who::Sim, Who::Gate, Who::Net];

    /// The word used in vector files.
    pub fn word(self) -> &'static str {
        match self {
            Who::Model => "model",
            Who::Sim => "sim",
            Who::Gate => "gate",
            Who::Net => "net",
        }
    }

    fn from_word(w: &str) -> Option<Who> {
        Who::ALL.into_iter().find(|x| x.word() == w)
    }
}

/// One conformance vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vector {
    /// File the vector came from (for messages).
    pub file: String,
    /// Line of the `vector` keyword (for messages).
    pub line: usize,
    /// `CLASS.name`, unique across all files.
    pub id: String,
    /// The spec section and rule the expected values come from.
    pub spec: String,
    /// PC width: 8 or 12.
    pub width: usize,
    /// `ROM[pc]`.
    pub byte0: u8,
    /// `ROM[pc + 1]`.
    pub byte1: u8,
    /// How many ROM bytes the instruction occupies in the vector (1 or 2), as written.
    pub rom_len: usize,
    /// The state before, with the `TEST` pin.
    pub before: ArchState,
    /// The `TEST` pin before the instruction.
    pub test: bool,
    /// The state after (changes applied on top of `before`).
    pub after: ArchState,
    /// ROM bytes the instruction consumes (0 if halted).
    pub consumed: u8,
    /// Clocks, if the vector states it.
    pub clocks: Option<u8>,
    /// The machines that must reproduce the expected state.
    pub oracles: Vec<Who>,
    /// Why `oracles` is restricted (empty when all four vote).
    pub why: String,
}

/// A vector file that does not parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// File name.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parse a decimal, `0x` hex or `0b` binary number.
fn number(s: &str) -> Option<u32> {
    if let Some(h) = s.strip_prefix("0x") {
        u32::from_str_radix(h, 16).ok()
    } else if let Some(b) = s.strip_prefix("0b") {
        u32::from_str_radix(b, 2).ok()
    } else {
        s.parse().ok()
    }
}

/// Apply `name=value` assignments to a state (and the test pin).
fn assign(
    state: &mut ArchState,
    test: &mut bool,
    words: &[&str],
    width: usize,
) -> Result<(), String> {
    let wmax = (1u32 << width) - 1;
    for word in words {
        let (name, value) = word
            .split_once('=')
            .ok_or_else(|| format!("`{word}` is not name=value"))?;
        let v = number(value).ok_or_else(|| format!("`{value}` is not a number"))?;
        let need = |max: u32| {
            if v <= max {
                Ok(v)
            } else {
                Err(format!("`{word}`: {v} exceeds {max}"))
            }
        };
        match name {
            "pc" => state.pc = need(wmax)? as u16,
            "acc" => state.acc = need(15)? as u8,
            "cy" => state.carry = need(1)? == 1,
            "sp" => state.stack_ptr = need(3)? as u8,
            "halted" => state.halted = need(1)? == 1,
            "test" => *test = need(1)? == 1,
            "s0" => state.stack[0] = need(wmax)? as u16,
            "s1" => state.stack[1] = need(wmax)? as u16,
            "s2" => state.stack[2] = need(wmax)? as u16,
            other => {
                let n = other
                    .strip_prefix('r')
                    .and_then(|d| d.parse::<usize>().ok())
                    .filter(|n| *n < 16)
                    .ok_or_else(|| format!("unknown field `{other}`"))?;
                state.regs[n] = need(15)? as u8;
            }
        }
    }
    Ok(())
}

/// A vector being built: the `vector` line has been seen.
struct Draft {
    line: usize,
    id: String,
    spec: Option<String>,
    width: usize,
    rom: Option<Vec<u8>>,
    before: Vec<String>,
    after: Vec<String>,
    after_seen: bool,
    consumed: Option<u8>,
    clocks: Option<u8>,
    oracles: Option<Vec<Who>>,
    why: Option<String>,
    /// The keywords already seen in this vector: each may appear once.
    seen: Vec<String>,
}

/// Parse one vector file.  `file` is only used in messages.
pub fn parse(file: &str, text: &str) -> Result<Vec<Vector>, ParseError> {
    let mut out: Vec<Vector> = Vec::new();
    let mut draft: Option<Draft> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let body = raw.split('#').next().unwrap_or("").trim();
        if body.is_empty() {
            continue;
        }
        let err = |message: String| ParseError {
            file: file.to_string(),
            line,
            message,
        };
        let (key, rest) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
        let rest = rest.trim();
        if key == "vector" {
            if let Some(d) = draft.take() {
                out.push(finish(file, d)?);
            }
            if rest.is_empty() || rest.contains(char::is_whitespace) {
                return Err(err("`vector` needs one identifier".into()));
            }
            draft = Some(Draft {
                line,
                id: rest.to_string(),
                spec: None,
                width: 12,
                rom: None,
                before: Vec::new(),
                after: Vec::new(),
                after_seen: false,
                consumed: None,
                clocks: None,
                oracles: None,
                why: None,
                seen: Vec::new(),
            });
            continue;
        }
        let d = draft
            .as_mut()
            .ok_or_else(|| err(format!("`{key}` before any `vector`")))?;
        if d.seen.iter().any(|k| k == key) {
            return Err(err(format!(
                "`{key}` appears twice in vector {}; a key may be given once",
                d.id
            )));
        }
        d.seen.push(key.to_string());
        match key {
            "spec" => d.spec = Some(rest.to_string()),
            "why" => d.why = Some(rest.to_string()),
            "width" => {
                d.width = number(rest)
                    .filter(|w| *w == 8 || *w == 12)
                    .ok_or_else(|| err("width must be 8 or 12".into()))?
                    as usize
            }
            "rom" => {
                let bytes: Option<Vec<u8>> = rest
                    .split_whitespace()
                    .map(|b| u8::from_str_radix(b, 16).ok())
                    .collect();
                match bytes {
                    Some(b) if b.len() == 1 || b.len() == 2 => d.rom = Some(b),
                    _ => return Err(err("rom is one or two hex bytes".into())),
                }
            }
            "before" => d.before.extend(rest.split_whitespace().map(String::from)),
            "after" => {
                d.after_seen = true;
                d.after.extend(rest.split_whitespace().map(String::from));
            }
            "consumed" => {
                d.consumed = number(rest)
                    .filter(|c| *c <= 2)
                    .map(|c| c as u8)
                    .ok_or_else(|| err("consumed is 0, 1 or 2".into()))
                    .map(Some)?
            }
            "clocks" => {
                d.clocks = number(rest)
                    .filter(|c| (1..=2).contains(c))
                    .map(|c| c as u8)
                    .ok_or_else(|| err("clocks is 1 or 2".into()))
                    .map(Some)?
            }
            "oracles" => {
                let mut who = Vec::new();
                for w in rest.split_whitespace() {
                    let m =
                        Who::from_word(w).ok_or_else(|| err(format!("unknown oracle `{w}`")))?;
                    if who.contains(&m) {
                        return Err(err(format!("oracle `{w}` is listed twice")));
                    }
                    who.push(m);
                }
                if who.is_empty() {
                    return Err(err("`oracles` lists at least one machine".into()));
                }
                d.oracles = Some(who);
            }
            other => return Err(err(format!("unknown keyword `{other}`"))),
        }
    }
    if let Some(d) = draft.take() {
        out.push(finish(file, d)?);
    }
    let mut seen = std::collections::HashSet::new();
    for v in &out {
        if !seen.insert(v.id.clone()) {
            return Err(ParseError {
                file: file.to_string(),
                line: v.line,
                message: format!("duplicate vector id `{}`", v.id),
            });
        }
    }
    Ok(out)
}

/// Turn a draft into a vector, checking that every required line is there.
fn finish(file: &str, d: Draft) -> Result<Vector, ParseError> {
    let err = |message: String| ParseError {
        file: file.to_string(),
        line: d.line,
        message: format!("vector {}: {message}", d.id),
    };
    let spec = d.spec.clone().ok_or_else(|| err("missing `spec`".into()))?;
    let rom = d.rom.clone().ok_or_else(|| err("missing `rom`".into()))?;
    let consumed = d.consumed.ok_or_else(|| err("missing `consumed`".into()))?;
    if !d.after_seen {
        return Err(err("missing `after`".into()));
    }
    let mut before = ArchState::default();
    let mut test = false;
    let words: Vec<&str> = d.before.iter().map(String::as_str).collect();
    assign(&mut before, &mut test, &words, d.width).map_err(&err)?;
    let mut after = before;
    let mut after_test = false;
    let words: Vec<&str> = d.after.iter().map(String::as_str).collect();
    if !words.iter().any(|w| w.starts_with("pc=")) {
        return Err(err("`after` must state pc".into()));
    }
    assign(&mut after, &mut after_test, &words, d.width).map_err(&err)?;
    if after_test {
        return Err(err("`test` is an input and belongs in `before`".into()));
    }
    let oracles = d.oracles.clone().unwrap_or_else(|| Who::ALL.to_vec());
    if oracles
        .iter()
        .enumerate()
        .any(|(i, w)| oracles[..i].contains(w))
    {
        return Err(err("an oracle is listed twice".into()));
    }
    let why = d.why.clone().unwrap_or_default();
    if oracles.len() != Who::ALL.len() && why.is_empty() {
        return Err(err("a restricted `oracles` list needs a `why`".into()));
    }
    if !oracles.contains(&Who::Model) {
        return Err(err("the model must always be among the `oracles`".into()));
    }
    Ok(Vector {
        file: file.to_string(),
        line: d.line,
        id: d.id.clone(),
        spec,
        width: d.width,
        byte0: rom[0],
        byte1: rom.get(1).copied().unwrap_or(0),
        rom_len: rom.len(),
        before,
        test,
        after,
        consumed,
        clocks: d.clocks,
        oracles,
        why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "
# header
vector ADD.one
  spec PF46 4.2 row 4
  rom 83
  before pc=0x100 acc=0b1111 r3=1 cy=1 test=1 sp=2 s1=7 halted=0
  after pc=0x101 acc=1
  consumed 1
  clocks 1
";

    #[test]
    fn a_good_vector_parses_with_defaults() {
        let v = &parse("f", GOOD).unwrap()[0];
        assert_eq!(
            (v.id.as_str(), v.width, v.byte0, v.byte1),
            ("ADD.one", 12, 0x83, 0)
        );
        assert_eq!(v.rom_len, 1);
        assert!(v.before.carry && v.test && v.before.regs[3] == 1);
        assert_eq!((v.before.stack_ptr, v.before.stack[1]), (2, 7));
        // `after` starts from `before` and applies only what it lists.
        assert_eq!((v.after.pc, v.after.acc, v.after.regs[3]), (0x101, 1, 1));
        assert!(v.after.carry);
        assert_eq!(v.oracles, Who::ALL.to_vec());
        assert_eq!(v.clocks, Some(1));
        assert_eq!(Who::Gate.word(), "gate");
    }

    fn bad(text: &str) -> String {
        parse("f", text).unwrap_err().to_string()
    }

    #[test]
    fn every_malformed_shape_is_refused_with_a_line() {
        let head = "vector A.b\n spec s\n rom 00\n after pc=1\n consumed 1\n";
        assert!(bad("spec x").contains("before any `vector`"));
        assert!(bad("vector").contains("one identifier"));
        assert!(bad("vector a b").contains("one identifier"));
        assert!(bad("vector A\n frob 1").contains("unknown keyword"));
        assert!(bad("vector A\n width 9").contains("width"));
        assert!(bad("vector A\n rom 1 2 3").contains("one or two hex"));
        assert!(bad("vector A\n rom zz").contains("one or two hex"));
        assert!(bad("vector A\n consumed 3").contains("consumed"));
        assert!(bad("vector A\n clocks 0").contains("clocks"));
        assert!(bad("vector A\n oracles").contains("at least one"));
        assert!(bad("vector A\n oracles bogus").contains("unknown oracle"));
        assert!(bad("vector A\n").contains("missing `spec`"));
        assert!(bad("vector A\n spec s\n").contains("missing `rom`"));
        assert!(bad("vector A\n spec s\n rom 00\n").contains("missing `consumed`"));
        assert!(bad("vector A\n spec s\n rom 00\n consumed 1\n").contains("missing `after`"));
        assert!(bad("vector A\n spec s\n rom 00\n consumed 1\n after acc=1").contains("state pc"));
        assert!(bad(&format!("{head} before pc")).contains("not name=value"));
        assert!(bad(&format!("{head} before pc=zz")).contains("not a number"));
        assert!(bad(&format!("{head} before acc=16")).contains("exceeds 15"));
        assert!(bad(&format!("{head} before r16=1")).contains("unknown field"));
        assert!(bad(&format!("{head} before rx=1")).contains("unknown field"));
        assert!(bad(&format!("{head} before pc=0x1000")).contains("exceeds"));
        assert!(
            bad("vector A.b\n spec s\n rom 00\n consumed 1\n after pc=1 test=1")
                .contains("belongs in `before`")
        );
        assert!(bad(&format!("{head} oracles model sim")).contains("needs a `why`"));
        assert!(bad(&format!("{head} oracles sim\n why x")).contains("model must"));
        assert!(bad(&format!("{head}vector A.c\n")).contains("missing `spec`"));
        assert!(bad("vector A\n oracles model sim model").contains("listed twice"));
        for key in [
            "spec s",
            "rom 00",
            "after pc=1",
            "consumed 1",
            "before pc=1",
            "why x",
        ] {
            let twice = format!("vector A\n {key}\n {key}\n");
            assert!(bad(&twice).contains("appears twice"), "{key}");
        }
        assert!(bad("vector A\n clocks 1\n clocks 2").contains("appears twice"));
        assert!(bad("vector A\n width 8\n width 8").contains("appears twice"));
        assert!(bad("vector A\n oracles model\n oracles model").contains("appears twice"));
    }

    #[test]
    fn duplicate_ids_are_refused() {
        let one = "vector A.b\n spec s\n rom 00\n after pc=1\n consumed 1\n";
        let e = bad(&format!("{one}{one}"));
        assert!(e.contains("duplicate"), "{e}");
    }

    #[test]
    fn a_restricted_vector_with_a_reason_parses() {
        let t = "vector A.b\n spec s\n rom 00 05\n after pc=1\n consumed 1\n oracles model net\n why because\n";
        let v = &parse("f", t).unwrap()[0];
        assert_eq!(v.oracles, vec![Who::Model, Who::Net]);
        assert_eq!((v.byte1, v.rom_len, v.why.as_str()), (5, 2, "because"));
    }
}
