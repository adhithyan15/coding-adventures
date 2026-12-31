use super::*;
use coding_adventures_test_bootstrap::counting_alloc::measure;

fn drained(source: impl Read, cap: usize) -> Pipe {
    let pipe = Mutex::new(Pipe::default());
    drain(source, cap, &pipe);
    pipe.into_inner().unwrap()
}

/// Fault plan for the pipe: an interrupt, some bytes, then a hard error.
struct Faulty(u8);
impl Read for Faulty {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0 += 1;
        match self.0 {
            1 => Err(std::io::ErrorKind::Interrupted.into()),
            2 => {
                buffer[0] = b'x';
                Ok(1)
            }
            _ => Err(std::io::ErrorKind::Other.into()),
        }
    }
}

#[test]
fn an_io_error_mid_read_is_recorded_not_lost() {
    let pipe = drained(Faulty(0), 10);
    assert_eq!(pipe.bytes, b"x");
    assert!(pipe.failed && pipe.done && !pipe.flooded);
}

#[test]
fn the_reader_keeps_no_more_than_the_cap() {
    let exact = drained(&b"abcd"[..], 4);
    assert!(!exact.flooded && exact.bytes == b"abcd");
    let endless = drained(std::io::repeat(b'x'), 100_000);
    assert!(endless.flooded && endless.done && endless.bytes.len() <= 100_000);
}

/// An endless writer costs a bounded amount of heap. All allocation is
/// counted, so this total is at least the peak.
#[test]
fn an_endless_child_cannot_exhaust_the_parent() {
    const CAP: usize = 1 << 20;
    let (pipe, heap) = measure(|| drained(std::io::repeat(b'x'), CAP));
    let heap = heap.expect("the counting allocator is installed");
    assert!(pipe.flooded);
    assert!(heap.bytes_allocated <= 4 * CAP as u64, "{heap:?}");
}

#[test]
fn limits_out_of_range_are_refused() {
    let good = Limits::default();
    assert_eq!(check(&good, "c", "i", "a"), Ok(()));
    let long = "x".repeat(MAX_INPUT + 1);
    for bad in [
        Limits {
            stack_bytes: 0,
            ..good
        },
        Limits {
            stack_bytes: MAX_STACK + 1,
            ..good
        },
        Limits {
            timeout: Duration::ZERO,
            ..good
        },
        Limits {
            timeout: Duration::MAX,
            ..good
        },
        Limits {
            output_cap: 0,
            ..good
        },
        Limits {
            output_cap: usize::MAX,
            ..good
        },
    ] {
        assert!(check(&bad, "c", "i", "a").is_err(), "{bad:?}");
    }
    assert!(check(&good, &long, "i", "a").is_err());
    assert!(check(&good, "c", &long, "a").is_err());
    assert!(check(&good, "c", "i", &long).is_err());
}

#[test]
fn depth_is_one_at_the_top_and_nothing_may_nest_below_it() {
    let request = |depth| Request {
        nonce: "n".into(),
        stack_bytes: 1,
        watchdog_ms: 1,
        depth,
        runner: 1,
        case: String::new(),
        input: String::new(),
        args: String::new(),
    };
    assert_eq!(next_depth(None), Some(1));
    assert_eq!(next_depth(Some(&request(0).encode())), Some(1));
    for bad in [
        request(1).encode(),
        request(u32::MAX).encode(),
        "junk".into(),
    ] {
        assert_eq!(next_depth(Some(&bad)), None, "{bad}");
    }
}

/// With a record in hand, a pipe that stays open costs only the grace.
#[test]
fn waiting_for_end_of_file_is_patient_only_without_a_record() {
    let record = format!(
        "{}\n",
        crate::record::encode("n", crate::record::Kind::Ok, "")
    );
    for (bytes, at_least, under) in [(record.into_bytes(), 0, 2), (Vec::new(), 3, 30)] {
        let pipe = Mutex::new(Pipe {
            bytes,
            ..Pipe::default()
        });
        let started = Instant::now();
        await_eof(&pipe, "n", started, started + Duration::from_secs(3));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_secs(at_least), "{waited:?}");
        assert!(waited < Duration::from_secs(under), "{waited:?}");
    }
}

#[test]
fn nonces_differ() {
    assert_ne!(nonce(), nonce());
}
