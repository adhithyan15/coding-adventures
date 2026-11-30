use std::sync::atomic::{AtomicUsize, Ordering};

pub static CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn transform(mut values: Vec<u8>, limit: u8, mode: u8) -> Vec<u8> {
    CALLS.fetch_add(1, Ordering::Relaxed);
    match mode {
        1 => {
            let scratch = vec![0u8; 1024];
            std::hint::black_box(&scratch);
        }
        2 => {
            if let Some(first) = values.first_mut() {
                *first ^= 1;
            }
        }
        3 => values.push(0xff),
        _ => {}
    }
    values.truncate(usize::from(limit));
    values
}
