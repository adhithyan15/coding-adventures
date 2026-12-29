//! # The host writes only the DNS calls a board will run
//!
//! `network.dns.exchange_udp_retry` and `network.dns.exchange_udp_fallback`
//! loop and sleep inside one capability call, so the runtime refuses the
//! ones that could wait too long (BVM03, "Runtime Core": no attempts, more
//! than 8 exchanges, or more than 65,535 ms of backoff in all). The host's
//! program writers refuse the same calls when they write the program.
//!
//! "The same" is one function in `board-vm-ir` that both call, and each
//! crate checks itself against the rule for every argument. This file is
//! the check that the two really are wired to it the same way. It puts the
//! two crates side by side, which only a crate that depends on both can:
//!
//! ```text
//!   arguments --> host writer ----> accepted? ----.
//!        |                                        +--> must be equal
//!        '------> bytes --> runtime --> ran? -----'
//! ```
//!
//! When the host refuses, there are no bytes. The test then makes the bytes
//! a host without the check would have sent, by writing an accepted call
//! and overwriting its two argument operands, and requires the runtime to
//! refuse them without touching the board.
//!
//! The board here is one whose resolver never answers: every read fails
//! with a retryable error. That is the network on which a call uses every
//! attempt and every sleep it was given, so an accepted call's worst case
//! is measured, not assumed.
//!
//! ## Which arguments
//!
//! Every attempt count (0 to 255), both capabilities, and for each the
//! backoffs chosen by [`backoffs`]: the ends, every value within two of a
//! point where the rule's answer can change for any number of exchanges,
//! and a stride through the rest. That is about 170 thousand runs. The
//! full 256 x 65,536 grid is checked against the rule in each crate's own
//! tests, where one case is a function call and not a program run.

use board_vm_host::{
    write_network_dns_exchange_udp_fallback_code, write_network_dns_exchange_udp_retry_code,
    HostError, NetworkDnsExchangeUdpFallbackProgram, NetworkDnsExchangeUdpRetryProgram,
};
use board_vm_ir::{CapabilitySet, Module};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, Runtime, RuntimeErrorKind, MAX_CALL_SLEEP_MS,
    MAX_DNS_EXCHANGES_PER_CALL,
};

const HOSTNAME: &[u8] = b"example";

/// A board whose resolver never answers. It counts what a DNS call costs.
#[derive(Default)]
struct DeadNetwork {
    sockets_opened: u32,
    sockets_closed: u32,
    slept_ms: u32,
    /// Every board call of any kind: a refused call must leave this at 0.
    calls: u32,
}

