//! Haystacks and attack strings, all from a fixed seed. Nothing here comes
//! from a corpus.

/// xorshift64*: small, fast and the same on every machine.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }
}

fn fill(bytes: usize, mut next: impl FnMut() -> String) -> String {
    let mut out = String::with_capacity(bytes + 64);
    while out.len() < bytes {
        out.push_str(&next());
    }
    // Every piece is ASCII, so any length is a character boundary.
    out.truncate(bytes);
    out
}

/// Text in which **no** workload pattern can match: no digits, capitals or
/// punctuation, and none of `d g i n s`. A search over it reads all of it.
pub fn miss_text(bytes: usize) -> String {
    const LETTERS: &[u8] = b"abcefhjklmopqrtuvwxyz    ";
    let mut rng = Rng::new(0x5AFE_0001);
    fill(bytes, || {
        char::from(LETTERS[rng.below(LETTERS.len())]).to_string()
    })
}

/// Log-like text in which every workload pattern matches somewhere.
pub fn hit_text(bytes: usize) -> String {
    const WORDS: &[&str] = &[
        "the", "server", "request", "running", "needle", "Sherlock", "Holmes", "Watson", "closed",
        "waiting", "value", "of", "a",
    ];
    let mut rng = Rng::new(0x5AFE_0002);
    let mut line = 0;
    fill(bytes, || {
        line += 1;
        let word = WORDS[rng.below(WORDS.len())];
        match (line + rng.below(3)) % 8 {
            0 => format!("2026-12-{:02} ", 1 + rng.below(28)),
            1 => format!(
                "10.{}.{}.{} ",
                rng.below(256),
                rng.below(256),
                rng.below(256)
            ),
            2 => format!("user{}@example.org ", rng.below(100)),
            3 => format!("#{:06x} ", rng.below(0x0100_0000)),
            4 => format!("ERROR {}: {}\n", "disk", rng.below(1000)),
            5 => format!("\"{word} {word}\" "),
            _ => format!("{word} "),
        }
    })
}

/// Strings that may make a backtracking engine take super-linear time on
/// `pattern`: a prefix, a pumped piece and an ending meant to fail.
///
/// The FSE'18 artifact holds patterns and no attack strings, so these are
/// generated: the pieces are common characters, the pattern's own literal
/// characters, and pairs of them. This is a search, not a decision: a pattern
/// for which no family grows may still have an attack.
pub fn attack_families(pattern: &str, limit: usize) -> Vec<(String, String, String)> {
    let mut atoms: Vec<String> = [
        "a", "1", " ", "a ", "a1", "/", ".", "-", "_", "=", "\t", "A",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let mut escaped = false;
    let mut literal = String::new();
    for c in pattern.chars() {
        let plain = !escaped && !"\\^$.|?*+()[]{}".contains(c);
        let escaped_punctuation = escaped && c.is_ascii_punctuation();
        escaped = !escaped && c == '\\';
        if plain || escaped_punctuation {
            literal.push(c);
        }
    }
    let mut seen: Vec<char> = Vec::new();
    for c in literal.chars() {
        if !seen.contains(&c) && seen.len() < 8 {
            seen.push(c);
        }
    }
    for &c in &seen {
        atoms.push(c.to_string());
        atoms.push(format!("{c}a"));
    }
    let prefix: String = literal.chars().take(8).collect();
    let mut out = Vec::new();
    for prefix in ["", prefix.as_str()] {
        for atom in &atoms {
            out.push((prefix.to_owned(), atom.clone(), "!\n!".to_owned()));
        }
        if prefix.is_empty() && literal.is_empty() {
            break;
        }
    }
    out.truncate(limit);
    out
}

/// `prefix`, `pump` repeated until about `length` bytes, `ending`.
pub fn attack(family: &(String, String, String), length: usize) -> String {
    let (prefix, pump, ending) = family;
    format!(
        "{prefix}{}{ending}",
        pump.repeat(length / pump.len().max(1))
    )
}
