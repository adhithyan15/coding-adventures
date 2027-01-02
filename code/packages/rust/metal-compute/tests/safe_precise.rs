#![cfg(target_vendor = "apple")]

use metal_compute::{MetalDevice, MetalError, SafePreciseCompileError};

// Dynamic inputs prevent the shader compiler from folding the witnesses.
const MSL_CONTROLS: &str = r#"
    #include <metal_stdlib>
    using namespace metal;

    kernel void controls(device const uint* input [[buffer(0)]],
                         device uint* result [[buffer(1)]],
                         uint lane [[thread_position_in_grid]]) {
        #pragma clang fp contract(off)
        if (lane != 0u) return;
        const float x = as_type<float>(input[0]);
        const float one = as_type<float>(input[1]);
        const float squared = x * x;
        result[0] = as_type<uint>(one + squared);
        result[1] = as_type<uint>(fma(x, x, one));
        float ordered = 0.0f;
        float reversed = 0.0f;
        for (uint i = 0u; i < 128u; ++i) {
            const float first = as_type<float>(input[i + 2u]);
            const float last = as_type<float>(input[129u - i]);
            const float first_square = first * first;
            const float last_square = last * last;
            ordered = ordered + first_square;
            reversed = reversed + last_square;
        }
        result[2] = as_type<uint>(ordered);
        result[3] = as_type<uint>(reversed);
        const float minus_zero = as_type<float>(input[130]);
        const float divisor = as_type<float>(input[131]);
        const float radicand = as_type<float>(input[132]);
        const float plus_inf = as_type<float>(input[133]);
        result[4] = as_type<uint>(minus_zero * one);
        result[5] = as_type<uint>(one / divisor);
        result[6] = as_type<uint>(sqrt(radicand));
        result[7] = as_type<uint>(-plus_inf * one);
        result[8] = as_type<uint>(plus_inf * minus_zero);
    }
"#;

#[test]
fn safe_precise_f32_rounding_controls_execute_on_metal() {
    let Ok(device) = MetalDevice::new() else {
        eprintln!("no Metal device for the native safe/precise control");
        return;
    };
    let library = match device.compile_safe_precise(MSL_CONTROLS) {
        Ok(library) => library,
        Err(SafePreciseCompileError::MissingSelector(selector)) => {
            eprintln!("native Metal profile unavailable: {selector}");
            return;
        }
        Err(error) => panic!("safe/precise compile failed: {error}"),
    };
    let function = library.function("controls").unwrap();
    let pipeline = device.pipeline(&function).unwrap();
    let mut fixture = vec![0x3f00_0001, 0x3f80_0000, 0x4580_0000];
    fixture.extend([0x3f80_0000; 127]);
    fixture.extend([
        0x8000_0000,
        144.0_f32.to_bits(),
        2.0_f32.to_bits(),
        f32::INFINITY.to_bits(),
    ]);
    let bytes: Vec<_> = fixture.into_iter().flat_map(u32::to_le_bytes).collect();
    let input = device.alloc_with_bytes(&bytes).unwrap();
    let output = device.alloc_with_bytes(&[0xde; 9 * 4]).unwrap();
    device.command_queue().dispatch(|encoder| {
        encoder.set_pipeline(&pipeline);
        encoder.set_buffer(&input, 0);
        encoder.set_buffer(&output, 1);
        encoder.dispatch_threads_1d(1, 1);
    });
    let raw = output.to_vec();
    let (words, tail) = raw.as_chunks::<4>();
    assert!(tail.is_empty());
    let words: Vec<_> = words.iter().copied().map(u32::from_le_bytes).collect();

    // Rounding the square changes the low word. At 4096^2 every later
    // +1 is half an ULP. The reverse order accumulates all 127 ones first.
    assert_eq!(
        words[..8],
        [
            0x3fa0_0000,
            0x3fa0_0001,
            0x4b80_0000,
            0x4b80_0040,
            0x8000_0000,
            0x3be3_8e39,
            0x3fb5_04f3,
            0xff80_0000,
        ]
    );
    assert!(f32::from_bits(words[8]).is_nan(), "{:08x}", words[8]);

    let rejected = device.compile_safe_precise("this is not Metal shader source!");
    assert!(matches!(
        rejected,
        Err(SafePreciseCompileError::Compiler(MetalError::CompileFailed(message)))
            if !message.is_empty()
    ));

    // Use the unchanged API on this same device after both strict outcomes.
    assert!(device.compile(MSL_CONTROLS).is_ok());
    println!("native safe/precise controls: {words:08x?}");
}
