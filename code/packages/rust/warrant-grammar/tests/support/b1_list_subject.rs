use std::sync::atomic::{AtomicUsize, Ordering};

pub static CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn transform(mut values: Vec<bool>, limit: u16, allocate: bool, mutate: bool) -> Vec<bool> {
    CALLS.fetch_add(1, Ordering::Relaxed);
    if allocate {
        let scratch = vec![false; 1024];
        std::hint::black_box(&scratch);
    }
    if mutate {
        if let Some(first) = values.first_mut() {
            *first = !*first;
        }
    }
    values.truncate(usize::from(limit));
    values
}
