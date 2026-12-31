#![cfg(all(target_os = "macos", target_pointer_width = "64"))]

use metal_compute::{
    MetalBuffer, MetalCompletion, MetalComputeEncoder, MetalComputePipeline, MetalDevice,
};
use std::cell::Cell;

const SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
kernel void increment(device const uint *source [[buffer(0)]],
                      device uint *destination [[buffer(1)]],
                      uint lane [[thread_position_in_grid]]) {
    destination[lane] = source[lane] + 1u;
}
"#;
const LANES: u32 = 65_536;

fn record(
    encoder: &mut MetalComputeEncoder,
    pipeline: &MetalComputePipeline,
    source: &MetalBuffer,
    destination: &MetalBuffer,
) {
    encoder.set_pipeline(pipeline);
    encoder.set_buffer(source, 0);
    encoder.set_buffer(destination, 1);
    encoder.dispatch_threads_1d(LANES, pipeline.preferred_threads_1d());
}

#[test]
fn opt_in_waits_for_the_same_native_output_as_default_dispatch() {
    let device = MetalDevice::new().unwrap();
    let library = device.compile(SOURCE).unwrap();
    let pipeline = device
        .pipeline(&library.function("increment").unwrap())
        .unwrap();
    let queue = device.command_queue();
    let input: Vec<_> = (0..LANES).flat_map(u32::to_le_bytes).collect();
    let source = device.alloc_with_bytes(&input).unwrap();
    let default = device.alloc(input.len()).unwrap();
    let observed = device.alloc(input.len()).unwrap();

    queue.dispatch(|encoder| record(encoder, &pipeline, &source, &default));
    let calls = Cell::new(0);
    let completion = queue.dispatch_with_completion(|encoder| {
        calls.set(calls.get() + 1);
        record(encoder, &pipeline, &source, &observed);
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(observed.as_slice(), default.as_slice());
    let expected: Vec<_> = (1..=LANES).flat_map(u32::to_le_bytes).collect();
    assert_eq!(observed.as_slice(), expected);

    match completion {
        MetalCompletion::GpuInterval(interval) => {
            assert!(interval.start_host_seconds() > 0.0);
            assert!(interval.end_host_seconds() > interval.start_host_seconds());
            assert!(!interval.duration().is_zero());
        }
        // Older SDK/runtime combinations and devices with absent counters can
        // still execute the command. The pure unit tests exercise that route.
        MetalCompletion::TimestampsUnavailable => (),
        other => panic!("unexpected native completion {other:?}"),
    }
}
