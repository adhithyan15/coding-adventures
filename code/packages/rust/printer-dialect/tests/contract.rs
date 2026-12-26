//! The contract's shape: a dialect can be wrapped and used through the trait,
//! and the faulty wrapper injects each of its faults. Behaviour properties
//! live with each dialect (`brother-ql-raster`).

use printer_dialect::testing::drain_encoder;
use printer_dialect::{Emit, EncodeError, JobEncoder, MIN_CHUNK};
use printer_model::testing::ScriptedJob;
use printer_model::{DeviceJob, JobTag};

struct Two(u8);
impl JobEncoder for Two {
    fn next(&mut self, _: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError> {
        if out.len() < MIN_CHUNK {
            return Err(EncodeError::BufferTooSmall);
        }
        if self.0 == 0 {
            return Ok(Emit::Done);
        }
        self.0 -= 1;
        out[0] = self.0;
        Ok(Emit::Bytes {
            len: 1,
            boundary: printer_dialect::Boundary::Command,
        })
    }
}

#[test]
fn draining_is_bounded_and_collects_bytes() {
    let mut job = ScriptedJob::new(JobTag::new("t").unwrap(), vec![]);
    assert_eq!(drain_encoder(&mut Two(2), &mut job, &[]), Some(vec![1, 0]));
    assert_eq!(
        drain_encoder(&mut Two(2), &mut job, &[1, 9999]),
        Some(vec![1, 0])
    );
}
