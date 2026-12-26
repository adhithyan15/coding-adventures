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

/// One piece after another, chosen by `rng`, until the text is long enough.
fn pick(bytes: usize, rng: &mut Rng, pieces: &[&str]) -> String {
    fill(bytes, || pieces[rng.below(pieces.len())].to_owned())
}

/// Text in which the named workload has **no** match, but in which a search
/// keeps having to start matching. `None` for a name that is not a workload.
///
/// For most workloads [`miss_text`] holds nothing a match could begin with
/// (`email-like` and `suffix`, which may begin with any letter, are the
/// exceptions). An engine that can
/// scan ahead to a possible start (the PikeVM with its prefilter, SafeX with a
/// start-character skip) then runs only that scan, and timing it compares two
/// scanners. Here the text is full of **near misses**: stretches that begin
/// like a match, run some way into the pattern, and then fail. An engine has
/// to start its machine there.
///
/// Four patterns do not allow all of that:
///
/// - `literal` and `keywords`: the PikeVM's prefilter looks for the whole
///   words, so whatever it reports **is** a match. A text with no match gives
///   it no candidate, and its VM never runs. The near misses still make SafeX
///   start, since they begin with the right letters.
/// - `digits`: one digit is already a match, so there is no near miss at all.
/// - `quoted`: any two quotes are a match. The text has one quote, at the
///   start, and the search stays inside the unclosed string to the end.
///
/// The pieces end in a space or a newline that the pattern cannot cross, so
/// joining two pieces makes no match, and neither does cutting the last one
/// short: a match of these patterns in a part would be a match in the whole.
pub fn dense_miss_text(workload: &str, bytes: usize) -> Option<String> {
    let mut rng = Rng::new(0x5AFE_0003);
    let text = match workload {
        // `needle`: the word without its last letter, or with a wrong one.
        "literal" => pick(bytes, &mut rng, &["needl ", "needlx ", "needl-needl "]),
        // Each of the five names, cut off before its last letter.
        "keywords" => pick(
            bytes,
            &mut rng,
            &["Sherloc ", "Holme ", "Watso ", "Iren ", "Adle "],
        ),
        // `\d{4}-\d{2}-\d{2}`: a letter where the last digit of the day
        // should be. (The pattern accepts any digits, so a month of 99 would
        // still be a match; only a non-digit makes a field impossible.)
        "date" => fill(bytes, || {
            format!("2026-{:02}-{}x ", 1 + rng.below(12), rng.below(10))
        }),
        // Three octets and their dots, then a letter for the fourth.
        "ipv4" => fill(bytes, || {
            format!("10.{}.{}.x ", rng.below(256), rng.below(256))
        }),
        // An address whose last part has one letter; it needs two.
        "email-like" => fill(bytes, || format!("u{}@ex.c ", rng.below(100))),
        // Five hex digits; a colour needs six.
        "hex-colour" => fill(bytes, || format!("#{:05x} ", rng.below(0x0010_0000))),
        // A whole log line but for the number: a letter stands in its place.
        "log-captures" => pick(bytes, &mut rng, &["ERROR disk: x\n", "WARN net: x\n"]),
        // `[a-z]+ing` with the `g` missing.
        "suffix" => pick(bytes, &mut rng, &["runnin ", "sittin ", "walkin "]),
        // One opening quote and never a closing one.
        "quoted" => {
            let mut opened = false;
            fill(bytes, || {
                if opened {
                    ["said ", "and ", "then "][rng.below(3)].to_owned()
                } else {
                    opened = true;
                    "\"".to_owned()
                }
            })
        }
        // No digit anywhere. `/` and `:` are the ASCII characters on either
        // side of `0`..=`9`, so a range test is at least tried at its edges.
        "digits" => pick(bytes, &mut rng, &["a/ ", "b: ", "c/: "]),
        _ => return None,
    };
    Some(text)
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
