//! # The SCI register loops against scripted status bits
//!
//! The board implements `SciRegisters` with volatile accesses; this file
//! implements it with a script of status values, which is the only way to get
//! an overrun or a framing error on request. No hardware is touched.
//!
//! "Control" names the change that makes a test fail.

use std::collections::VecDeque;

use board_vm_link_faults::SeededRng;
use board_vm_uart::{BlockingUart, UartConfig};
use board_vm_uno_r4_uart::{
    drain, receive, status_without_errors, transmit, SciRegisters, UnoR4UartError,
    UnoR4WifiSerialUart, Wait, SSR_FER, SSR_ORER, SSR_PER, SSR_RDRF, SSR_TDRE, SSR_TEND,
};

const SEED: u64 = 0xB0A2_5C19_0000_0001;

#[derive(Default)]
struct FakeSci {
    statuses: VecDeque<u8>,
    data: VecDeque<u8>,
    cleared: Vec<u8>,
    sent: Vec<u8>,
    polls: usize,
}

impl FakeSci {
    fn with_status(statuses: &[u8]) -> Self {
        Self {
            statuses: statuses.iter().copied().collect(),
            data: [0x5A].into(),
            ..Self::default()
        }
    }
}

impl SciRegisters for FakeSci {
    fn status(&mut self) -> u8 {
        self.polls += 1;
        // A script that runs out means a loop failed to stop where it should.
        self.statuses.pop_front().expect("polled past the script")
    }

    fn clear_errors(&mut self, status: u8) {
        self.cleared.push(status);
    }

    fn read_data(&mut self) -> u8 {
        self.data
            .pop_front()
            .expect("read an empty receive register")
    }

    fn write_data(&mut self, byte: u8) {
        self.sent.push(byte);
    }
}

/// Every combination of status bits: errors win over data, overrun before
/// framing before parity, the status with the error is handed back to be
/// cleared, and the next byte reads normally.
///
/// Control: reorder the three error checks; check `SSR_RDRF` first; or clear
/// nothing.
#[test]
fn every_status_value_gives_the_documented_result_and_recovers() {
    for status in 0..=u8::MAX {
        let error = if status & SSR_ORER != 0 {
            Some(UnoR4UartError::Overrun)
        } else if status & SSR_FER != 0 {
            Some(UnoR4UartError::Framing)
        } else if status & SSR_PER != 0 {
            Some(UnoR4UartError::Parity)
        } else {
            None
        };
        // A value with no error and no data keeps waiting; data comes next.
        let mut sci = FakeSci::with_status(&[status, SSR_RDRF]);
        match error {
            Some(error) => {
                assert_eq!(
                    receive(&mut sci, Wait::Forever),
                    Err(error),
                    "{status:#010b}"
                );
                // The loop hands the registers what it read; the board writes
                // back `status_without_errors` of it.
                assert_eq!(sci.cleared, [status], "{status:#010b}");
                assert_eq!(
                    status_without_errors(status),
                    status & !(SSR_ORER | SSR_FER | SSR_PER),
                    "{status:#010b}"
                );
                assert!(sci.data.len() == 1, "consumed data on an error");
                assert_eq!(receive(&mut sci, Wait::Forever), Ok(0x5A), "{status:#010b}");
            }
            None => {
                assert_eq!(receive(&mut sci, Wait::Forever), Ok(0x5A), "{status:#010b}");
                assert!(sci.cleared.is_empty());
                let polls = if status & SSR_RDRF != 0 { 1 } else { 2 };
                assert_eq!(sci.polls, polls, "{status:#010b}");
            }
        }
    }
}

/// Control: remove either wait loop.
#[test]
fn write_and_flush_wait_for_their_own_bit() {
    let mut sci = FakeSci::with_status(&[0, SSR_TEND, SSR_RDRF, SSR_TDRE]);
    assert_eq!(transmit(&mut sci, 7, 100), Ok(()));
    assert_eq!((sci.polls, sci.sent.as_slice()), (4, &[7][..]));
    let mut sci = FakeSci::with_status(&[0, SSR_TDRE, SSR_TEND]);
    assert_eq!(drain(&mut sci, 100), Ok(()));
    assert_eq!(sci.polls, 3);
}

/// Random bytes with random line errors in between: every good byte arrives
/// once, in order, and every error is reported.
#[test]
fn a_noisy_line_loses_no_good_byte() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let mut sci = FakeSci::default();
        let mut expected = Vec::new();
        for _ in 0..rng.below(40) {
            if rng.below(4) == 0 {
                let bit = [SSR_ORER, SSR_FER, SSR_PER][rng.below(3)];
                sci.statuses.push_back(bit);
                expected.push(None);
            } else {
                let byte = rng.byte();
                for _ in 0..rng.below(3) {
                    sci.statuses.push_back(SSR_TDRE);
                }
                sci.statuses.push_back(SSR_RDRF);
                sci.data.push_back(byte);
                expected.push(Some(byte));
            }
        }
        let got: Vec<_> = (0..expected.len())
            .map(|_| receive(&mut sci, Wait::Forever).ok())
            .collect();
        assert_eq!(got, expected, "seed {seed:#x}");
    }
}

/// From above: a profile the board cannot do, and a host with no SCI at all.
///
/// Control: return `Ok` for an unsupported configuration.
#[test]
fn unusable_configurations_and_targets_are_typed_errors() {
    assert!(matches!(
        UnoR4WifiSerialUart::with_config(UartConfig::new(9_600)),
        Err(UnoR4UartError::UnsupportedConfig)
    ));
    // Off the board there is nothing to open.
    assert!(matches!(
        UnoR4WifiSerialUart::new(),
        Err(UnoR4UartError::UnsupportedTarget)
    ));
    fn assert_uart<U: BlockingUart<Error = UnoR4UartError>>() {}
    assert_uart::<UnoR4WifiSerialUart>();
}
