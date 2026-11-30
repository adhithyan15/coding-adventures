use std::sync::atomic::{AtomicUsize, Ordering};

pub static CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn transform(input: &[u8], mode: u8) -> Vec<u8> {
    CALLS.fetch_add(1, Ordering::Relaxed);
    let mut data = input.to_vec();
    match mode {
        // A heap-only defect: keep the returned Bytes unchanged.
        1 => {
            let scratch = vec![0u8; 1024];
            std::hint::black_box(&scratch);
        }
        // A post-only defect: preserve the result length and output bound.
        2 => {
            if let Some(first) = data.first_mut() {
                *first ^= 1;
            }
        }
        // An output-only defect: the postcondition describes this result, while the
        // operation's output bound still requires the input length.
        3 => data.push(0xff),
        // Simultaneous heap, postcondition, and output failures.
        4 => {
            let scratch = vec![0u8; 1024];
            std::hint::black_box(&scratch);
            data.push(0x00);
        }
        _ => {}
    }
    data
}