impl BoardHal for DeadNetwork {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
            .with_network_udp()
            .with_network_dns()
    }
    fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Err(HalError::UnsupportedMode)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.calls += 1;
        self.slept_ms += u32::from(duration_ms);
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
    fn network_udp_open(
        &mut self,
        _interface: u16,
        _remote_ipv4: u32,
        _remote_port: u16,
    ) -> Result<u32, HalError> {
        self.calls += 1;
        self.sockets_opened += 1;
        Ok(self.sockets_opened)
    }
    fn network_udp_write_bytes(&mut self, _token: u32, _bytes: &[u8]) -> Result<(), HalError> {
        self.calls += 1;
        Ok(())
    }
    fn network_udp_read_bytes(&mut self, _token: u32, _len: u8) -> Result<ByteBuffer, HalError> {
        self.calls += 1;
        // Nobody answers. `ResourceBusy` is an error the call retries on.
        Err(HalError::ResourceBusy)
    }
    fn network_udp_close(&mut self, _token: u32) -> Result<(), HalError> {
        self.calls += 1;
        self.sockets_closed += 1;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capability {
    Retry,
    Fallback,
}

impl Capability {
    fn resolvers(self) -> u32 {
        match self {
            Self::Retry => 1,
            Self::Fallback => 2,
        }
    }
}

/// Ask the host to write the call. `Ok` holds the code.
fn host_writes(
    capability: Capability,
    attempts: u8,
    backoff_ms: u16,
) -> Result<Vec<u8>, HostError> {
    let mut code = [0u8; 64];
    let len = match capability {
        Capability::Retry => write_network_dns_exchange_udp_retry_code(
            NetworkDnsExchangeUdpRetryProgram {
                interface: 0,
                resolver_ipv4: 0x0808_0808,
                transaction_id: 0x1234,
                hostname: HOSTNAME,
                response_len: 32,
                attempts,
                backoff_ms,
                max_stack: 8,
            },
            &mut code,
        ),
        Capability::Fallback => write_network_dns_exchange_udp_fallback_code(
            NetworkDnsExchangeUdpFallbackProgram {
                interface: 0,
                primary_resolver_ipv4: 0x0808_0808,
                fallback_resolver_ipv4: 0x0101_0101,
                transaction_id: 0x1234,
                hostname: HOSTNAME,
                response_len: 32,
                attempts_per_resolver: attempts,
                backoff_ms,
                max_stack: 8,
            },
            &mut code,
        ),
    }?;
    Ok(code[..len].to_vec())
}

/// The bytes of the call whether or not the host would write it: an
/// accepted call (one attempt, no backoff) with its two argument operands
/// overwritten. The call ends
///
/// ```text
///   PUSH_U8 attempts | PUSH_U16 backoff_ms (le) | CALL_U8 cap | RETURN_TOP
///   0x12    a        | 0x13     lo  hi          | 0x40    id  | 0x50
/// ```
fn unchecked_bytes(capability: Capability, attempts: u8, backoff_ms: u16) -> Vec<u8> {
    let mut code = host_writes(capability, 1, 0).expect("one attempt is always writable");
    let end = code.len();
    assert_eq!(
        (
            code[end - 8],
            code[end - 7],
            code[end - 6],
            code[end - 3],
            code[end - 1]
        ),
        (0x12, 1, 0x13, 0x40, 0x50),
        "the writer's layout changed; this test must follow it"
    );
    code[end - 7] = attempts;
    code[end - 5..end - 3].copy_from_slice(&backoff_ms.to_le_bytes());
    code
}

/// Run the call on the dead network. Returns the error it ended with and
/// the board afterwards. (It cannot succeed: nobody answers.)
fn board_runs(code: &[u8]) -> (RuntimeErrorKind, DeadNetwork) {
    let mut runtime: Runtime<DeadNetwork, 8, 1> = Runtime::new(DeadNetwork::default());
    let module = Module {
        flags: 0,
        max_stack: 8,
        code,
        const_pool: HOSTNAME,
    };
    let error = runtime
        .run_module(&module, 64)
        .expect_err("a resolver that never answers cannot produce an answer");
    let mut board = DeadNetwork::default();
    core::mem::swap(runtime.hal_mut(), &mut board);
    (error.kind, board)
}

/// The backoffs worth a program run: both ends, everything within two of a
/// value where the rule's answer can change (65,535 / s for every possible
/// number of sleeps s), and a stride through the rest.
fn backoffs() -> Vec<u16> {
    let mut values: Vec<u32> = vec![0, 1, 2, 65_533, 65_534, 65_535];
    for sleeps in 1..=2 * MAX_DNS_EXCHANGES_PER_CALL {
        let edge = MAX_CALL_SLEEP_MS / sleeps;
        values.extend(edge.saturating_sub(2)..=edge + 2);
    }
    values.extend((0..=65_535).step_by(257));
    values.retain(|&value| value <= 65_535);
    values.sort_unstable();
    values.dedup();
    values.into_iter().map(|value| value as u16).collect()
}

#[test]
fn the_host_writes_a_dns_call_exactly_when_the_board_will_run_it() {
    let backoffs = backoffs();
    // (accepted by both, refused by both), per capability.
    let mut seen = [[0u32; 2]; 2];
    for (which, capability) in [Capability::Retry, Capability::Fallback]
        .into_iter()
        .enumerate()
    {
        for attempts in 0..=u8::MAX {
            for &backoff_ms in &backoffs {
                let context = format!("{capability:?} attempts {attempts} backoff {backoff_ms}");
                let written = host_writes(capability, attempts, backoff_ms);
                let bytes = unchecked_bytes(capability, attempts, backoff_ms);
                let (ended, board) = board_runs(&bytes);
                let board_ran_it = ended != RuntimeErrorKind::InvalidBytecode;

                // The claim: the two sides give the same answer.
                assert_eq!(written.is_ok(), board_ran_it, "{context}: {ended:?}");

                match written {
                    Ok(code) => {
                        seen[which][0] += 1;
                        // What the host wrote is what was run.
                        assert_eq!(code, bytes, "{context}");
                        // The dead network makes the call use everything:
                        // every exchange, and a sleep between any two.
                        let exchanges = u32::from(attempts) * capability.resolvers();
                        assert_eq!(ended, RuntimeErrorKind::ResourceBusy, "{context}");
                        assert_eq!(board.sockets_opened, exchanges, "{context}");
                        assert_eq!(board.sockets_closed, exchanges, "{context}");
                        assert_eq!(
                            board.slept_ms,
                            (exchanges - 1) * u32::from(backoff_ms),
                            "{context}"
                        );
                        // And everything is inside the stated bound.
                        assert!(exchanges <= MAX_DNS_EXCHANGES_PER_CALL, "{context}");
                        assert!(board.slept_ms <= MAX_CALL_SLEEP_MS, "{context}");
                    }
                    Err(error) => {
                        seen[which][1] += 1;
                        assert_eq!(error, HostError::ProgramTooLarge, "{context}");
                        // Refused before anything: no socket, no sleep.
                        assert_eq!(
                            board.calls, 0,
                            "{context}: a refused call reached the board"
                        );
                    }
                }
            }
        }
    }
    // Both answers must have been seen often for both capabilities, or the
    // comparison compared nothing.
    for (which, [accepted, refused]) in seen.into_iter().enumerate() {
        assert!(
            accepted > 500 && refused > 50_000,
            "capability {which}: {seen:?}"
        );
    }
}
