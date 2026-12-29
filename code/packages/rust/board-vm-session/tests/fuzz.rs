//! Seeded random and mutated request lines: one response line each, no panic,
//! and the session still works afterwards. The seed is fixed, so a failure
//! reproduces.

mod common;

use common::{converse, sim};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const VOCABULARY: &[&str] = &[
    "hello",
    "caps",
    "upload",
    "run",
    "stop",
    "ping",
    "reset",
    "asm",
    "hex",
    "1",
    "0",
    "7",
    "65535",
    "100",
    "-1",
    "99999999999",
    "halt",
    "push_u8:1",
    "push_u16:13",
    "push_u32:4294967295",
    "push_i16:-2",
    "call:gpio_open",
    "call:gpio_write",
    "call:time_sleep_ms",
    "call:nope",
    "local_set:0",
    "local_get:0",
    "local_get:9",
    "label:a",
    "jump:a",
    "jump_if_true:a",
    "jump_if_false:b",
    "dup",
    "drop",
    "swap",
    "over",
    "return_top",
    "push_true",
    "add_u32",
    "42564d31010008000100",
    ":",
    "%",
    "\u{e9}",
    "\r",
];

const SEEDS: &[&str] = &[
    "hello",
    "caps",
    "ping",
    "stop",
    "reset",
    "upload 1 asm push_u8:13 push_u8:1 call:gpio_open local_set:0 label:a local_get:0 \
     push_true call:gpio_write jump:a",
    "run 1 50",
    "upload 1 hex 42564d310100010001000000",
];

fn random_line(rng: &mut Rng) -> Vec<u8> {
    match rng.below(6) {
        // Valid lines, so that the board keeps changing state underneath.
        4 | 5 => rng.pick(SEEDS).as_bytes().to_vec(),
        0 => (0..rng.below(64)).map(|_| rng.below(256) as u8).collect(),
        1 => {
            let words: Vec<&str> = (0..rng.below(12)).map(|_| rng.pick(VOCABULARY)).collect();
            words.join(" ").into_bytes()
        }
        _ => {
            let mut line = rng.pick(SEEDS).as_bytes().to_vec();
            for _ in 0..=rng.below(3) {
                let at = rng.below(line.len() + 1);
                match rng.below(4) {
                    0 => line.insert(at, rng.below(256) as u8),
                    1 if at < line.len() => {
                        line.remove(at);
                    }
                    2 => line.truncate(at),
                    _ => {
                        let word = rng.pick(VOCABULARY);
                        line.extend_from_slice(b" ");
                        line.extend_from_slice(word.as_bytes());
                    }
                }
            }
            line
        }
    }
}

#[test]
fn every_line_gets_exactly_one_response() {
    let mut rng = Rng(0x5EED_B0A2_D5E5_5104);
    let mut ok = 0;
    let mut errors = 0;
    for round in 0..20 {
        let mut input = Vec::new();
        let count = 400;
        for _ in 0..count {
            let mut line = random_line(&mut rng);
            line.retain(|byte| *byte != b'\n');
            // `quit` would end the batch early; it has its own test.
            if line.windows(4).any(|w| w == b"quit") {
                line.clear();
            }
            input.extend(line);
            input.push(b'\n');
        }
        // A random line may have left a run going; its events would follow
        // on the ping.
        input.extend_from_slice(b"stop\nping\n");
        let (status, lines) = converse(sim(), &input);
        assert_eq!(status, 0, "round {round}");
        assert_eq!(lines.len(), count + 3, "round {round}");
        assert_eq!(lines.last().unwrap(), "ok ping", "round {round}");
        for line in &lines {
            assert!(line.is_ascii() && !line.contains('\r'), "{line:?}");
            assert!(line.len() < 4096, "{line}");
            if line.starts_with("ok ") {
                ok += 1;
            } else {
                assert!(
                    line.starts_with("err ") && line.contains(" kind="),
                    "{line}"
                );
                errors += 1;
            }
        }
    }
    // The generator must reach both sides, or it is not testing much.
    assert!(ok > 1500 && errors > 3000, "ok={ok} errors={errors}");
}
