//! Translate completion metadata while the command buffer is still retained.

use std::time::Duration;

/// Result of observing one synchronous Metal command buffer after its wait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MetalCompletion {
    /// Metal supplied a valid interval for GPU execution of the command buffer.
    GpuInterval(MetalGpuInterval),
    /// At least one timestamp selector was absent or an endpoint was zero.
    TimestampsUnavailable,
    /// The returned endpoints did not yield a representable positive duration.
    TimestampsInvalid,
    /// Metal reported a native status other than successful completion.
    NotCompleted {
        /// Raw `MTLCommandBufferStatus` value returned by Metal.
        status: usize,
    },
}

/// Interval for a complete command buffer. All its encoders share this sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetalGpuInterval {
    start: f64,
    end: f64,
    duration: Duration,
}

impl MetalGpuInterval {
    /// Metal's host time in seconds when GPU execution started.
    pub fn start_host_seconds(self) -> f64 {
        self.start
    }

    /// Metal's host time in seconds when GPU execution ended.
    pub fn end_host_seconds(self) -> f64 {
        self.end
    }

    /// Elapsed GPU interval rounded to a Rust `Duration`.
    pub fn duration(self) -> Duration {
        self.duration
    }
}

// MTLCommandBufferStatusCompleted in Metal/MTLCommandBuffer.h.
const COMPLETED: usize = 4;

fn observe(status: usize, timestamps: impl FnOnce() -> Option<(f64, f64)>) -> MetalCompletion {
    if status != COMPLETED {
        return MetalCompletion::NotCompleted { status };
    }
    let Some((start, end)) = timestamps() else {
        return MetalCompletion::TimestampsUnavailable;
    };
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end < 0.0 {
        return MetalCompletion::TimestampsInvalid;
    }
    // Metal uses zero before execution or completion has been observed.
    if start == 0.0 || end == 0.0 {
        return MetalCompletion::TimestampsUnavailable;
    }
    let Ok(duration) = Duration::try_from_secs_f64(end - start) else {
        return MetalCompletion::TimestampsInvalid;
    };
    // This also rejects identical endpoints and positive sub-nanosecond
    // differences that round to zero in the public Duration.
    if duration.is_zero() {
        return MetalCompletion::TimestampsInvalid;
    }
    MetalCompletion::GpuInterval(MetalGpuInterval {
        start,
        end,
        duration,
    })
}

#[cfg(target_vendor = "apple")]
pub(super) mod native {
    use super::{observe, MetalCompletion};
    use objc_bridge::{msg_usize, Id};

    /// The caller holds a retained Metal command buffer through its wait.
    pub(crate) unsafe fn sample(command: Id) -> MetalCompletion {
        let status = unsafe { msg_usize!(command, "status") };
        observe(status, || unsafe { read_timestamps(command) })
    }

    #[cfg(target_pointer_width = "64")]
    unsafe fn read_timestamps(command: Id) -> Option<(f64, f64)> {
        use objc_bridge::{objc_msgSend, sel, Sel};
        use std::ffi::c_void;

        unsafe extern "C" {
            fn object_getClass(object: Id) -> *const c_void;
            fn class_getInstanceMethod(class: *const c_void, selector: Sel) -> *const c_void;
        }

        let start = sel("GPUStartTime");
        let end = sel("GPUEndTime");
        // These selectors were added after command buffers. Inspect only the
        // concrete class of the live buffer and fetch neither if one is absent.
        let class = unsafe { object_getClass(command) };
        if class.is_null()
            || unsafe { class_getInstanceMethod(class, start) }.is_null()
            || unsafe { class_getInstanceMethod(class, end) }.is_null()
        {
            return None;
        }
        // CFTimeInterval is a C double. It returns through ordinary
        // objc_msgSend in both 64-bit Apple ABIs. x86_64 fpret is for long double.
        let timestamp: unsafe extern "C" fn(Id, Sel) -> f64 =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        Some(unsafe { (timestamp(command, start), timestamp(command, end)) })
    }

    #[cfg(not(target_pointer_width = "64"))]
    unsafe fn read_timestamps(_command: Id) -> Option<(f64, f64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsuccessful_status_never_queries_timestamps() {
        for status in [0, 1, 2, 3, 5, usize::MAX] {
            assert_eq!(
                observe(status, || panic!("queried an incomplete command")),
                MetalCompletion::NotCompleted { status },
            );
        }
    }

    #[test]
    fn absent_selectors_and_zero_endpoints_are_unavailable() {
        assert_eq!(
            observe(COMPLETED, || None),
            MetalCompletion::TimestampsUnavailable,
        );
        for pair in [(0.0, 0.0), (1.0, 0.0), (-0.0, 1.0)] {
            assert_eq!(
                observe(COMPLETED, || Some(pair)),
                MetalCompletion::TimestampsUnavailable,
            );
        }
    }

    #[test]
    fn malformed_endpoints_do_not_produce_gpu_intervals() {
        for pair in [
            (2.0, 1.0),
            (1.0, 1.0),
            (-1.0, 0.0),
            (f64::NAN, 0.0),
            (1.0, f64::INFINITY),
            (f64::NEG_INFINITY, 1.0),
            (1.0, f64::MAX),
            (1.0, 1.0 + f64::EPSILON),
        ] {
            assert_eq!(
                observe(COMPLETED, || Some(pair)),
                MetalCompletion::TimestampsInvalid,
            );
        }
    }

    #[test]
    fn completed_interval_keeps_endpoints_and_rounds_a_half_nanosecond_once() {
        let start = 2048.0;
        let end = start + 0.000_976_562_5;
        let MetalCompletion::GpuInterval(interval) = observe(COMPLETED, || Some((start, end)))
        else {
            panic!("the completed buffer did not produce its interval");
        };
        assert_eq!(interval.start_host_seconds(), start);
        assert_eq!(interval.end_host_seconds(), end);
        assert_eq!(interval.duration(), Duration::from_nanos(976_562));
    }
}
