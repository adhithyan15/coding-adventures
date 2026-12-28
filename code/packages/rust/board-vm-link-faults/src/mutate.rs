//! Byte-level damage a link can do to data in flight. Each function takes a
//! position that is reduced modulo the length, so any random number is a valid
//! argument and an empty input stays empty.

fn at(len: usize, position: usize) -> Option<usize> {
    (len > 0).then(|| position % len)
}

/// Lose one byte.
pub fn drop_byte(bytes: &[u8], position: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if let Some(index) = at(out.len(), position) {
        out.remove(index);
    }
    out
}

/// Deliver one byte twice.
pub fn duplicate_byte(bytes: &[u8], position: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if let Some(index) = at(out.len(), position) {
        out.insert(index, out[index]);
    }
    out
}

/// Deliver two neighbouring bytes in the wrong order.
pub fn swap_adjacent(bytes: &[u8], position: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if out.len() >= 2 {
        let index = position % (out.len() - 1);
        out.swap(index, index + 1);
    }
    out
}

/// Flip one bit.
pub fn flip_bit(bytes: &[u8], bit: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if let Some(index) = at(out.len(), bit / 8) {
        out[index] ^= 1 << (bit % 8);
    }
    out
}

/// Cut the link part way through, keeping fewer bytes than were sent.
pub fn truncate(bytes: &[u8], position: usize) -> Vec<u8> {
    bytes[..at(bytes.len(), position).unwrap_or(0)].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_mutation_does_one_thing() {
        assert_eq!(drop_byte(&[1, 2, 3], 4), [1, 3]);
        assert_eq!(duplicate_byte(&[1, 2], 1), [1, 2, 2]);
        assert_eq!(swap_adjacent(&[1, 2, 3], 1), [1, 3, 2]);
        assert_eq!(flip_bit(&[0, 0], 9), [0, 2]);
        assert_eq!(truncate(&[1, 2, 3], 2), [1, 2]);
    }

    #[test]
    fn empty_input_stays_empty() {
        assert!(drop_byte(&[], 3).is_empty());
        assert!(duplicate_byte(&[], 3).is_empty());
        assert!(swap_adjacent(&[], 3).is_empty());
        assert!(flip_bit(&[], 3).is_empty());
        assert!(truncate(&[], 3).is_empty());
    }
}
