//! A structured sweep: random models (sound and not) against random command
//! streams, edited jobs and random trees. Where the fuzz targets mutate bytes,
//! this one builds commands, so it reaches deep states often. It came out of a
//! security review.
//!
//! On every case: a model that contradicts itself accepts nothing; what `parse`
//! accepts `write` reproduces and the reverse; the validator and the decoder do
//! not depend on chunking; a decoded page is inside the model's bounds.

mod common;

use brother_ql_lang::model::inside_print_area;
use brother_ql_lang::{
    frame_status, parse_status, DecodeError, DecodedEvent, DecodedPage, Expectations, Job, Loaded,
    ModelLimits, Page, PrintInfo, QlDecoder, QlValidator, Tape,
};
use command_stream::validate::JobValidator;

/// Cases in a run.
const CASES: u64 = if cfg!(debug_assertions) {
    10_000
} else {
    100_000
};

/// SplitMix64.
struct R(u64);
impl R {
    fn n(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn b(&mut self, n: u64) -> u64 {
        self.n() % n
    }
    fn edge(&mut self) -> u64 {
        match self.b(8) {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => u64::MAX,
            4 => 255,
            5 => self.b(20),
            6 => 1_000_000 + self.b(3),
            _ => self.b(70000),
        }
    }
}
const T: &[Tape] = &[
    Tape {
        width_mm: 9,
        right_pins: 3,
        print_pins: 24,
    },
    Tape {
        width_mm: 0,
        right_pins: 0,
        print_pins: 1,
    },
];
const BAD: &[Tape] = &[Tape {
    width_mm: 9,
    right_pins: u16::MAX,
    print_pins: u16::MAX,
}];
const NONE: &[Tape] = &[];
fn model(r: &mut R) -> ModelLimits {
    if r.b(2) == 0 {
        return ModelLimits {
            line_bytes: 4,
            min_lines: 1,
            max_lines: 5,
            min_margin: 0,
            max_margin: 10,
            min_invalidate: r.b(3) as u32,
            max_invalidate: 64,
            max_pages: 8,
            tapes: T,
        };
    }
    ModelLimits {
        line_bytes: r.edge() as u8,
        min_lines: r.edge() as u32,
        max_lines: r.edge() as u32,
        min_margin: r.edge() as u16,
        max_margin: r.edge() as u16,
        min_invalidate: r.edge() as u32,
        max_invalidate: r.edge() as u32,
        max_pages: r.edge() as u32,
        tapes: [T, BAD, NONE][r.b(3) as usize],
    }
}
/// Structured stream: random commands, random parameters.
fn stream(r: &mut R, lb: u8) -> Vec<u8> {
    let mut v = Vec::new();
    if r.b(2) == 0 {
        v.extend(vec![0; r.b(6) as usize]);
        v.extend([0x1b, 0x40]);
        v.extend([0x1b, 0x69, 0x61, 1]);
    }
    for _ in 0..r.b(16) {
        match r.b(14) {
            0 => v.extend(vec![0; r.b(5) as usize]),
            1 => v.extend([0x1b, 0x40]),
            2 => v.extend([0x1b, 0x69, 0x61, if r.b(6) == 0 { r.n() as u8 } else { 1 }]),
            3 => {
                v.extend([
                    0x1b,
                    0x69,
                    0x7a,
                    if r.b(4) == 0 { r.n() as u8 } else { 0x86 },
                    0x0a,
                    if r.b(5) == 0 { 0 } else { 9 },
                    0,
                ]);
                let n = if r.b(5) == 0 {
                    r.edge() as u32
                } else {
                    r.b(6) as u32
                };
                v.extend(n.to_le_bytes());
                v.extend([r.b(3) as u8 / 2, 0]);
            }
            4 => v.extend([0x1b, 0x69, 0x4d, (r.b(2) * 64) as u8]),
            5 => v.extend([0x1b, 0x69, 0x41, r.b(3) as u8]),
            6 => v.extend([0x1b, 0x69, 0x4b, 8]),
            7 => v.extend([0x1b, 0x69, 0x64, r.b(12) as u8, 0]),
            8 | 9 => {
                for _ in 0..1 + r.b(4) {
                    let n = if r.b(10) == 0 { r.n() as u8 } else { lb };
                    v.extend([0x67, 0, n]);
                    let mut l = vec![0u8; n as usize];
                    if n > 0 && r.b(3) == 0 {
                        let i = r.b(n as u64) as usize;
                        l[i] = 1 << r.b(8);
                    }
                    v.extend(l);
                }
            }
            10 => v.push(0x0c),
            11 => v.push(0x1a),
            12 => v.extend([0x1b, 0x69, 0x53]),
            _ => {
                for _ in 0..r.b(4) {
                    v.push(r.n() as u8)
                }
            }
        }
    }
    if r.b(4) == 0 && !v.is_empty() {
        let i = r.b(v.len() as u64) as usize;
        v[i] = r.n() as u8;
    }
    if r.b(8) == 0 {
        v.truncate(r.b(v.len() as u64 + 1) as usize);
    }
    v
}
fn job_struct(r: &mut R, m: &ModelLimits) -> Job {
    let pages = (0..r.b(4))
        .map(|_| Page {
            info: PrintInfo {
                valid: if r.b(5) == 0 { r.n() as u8 } else { 0x86 },
                media: if r.b(8) == 0 { r.n() as u8 } else { 0x0a },
                width_mm: if r.b(8) == 0 { r.n() as u8 } else { 9 },
                length_mm: (r.b(10) == 0) as u8,
            },
            various: if r.b(8) == 0 {
                r.n() as u8
            } else {
                (r.b(2) * 64) as u8
            },
            cut_every: (r.b(4) == 0).then(|| r.n() as u8),
            expanded: if r.b(8) == 0 { r.n() as u8 } else { 8 },
            margin: r.b(12) as u16,
            lines: (0..r.b(7))
                .map(|_| {
                    vec![
                        0u8;
                        if r.b(20) == 0 {
                            r.b(300) as usize
                        } else {
                            m.line_bytes as usize
                        }
                    ]
                })
                .collect(),
        })
        .collect();
    Job {
        invalidate: if r.b(30) == 0 {
            r.b(100000) as u32
        } else {
            m.min_invalidate.min(1000) + r.b(3) as u32
        },
        pages,
    }
}
/// What a decoder said of a whole stream fed `step` bytes at a time, checking
/// each page against the model on the way.
fn decode(m: &ModelLimits, bytes: &[u8], step: usize) -> (Vec<DecodedEvent>, Option<DecodeError>) {
    let mut d = QlDecoder::new(*m);
    let mut events = Vec::new();
    for c in bytes.chunks(step) {
        let (more, failed) = match d.push(c) {
            Ok(more) => (more, None),
            Err(f) => (f.events, Some(f.error)),
        };
        assert!(more.len() <= c.len() + 300);
        events.extend(more);
        assert!(d.lines_buffered() <= m.max_lines || !m.is_consistent());
        if let Some(error) = failed {
            let again = d.push(b"\0").unwrap_err();
            assert_eq!((again.events.len(), again.error), (0, error));
            assert_eq!(d.finish(), Err(error));
            assert!(!d.is_idle());
            assert_eq!(d.lines_buffered(), 0);
            let _ = error.rule();
            d.reset();
            assert_eq!(d.push(&[]).is_ok(), m.is_consistent());
            return (events, Some(error));
        }
    }
    let end = d.finish().err();
    (events, end)
}

fn check_page(m: &ModelLimits, p: &DecodedPage) {
    assert!(m.is_consistent());
    assert!(p.height() as u32 <= m.max_lines && p.height() as u32 >= m.min_lines);
    assert_eq!(p.lines.len(), p.height() * p.line_bytes as usize);
    let mono = p.to_mono1();
    assert_eq!(mono.len(), p.height() * p.width().div_ceil(8));
    let black: u32 = p.lines.iter().map(|b| b.count_ones()).sum();
    assert_eq!(black, mono.iter().map(|b| b.count_ones()).sum::<u32>());
    let _ = (
        p.dot(usize::MAX, 0),
        p.dot(0, usize::MAX),
        p.dot(p.width(), 0),
    );
}

/// A job the rules should mostly accept, then perhaps damaged.
fn edited_job(r: &mut R, seed: u64, m: &ModelLimits) -> Option<Vec<u8>> {
    let mut r2 = R(seed ^ 0xABCD);
    let mut g = job_struct(&mut r2, m);
    for p in &mut g.pages {
        p.margin = m.min_margin;
        p.various = 0x40;
        p.cut_every = Some(1);
        p.expanded = 8;
        p.info = PrintInfo {
            valid: 0x86,
            media: 0x0a,
            width_mm: 9,
            length_mm: 0,
        };
        let n = m.min_lines.min(20) + r2.b(3) as u32;
        let mut l = vec![0u8; m.line_bytes as usize];
        if l.len() >= 2 {
            l[1] = 0x10;
        }
        p.lines = vec![l; n as usize];
    }
    let mut b = g.write(m).ok()?;
    for _ in 0..r.b(3) {
        if b.is_empty() {
            break;
        }
        let i = r.b(b.len() as u64) as usize;
        match r.b(4) {
            0 => b[i] = r.n() as u8,
            1 => {
                b.remove(i);
            }
            2 => b.insert(i, r.n() as u8),
            _ => b.truncate(i),
        }
    }
    if r.b(8) == 0 {
        let c = b.clone();
        b.extend(c);
    }
    Some(b)
}

#[test]
fn structured_sweep() {
    let (mut parsed, mut written, mut pages, mut validated) = (0u64, 0u64, 0u64, 0u64);
    for seed in 0..CASES {
        let mut r = R(seed);
        let m = model(&mut r);
        let cons = m.is_consistent();
        let mut bytes = stream(&mut r, m.line_bytes);
        if r.b(10) == 0 {
            bytes = (0..r.b(600)).map(|_| r.n() as u8).collect();
        }
        if cons && r.b(3) != 0 {
            if let Some(b) = edited_job(&mut r, seed, &m) {
                bytes = b;
            }
        }
        // Parsing and writing are inverses.
        if let Ok(j) = Job::parse(&bytes, &m) {
            assert!(cons);
            parsed += 1;
            assert_eq!(j.write(&m).as_deref(), Ok(&bytes[..]), "seed {seed}");
            assert!(j.pages.len() as u64 <= u64::from(m.max_pages));
            assert!(j
                .pages
                .iter()
                .all(|p| p.lines.len() as u64 <= u64::from(m.max_lines)
                    && p.lines.len() as u64 >= u64::from(m.min_lines)));
        }
        let j = job_struct(&mut r, &m);
        if let Ok(b) = j.write(&m) {
            written += 1;
            assert_eq!(Job::parse(&b, &m).as_ref(), Ok(&j), "seed {seed}");
        }
        // The validator, whole and split.
        let loaded = (r.b(2) == 0).then(|| Loaded {
            media: r.n() as u8,
            width_mm: 9,
        });
        let expected = if r.b(2) == 0 {
            1 + r.b(3) as u32
        } else {
            r.edge() as u32
        };
        let ex = Expectations {
            model: m,
            loaded,
            pages: expected,
        };
        let run = |chunk: usize| {
            let mut v = QlValidator::new(ex);
            let mut result = Ok(());
            for c in bytes.chunks(chunk) {
                result = v.push(c);
                if result.is_err() {
                    break;
                }
            }
            let end = result.and_then(|()| v.finish());
            end.map_err(|e| (e.rule, e.cause))
        };
        let step = 1 + r.b(17) as usize;
        let whole = run(usize::MAX);
        assert_eq!(whole, run(step), "seed {seed}");
        if whole.is_ok() {
            validated += 1;
            assert!(Job::parse(&bytes, &m).is_ok());
        }
        // The decoder, whole and split.
        let split = decode(&m, &bytes, step);
        assert_eq!(split, decode(&m, &bytes, usize::MAX), "seed {seed}");
        for event in &split.0 {
            if let DecodedEvent::Page(p) = event {
                pages += 1;
                check_page(&m, p);
            }
        }
        // Status replies of any length.
        let mut s: Vec<u8> = (0..r.b(40)).map(|_| r.n() as u8).collect();
        if s.len() >= 3 && r.b(2) == 0 {
            s[..3].copy_from_slice(&[0x80, 0x20, 0x42]);
        }
        let _ = parse_status(&s);
        let (used, _) = frame_status(&s);
        assert!(used <= s.len().max(1));
        let tape = Tape {
            width_mm: 1,
            right_pins: r.n() as u16,
            print_pins: r.n() as u16,
        };
        let _ = inside_print_area(&s, tape);
    }
    // A sweep that reaches nothing proves nothing.
    for (what, n) in [
        ("parsed", parsed),
        ("written", written),
        ("validated", validated),
        ("pages", pages),
    ] {
        assert!(n > CASES / 200, "{what}: {n}");
    }
}
