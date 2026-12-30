//! Consumer-side proof that the contract crate stands alone: a downstream crate
//! can implement `AudioSink` and validate buffers importing only this crate.

use audio_device_sink_contract::{
    AudioSink, AudioSinkError, PcmFormat, PcmPlaybackBuffer, PlaybackReport,
};

struct StubSink {
    backend_name: &'static str,
    fail: bool,
}

impl AudioSink for StubSink {
    fn play_blocking(&self, buffer: &PcmPlaybackBuffer) -> Result<PlaybackReport, AudioSinkError> {
        if self.fail {
            return Err(AudioSinkError::backend_failure("stub sink always fails"));
        }
        Ok(PlaybackReport::for_buffer(buffer, self.backend_name))
    }
}

#[test]
fn stub_sink_reports_through_the_contract_only() {
    let format = PcmFormat::new(44_100, 1, 16).expect("valid format");
    let buffer = PcmPlaybackBuffer::new(vec![0, 1024, 0, -1024], format).expect("valid buffer");
    let report = StubSink {
        backend_name: "stub",
        fail: false,
    }
    .play_blocking(&buffer)
    .expect("stub plays");
    assert_eq!(report.frames_played, 4);
    assert_eq!(report.backend_name, "stub");
}

#[test]
fn stub_sink_failures_carry_backend_errors() {
    let format = PcmFormat::new(8_000, 1, 16).expect("valid format");
    let buffer = PcmPlaybackBuffer::new(vec![0], format).expect("valid buffer");
    let err = StubSink {
        backend_name: "stub",
        fail: true,
    }
    .play_blocking(&buffer)
    .expect_err("stub must fail");
    assert!(matches!(err, AudioSinkError::BackendFailure(_)));
}

#[test]
fn contract_guards_reject_hostile_formats() {
    assert!(PcmFormat::new(0, 1, 16).is_err());
    assert!(PcmFormat::new(44_100, 2, 16).is_err());
    assert!(PcmFormat::new(44_100, 1, 8).is_err());
}
