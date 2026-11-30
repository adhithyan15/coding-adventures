#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
}

pub fn start() -> State {
    State { live: true }
}

pub fn sum1(bytes: &[u8]) -> [u8; 20] {
    let mut digest = Digest::new();
    digest.update(bytes);
    digest.sum1()
}

#[derive(Debug, Default)]
pub struct Digest {
    bytes: Vec<u8>,
}

impl Digest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    pub fn sum1(&self) -> [u8; 20] {
        let mut digest = [0_u8; 20];
        for (index, byte) in self.bytes.iter().copied().enumerate() {
            let slot = index % digest.len();
            digest[slot] = digest[slot].wrapping_mul(31).wrapping_add(byte);
        }
        digest
    }
}
