use board_vm_ir::{
    CapabilitySet, Module, CAP_ADC_READ, CAP_CAN_OPEN, CAP_CAN_READ, CAP_CAN_WRITE,
    CAP_DAC_WRITE_U12, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_I2C_OPEN, CAP_I2C_READ, CAP_I2C_READ_U8,
    CAP_I2C_TRANSFER, CAP_I2C_WRITE, CAP_I2C_WRITE_U8, CAP_LED_MATRIX_FRAME, CAP_NETWORK_DNS_QUERY,
    CAP_NETWORK_DNS_RESOLVE, CAP_NETWORK_DNS_SET_SERVER, CAP_NETWORK_TCP_AVAILABLE,
    CAP_NETWORK_TCP_CLOSE, CAP_NETWORK_TCP_CONNECTED, CAP_NETWORK_TCP_OPEN, CAP_NETWORK_TCP_READ,
    CAP_NETWORK_TCP_WRITE, CAP_NETWORK_UDP_AVAILABLE, CAP_NETWORK_UDP_CLOSE, CAP_NETWORK_UDP_OPEN,
    CAP_NETWORK_UDP_READ, CAP_NETWORK_UDP_READ_BYTES, CAP_NETWORK_UDP_WRITE,
    CAP_NETWORK_UDP_WRITE_BYTES, CAP_NETWORK_WIFI_ASSOCIATE, CAP_NETWORK_WIFI_DISCONNECT,
    CAP_NETWORK_WIFI_STATUS, CAP_PWM_WRITE, CAP_RTC_NOW, CAP_RTC_SET, CAP_SPI_OPEN,
    CAP_SPI_TRANSFER, CAP_STORAGE_READ, CAP_STORAGE_SIZE, CAP_STORAGE_WRITE, CAP_TIME_SLEEP_MS,
    CAP_UART_OPEN, CAP_UART_READ, CAP_UART_WRITE, CAP_WATCHDOG_CONFIGURE, CAP_WATCHDOG_KICK,
    MAX_BYTE_BUFFER_LEN,
};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus, Runtime,
    RuntimeErrorKind, Value,
};

fn all_capabilities() -> CapabilitySet {
    CapabilitySet::blink_mvp()
        .with_pwm()
        .with_adc()
        .with_dac()
        .with_i2c()
        .with_spi()
        .with_uart()
        .with_can()
        .with_led_matrix()
        .with_rtc()
        .with_watchdog()
        .with_storage()
        .with_network_tcp()
        .with_network_udp()
        .with_network_wifi()
        .with_network_dns()
}

/// This HAL deliberately leaves optional operations at the trait's refusal
/// defaults. The only required methods refuse as well; a VM call must preserve
/// that refusal as a `RuntimeError`, never fabricate a successful result.
struct RefusingHal;

impl BoardHal for RefusingHal {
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
        all_capabilities()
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

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

/// This HAL opens handles but leaves optional I/O methods at their refusal
/// defaults. It also counts opens so tests can distinguish an invalid handle
/// from an operation that reached the board adapter.
#[derive(Default)]
struct OpeningHal {
    opens: usize,
    /// Refuse UDP closes as the trait's default does, so a socket opened
    /// here can never be released.
    refuse_udp_close: bool,
}

impl OpeningHal {
    fn token(&mut self) -> Result<u32, HalError> {
        self.opens += 1;
        Ok(self.opens as u32)
    }
}

impl BoardHal for OpeningHal {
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
        all_capabilities()
    }

    fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.token()
    }

    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }

    fn i2c_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.token()
    }

    fn spi_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.token()
    }

    fn uart_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.token()
    }

    fn can_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        self.token()
    }

    fn network_tcp_open(
        &mut self,
        _interface: u16,
        _remote_ipv4: u32,
        _remote_port: u16,
    ) -> Result<u32, HalError> {
        self.token()
    }

    fn network_tcp_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn network_udp_open(
        &mut self,
        _interface: u16,
        _remote_ipv4: u32,
        _remote_port: u16,
    ) -> Result<u32, HalError> {
        self.token()
    }

    // A board that opens a socket must be able to close it: the fault that
    // ends each case below releases the socket, and a refused close turns
    // the case's error into `CleanupFailed` (BVM22).
    fn network_udp_close(&mut self, _token: u32) -> Result<(), HalError> {
        if self.refuse_udp_close {
            Err(HalError::UnsupportedMode)
        } else {
            Ok(())
        }
    }
}

fn run<H: BoardHal, const STACK: usize, const HANDLES: usize>(
    hal: H,
    code: &[u8],
) -> Result<board_vm_runtime::RunReport, board_vm_runtime::RuntimeError> {
    Runtime::<H, STACK, HANDLES>::new(hal).run_code(code, 512)
}

fn run_module<H: BoardHal, const STACK: usize, const HANDLES: usize>(
    hal: H,
    module: &Module<'_>,
) -> Result<board_vm_runtime::RunReport, board_vm_runtime::RuntimeError> {
    Runtime::<H, STACK, HANDLES>::new(hal).run_module(module, 512)
}

fn assert_kind(
    result: Result<board_vm_runtime::RunReport, board_vm_runtime::RuntimeError>,
    kind: RuntimeErrorKind,
) {
    assert_eq!(result.unwrap_err().kind, kind);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GpioLedgerEntry {
    Open { pin: u16, token: u32 },
    Close { token: u32, released: bool },
}

#[derive(Default)]
struct GpioLedgerHal {
    next_token: u32,
    close_failures_remaining: usize,
    live_tokens: Vec<u32>,
    events: Vec<GpioLedgerEntry>,
}

impl BoardHal for GpioLedgerHal {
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
    }

    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.next_token += 1;
        let token = self.next_token;
        self.live_tokens.push(token);
        self.events.push(GpioLedgerEntry::Open { pin, token });
        Ok(token)
    }

    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }

    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }

    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        let event_index = self.events.len();
        self.events.push(GpioLedgerEntry::Close {
            token,
            released: false,
        });
        if self.close_failures_remaining > 0 {
            self.close_failures_remaining -= 1;
            return Err(HalError::ResourceBusy);
        }

        let Some(position) = self.live_tokens.iter().position(|live| *live == token) else {
            return Err(HalError::BoardFault);
        };
        self.live_tokens.remove(position);
        self.events[event_index] = GpioLedgerEntry::Close {
            token,
            released: true,
        };
        Ok(())
    }

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

fn append_gpio_open(code: &mut Vec<u8>, pin: u8) {
    code.extend_from_slice(&[0x12, pin, 0x12, 1, 0x40, CAP_GPIO_OPEN as u8]);
}

#[test]
fn public_run_code_revokes_stale_alias_before_hal_close_after_generation_wrap() {
    let mut code = Vec::new();
    append_gpio_open(&mut code, 13); // first allocation receives generation 1
    code.extend_from_slice(&[0x12, 77, 0x23, 0x40, CAP_GPIO_CLOSE as u8]);

    // Reuse this one handle slot through generations 2..=255. The original
    // generation-1 alias remains below each short-lived handle.
    for _ in 0..254 {
        append_gpio_open(&mut code, 13);
        code.extend_from_slice(&[0x40, CAP_GPIO_CLOSE as u8]);
    }
    append_gpio_open(&mut code, 13); // wraps to generation 1
    code.extend_from_slice(&[
        0x22,
        0x21,
        0x22,
        0x40,
        CAP_GPIO_CLOSE as u8,
        0x00, // unreachable unless the stale alias closes the new resource
    ]);

    let mut runtime: Runtime<GpioLedgerHal, 4, 1> = Runtime::new(GpioLedgerHal::default());
    let error = runtime.run_code(&code, 4_000).unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::HandleNotFound);

    {
        let ledger = runtime.hal();
        assert_eq!(
            ledger
                .events
                .iter()
                .filter(|event| matches!(event, GpioLedgerEntry::Open { pin: 13, .. }))
                .count(),
            256,
            "the actual public bytecode path must allocate 256 times over all nonzero generations"
        );
        let close_attempts: Vec<u32> = ledger
            .events
            .iter()
            .filter_map(|event| match event {
                GpioLedgerEntry::Close { token, .. } => Some(*token),
                GpioLedgerEntry::Open { .. } => None,
            })
            .collect();
        // 1..=255 by the program; 256 by the fault's release. The stale
        // alias was rejected before it could add a second close of 256.
        assert_eq!(
            close_attempts,
            (1..=256).collect::<Vec<_>>(),
            "the stale alias must be rejected before an extra HAL close attempt"
        );
        // The fault released the wrapped generation-1 resource, once.
        assert!(ledger.live_tokens.is_empty());
        assert_eq!(
            ledger.events.last(),
            Some(&GpioLedgerEntry::Close {
                token: 256,
                released: true
            }),
            "the fault's release closes the new resource exactly once"
        );
        let opens_before_close = &ledger.events[ledger.events.len() - 2];
        assert_eq!(
            opens_before_close,
            &GpioLedgerEntry::Open {
                pin: 13,
                token: 256
            }
        );
    }

    // The fault ended the run and released everything (BVM22, "Run-time
    // faults and release"), so the next run starts on an empty stack.
    let next = runtime.run_code(&[0x00], 16).unwrap();
    assert_eq!((next.open_handles, next.stack_depth), (0, 0));
    let close_attempts: Vec<u32> = runtime
        .hal()
        .events
        .iter()
        .filter_map(|event| match event {
            GpioLedgerEntry::Close { token, .. } => Some(*token),
            GpioLedgerEntry::Open { .. } => None,
        })
        .collect();
    assert_eq!(close_attempts, (1..=256).collect::<Vec<_>>());
}

#[test]
fn public_run_code_preserves_alias_and_unrelated_handle_after_failed_hal_close() {
    let mut runtime: Runtime<GpioLedgerHal, 8, 2> = Runtime::new(GpioLedgerHal {
        close_failures_remaining: 1,
        ..GpioLedgerHal::default()
    });
    let mut setup = Vec::new();
    append_gpio_open(&mut setup, 13);
    setup.push(0x20); // retain an alias of the first GPIO handle
    append_gpio_open(&mut setup, 14);
    setup.extend_from_slice(&[0x22, 0x40, CAP_GPIO_CLOSE as u8]);

    let error = runtime.run_code(&setup, 32).unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy);

    // The failed close left both the remaining alias and the unrelated
    // handle owned, so the fault's release (BVM22) closes both, each once:
    // the alias's retry now succeeds, and the stale alias does not close
    // token 1 a second time.
    assert!(runtime.hal().live_tokens.is_empty());
    assert_eq!(
        runtime.hal().events,
        vec![
            GpioLedgerEntry::Open { pin: 13, token: 1 },
            GpioLedgerEntry::Open { pin: 14, token: 2 },
            GpioLedgerEntry::Close {
                token: 1,
                released: false
            },
            GpioLedgerEntry::Close {
                token: 1,
                released: true
            },
            GpioLedgerEntry::Close {
                token: 2,
                released: true
            },
        ]
    );
}

fn run_module_code<H: BoardHal, const STACK: usize, const HANDLES: usize>(
    hal: H,
    code: &[u8],
    const_pool: &[u8],
) -> Result<board_vm_runtime::RunReport, board_vm_runtime::RuntimeError> {
    let module = Module {
        flags: 0,
        max_stack: STACK as u8,
        code,
        const_pool,
    };
    run_module::<H, STACK, HANDLES>(hal, &module)
}

#[test]
fn byte_buffer_empty_and_capacity_edges_preserve_exact_bytes() {
    let empty = ByteBuffer::empty();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.as_slice(), &[]);
    assert!(ByteBuffer::default().is_empty());

    for len in [1, MAX_BYTE_BUFFER_LEN - 1, MAX_BYTE_BUFFER_LEN] {
        let source: Vec<u8> = (0..len)
            .map(|index| (index as u8).wrapping_mul(37))
            .collect();
        let buffer = ByteBuffer::from_slice(&source).unwrap();
        assert_eq!(buffer.len(), len);
        assert_eq!(buffer.as_slice(), source);
    }

    let too_large = vec![0xA5; MAX_BYTE_BUFFER_LEN + 1];
    assert!(ByteBuffer::from_slice(&too_large).is_err());
}

#[test]
fn all_opcode_bytes_have_an_independent_known_or_reserved_disposition() {
    // BVM02 core opcodes, then the locals (0x24, 0x25) and u32 operations
    // (0x60..=0x6B) from "Locals and unsigned integer operations".
    const KNOWN: [u8; 33] = [
        0x00, 0x01, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x20, 0x21, 0x22, 0x23, 0x30, 0x31,
        0x32, 0x40, 0x41, 0x50, 0x24, 0x25, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
        0x69, 0x6A, 0x6B,
    ];

    for opcode in 0..=u8::MAX {
        if KNOWN.contains(&opcode) {
            if opcode == 0x16 {
                let module = Module {
                    flags: 0,
                    max_stack: 4,
                    code: &[0x16, 0x00, 0x00, 0x00, 0x50],
                    const_pool: &[],
                };
                let report = run_module::<_, 4, 1>(RefusingHal, &module).unwrap();
                assert_eq!(report.status, RunStatus::Halted);
                assert_eq!(report.return_value, Value::Bytes(ByteBuffer::empty()));
            } else {
                let result = run::<_, 8, 2>(RefusingHal, &[opcode, 0, 0, 0, 0, 0]);
                assert_ne!(
                    result.as_ref().err().map(|error| error.kind),
                    Some(RuntimeErrorKind::InvalidBytecode),
                    "known opcode {opcode:#04x} was treated as reserved"
                );
            }
        } else {
            assert_kind(
                run::<_, 8, 2>(RefusingHal, &[opcode]),
                RuntimeErrorKind::InvalidBytecode,
            );
        }
    }
}

#[test]
fn every_operand_instruction_rejects_each_strict_truncated_prefix() {
    // Opcode bytes and operand widths are transcribed from BVM02, not queried
    // from the decoder under test.
    const OPERANDS: [(u8, usize); 13] = [
        (0x24, 1),
        (0x25, 1),
        (0x12, 1),
        (0x13, 2),
        (0x14, 4),
        (0x15, 2),
        (0x16, 3),
        (0x30, 1),
        (0x31, 1),
        (0x32, 1),
        (0x40, 1),
        (0x41, 2),
        (0x00, 0),
    ];

    for (opcode, width) in OPERANDS {
        for present in 0..width {
            let mut code = vec![opcode];
            code.extend(vec![0; present]);
            let mut runtime = Runtime::<_, 8, 2>::new(RefusingHal);
            let mut cursor = RunCursor::new();
            assert_kind(
                runtime.run_code_slice(&code, &mut cursor, 1, RunEnd::BACKGROUND),
                RuntimeErrorKind::InvalidBytecode,
            );
            assert_eq!(cursor.ip, 0, "opcode {opcode:#04x}, prefix {present}");
            assert_eq!(cursor.instructions_executed, 0);
        }
    }
}

#[test]
fn cursor_zero_budget_and_relative_jumps_have_exact_statuses() {
    let mut runtime = Runtime::<_, 8, 2>::new(RefusingHal);
    let mut cursor = RunCursor::default();
    let zero = runtime
        .run_code_slice(&[0x01], &mut cursor, 0, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(zero.status, RunStatus::BudgetExceeded);
    assert_eq!(cursor.ip, 0);
    assert_eq!(zero.instructions_executed, 0);

    let empty = runtime
        .run_code_slice(&[], &mut cursor, 0, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(empty.status, RunStatus::Halted);
    assert_eq!(cursor.ip, 0);

    let mut runtime = Runtime::<_, 8, 2>::new(RefusingHal);
    let mut cursor = RunCursor::new();
    let forward = runtime
        .run_code_slice(
            &[0x30, 0x01, 0x01, 0x01],
            &mut cursor,
            2,
            RunEnd::BACKGROUND,
        )
        .unwrap();
    assert_eq!(forward.status, RunStatus::Halted);
    assert_eq!(cursor.ip, 4);
    assert_eq!(cursor.instructions_executed, 2);

    let mut runtime = Runtime::<_, 8, 2>::new(RefusingHal);
    let mut cursor = RunCursor::new();
    let looped = runtime
        .run_code_slice(&[0x30, 0xFE], &mut cursor, 5, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(looped.status, RunStatus::BudgetExceeded);
    assert_eq!(cursor.ip, 0);
    assert_eq!(cursor.instructions_executed, 5);

    let mut runtime = Runtime::<_, 8, 2>::new(RefusingHal);
    let underflowing_jump = runtime.run_code(&[0x30, 0xFD], 1);
    assert_kind(underflowing_jump, RuntimeErrorKind::InvalidBytecode);
    let beyond_end = runtime.run_code(&[0x30, 0x7F], 1);
    assert_kind(beyond_end, RuntimeErrorKind::InvalidBytecode);
}

#[test]
fn conditional_branches_and_stack_value_ops_preserve_expected_values() {
    let cases: [(&[u8], Value); 4] = [
        (&[0x10, 0x31, 0x01, 0x01, 0x12, 7, 0x50], Value::U8(7)),
        (&[0x11, 0x31, 0x01, 0x12, 9, 0x50], Value::U8(9)),
        (&[0x11, 0x32, 0x01, 0x01, 0x12, 7, 0x50], Value::U8(7)),
        (&[0x10, 0x32, 0x01, 0x12, 9, 0x50], Value::U8(9)),
    ];
    for (code, expected) in cases {
        let report = run::<_, 4, 1>(RefusingHal, code).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, expected);
    }

    let over = run::<_, 4, 1>(RefusingHal, &[0x12, 1, 0x12, 2, 0x23, 0x50]).unwrap();
    assert_eq!(over.return_value, Value::U8(1));
    let swapped = run::<_, 4, 1>(RefusingHal, &[0x12, 1, 0x12, 2, 0x22, 0x50]).unwrap();
    assert_eq!(swapped.return_value, Value::U8(1));

    let module = Module {
        flags: 0,
        max_stack: 4,
        code: &[0x15, 0xFE, 0xFF, 0x50],
        const_pool: &[],
    };
    let report = run_module::<_, 4, 1>(RefusingHal, &module).unwrap();
    assert_eq!(report.return_value, Value::I16(-2));
    assert_eq!(RunCursor::default(), RunCursor::new());
}

#[test]
fn module_slice_revalidates_and_resumes_with_each_requested_budget() {
    let module = Module {
        flags: 0,
        max_stack: 4,
        // 0: JUMP +1 (to 3)   2: HALT   3: JUMP -3 (to 2)
        // A slice can only pause after a backward jump, so the module takes
        // one on its way to HALT.
        code: &[0x30, 0x01, 0x00, 0x30, 0xFD],
        const_pool: &[],
    };
    let mut runtime = Runtime::<_, 4, 1>::new(RefusingHal);
    let mut cursor = RunCursor::default();
    let first = runtime
        .run_module_slice(&module, &mut cursor, 1, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(first.status, RunStatus::BudgetExceeded);
    assert_eq!(cursor.ip, 2);
    assert_eq!(first.instructions_executed, 2);
    let second = runtime
        .run_module_slice(&module, &mut cursor, 1, RunEnd::BACKGROUND)
        .unwrap();
    assert_eq!(second.status, RunStatus::Halted);
    assert_eq!(cursor.ip, 3);
    assert_eq!(second.instructions_executed, 3);

    let invalid = Module {
        flags: 0,
        max_stack: 4,
        code: &[0xFF],
        const_pool: &[],
    };
    assert_kind(
        runtime.run_module_slice(&invalid, &mut cursor, 1, RunEnd::BACKGROUND),
        RuntimeErrorKind::ValidationFailed,
    );
    // The cursor was not fresh, so the refused resume ended the run: its
    // cursor is reset and nothing can resume past the refusal (BVM22, "A
    // resumed run refused before it starts").
    assert_eq!(cursor, RunCursor::default());
}

#[test]
fn stack_errors_type_errors_and_gpio_mode_domain_are_fail_closed() {
    for code in [
        &[0x20][..], // DUP on empty
        &[0x21][..], // DROP on empty
        &[0x22][..], // SWAP with fewer than two values
        &[0x23][..], // OVER with fewer than two values
    ] {
        assert_kind(
            run::<_, 4, 2>(RefusingHal, code),
            RuntimeErrorKind::StackUnderflow,
        );
    }

    assert_kind(
        run::<_, 1, 2>(RefusingHal, &[0x10, 0x11]),
        RuntimeErrorKind::StackOverflow,
    );
    assert_kind(
        run::<_, 4, 2>(RefusingHal, &[0x12, 1, 0x31, 0]),
        RuntimeErrorKind::TypeMismatch,
    );
    assert_kind(
        run::<_, 4, 2>(RefusingHal, &[0x10, 0x40, CAP_ADC_READ as u8]),
        RuntimeErrorKind::TypeMismatch,
    );
    assert_kind(
        run::<_, 4, 2>(RefusingHal, &[0x10, 0x40, CAP_RTC_SET as u8]),
        RuntimeErrorKind::TypeMismatch,
    );

    for mode in 0..=u8::MAX {
        let code = [0x12, 7, 0x12, mode, 0x40, CAP_GPIO_OPEN as u8];
        let result = run::<_, 4, 1>(OpeningHal::default(), &code);
        if mode <= 3 {
            assert!(result.is_ok(), "GPIO mode {mode} should be accepted");
        } else {
            assert_eq!(result.unwrap_err().kind, RuntimeErrorKind::TypeMismatch);
        }
    }
}

#[test]
fn module_constant_pool_boundaries_are_checked_before_execution() {
    let pool: [u8; MAX_BYTE_BUFFER_LEN] = core::array::from_fn(|index| index as u8);
    let max_len = MAX_BYTE_BUFFER_LEN as u8;
    let code = [0x16, 0x00, 0x00, max_len, 0x50];
    let module = Module {
        flags: 0,
        max_stack: 4,
        code: &code,
        const_pool: &pool,
    };
    let report = run_module::<_, 4, 1>(RefusingHal, &module).unwrap();
    let Value::Bytes(bytes) = report.return_value else {
        panic!("expected byte buffer return");
    };
    assert_eq!(bytes.as_slice(), &pool);

    let last_byte = [0x16, (MAX_BYTE_BUFFER_LEN - 1) as u8, 0, 1, 0x50];
    let module = Module {
        flags: 0,
        max_stack: 4,
        code: &last_byte,
        const_pool: &pool,
    };
    let report = run_module::<_, 4, 1>(RefusingHal, &module).unwrap();
    assert_eq!(
        report.return_value,
        Value::Bytes(ByteBuffer::from_slice(&[(MAX_BYTE_BUFFER_LEN - 1) as u8]).unwrap())
    );

    for (offset, len) in [
        (MAX_BYTE_BUFFER_LEN as u16, 1),
        (u16::MAX, 1),
        (0, (MAX_BYTE_BUFFER_LEN + 1) as u8),
    ] {
        let code = [0x16, offset as u8, (offset >> 8) as u8, len, 0x50];
        let module = Module {
            flags: 0,
            max_stack: 4,
            code: &code,
            const_pool: &pool,
        };
        assert_kind(
            run_module::<_, 4, 1>(RefusingHal, &module),
            RuntimeErrorKind::ValidationFailed,
        );
    }

    let bad_opcode = Module {
        flags: 0,
        max_stack: 4,
        code: &[0xFF],
        const_pool: &[],
    };
    assert_kind(
        run_module::<_, 4, 1>(RefusingHal, &bad_opcode),
        RuntimeErrorKind::ValidationFailed,
    );
}

#[test]
fn empty_stale_wrong_kind_and_full_handle_tables_return_errors() {
    let empty_handle_code = [0x12, 1, 0x40, CAP_UART_WRITE as u8];
    assert_kind(
        run::<_, 4, 1>(OpeningHal::default(), &empty_handle_code),
        RuntimeErrorKind::StackUnderflow,
    );

    let wrong_kind = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x40, CAP_UART_READ as u8];
    assert_kind(
        run::<_, 4, 1>(OpeningHal::default(), &wrong_kind),
        RuntimeErrorKind::HandleNotFound,
    );

    // DUP preserves a caller-held copy while GPIO_CLOSE consumes the top copy;
    // a later write must reject the now-empty slot.
    let stale = [
        0x12,
        1,
        0x12,
        1,
        0x40,
        CAP_GPIO_OPEN as u8,
        0x20,
        0x40,
        0x04,
        0x11,
        0x40,
        0x02,
    ];
    assert_kind(
        run::<_, 4, 1>(OpeningHal::default(), &stale),
        RuntimeErrorKind::HandleNotFound,
    );

    let capacity = [
        0x12,
        1,
        0x40,
        CAP_I2C_OPEN as u8,
        0x12,
        2,
        0x40,
        CAP_SPI_OPEN as u8,
    ];
    assert_kind(
        run::<_, 4, 1>(OpeningHal::default(), &capacity),
        RuntimeErrorKind::ResourceBusy,
    );

    let reused_generation = [
        0x12,
        1,
        0x14,
        1,
        0,
        0,
        0,
        0x12,
        5,
        0x40,
        CAP_NETWORK_TCP_OPEN as u8,
        0x20,
        0x40,
        CAP_NETWORK_TCP_CLOSE as u8,
        0x12,
        1,
        0x14,
        2,
        0,
        0,
        0,
        0x12,
        6,
        0x40,
        CAP_NETWORK_TCP_OPEN as u8,
        0x21,
        0x12,
        7,
        0x40,
        CAP_NETWORK_TCP_WRITE as u8,
    ];
    assert_kind(
        run::<_, 8, 1>(OpeningHal::default(), &reused_generation),
        RuntimeErrorKind::HandleNotFound,
    );
}

#[test]
fn unsupported_default_hal_methods_map_to_runtime_refusals() {
    // Each case reaches a distinct optional BoardHal default method. A direct
    // result check catches accidental success values and error remapping.
    let cases: [&[u8]; 19] = [
        &[0x12, 1, 0x12, 2, 0x40, CAP_PWM_WRITE as u8],
        &[0x12, 1, 0x40, CAP_ADC_READ as u8],
        &[0x12, 1, 0x12, 2, 0x40, CAP_DAC_WRITE_U12 as u8],
        &[0x40, CAP_RTC_NOW as u8],
        &[0x14, 1, 0, 0, 0, 0x40, CAP_RTC_SET as u8],
        &[0x14, 1, 0, 0, 0, 0x40, CAP_WATCHDOG_CONFIGURE as u8],
        &[0x40, CAP_WATCHDOG_KICK as u8],
        &[0x12, 1, 0x40, CAP_STORAGE_SIZE as u8],
        &[0x12, 1, 0x40, CAP_NETWORK_WIFI_STATUS as u8],
        &[0x12, 1, 0x40, CAP_NETWORK_WIFI_DISCONNECT as u8],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x40,
            CAP_NETWORK_DNS_SET_SERVER as u8,
        ],
        &[0x12, 1, 0x12, 2, 0x12, 3, 0x40, CAP_GPIO_OPEN as u8],
        &[0x12, 1, 0x12, 2, 0x12, 3, 0x40, CAP_I2C_OPEN as u8],
        &[0x12, 1, 0x40, CAP_SPI_OPEN as u8],
        &[0x12, 1, 0x40, CAP_CAN_OPEN as u8],
        &[0x13, 1, 0, 0x40, CAP_TIME_SLEEP_MS as u8],
        &[
            0x14,
            1,
            0,
            0,
            0,
            0x14,
            2,
            0,
            0,
            0,
            0x14,
            3,
            0,
            0,
            0,
            0x40,
            CAP_LED_MATRIX_FRAME as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            53,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            53,
            0x40,
            CAP_NETWORK_UDP_OPEN as u8,
        ],
    ];

    for code in cases {
        assert_kind(
            run::<_, 8, 2>(RefusingHal, code),
            RuntimeErrorKind::UnsupportedMode,
        );
    }

    // The reserved capability is a separate dispatch refusal.
    assert_kind(
        run::<_, 8, 2>(RefusingHal, &[0x40, 0xFF]),
        RuntimeErrorKind::UnsupportedCapability,
    );

    let dns_resolve = [0x12, 1, 0x16, 0, 0, 1, 0x40, CAP_NETWORK_DNS_RESOLVE as u8];
    assert_kind(
        run_module_code::<_, 8, 2>(RefusingHal, &dns_resolve, b"a"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let wifi_associate = [
        0x12,
        1,
        0x16,
        0,
        0,
        1,
        0x16,
        1,
        0,
        1,
        0x40,
        CAP_NETWORK_WIFI_ASSOCIATE as u8,
    ];
    assert_kind(
        run_module_code::<_, 8, 2>(RefusingHal, &wifi_associate, b"sp"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let storage_read = [0x12, 1, 0x12, 2, 0x12, 1, 0x40, CAP_STORAGE_READ as u8];
    assert_kind(
        run::<_, 8, 2>(RefusingHal, &storage_read),
        RuntimeErrorKind::UnsupportedMode,
    );
    let storage_write = [
        0x12,
        1,
        0x12,
        2,
        0x16,
        0,
        0,
        1,
        0x40,
        CAP_STORAGE_WRITE as u8,
    ];
    assert_kind(
        run_module_code::<_, 8, 2>(RefusingHal, &storage_write, b"x"),
        RuntimeErrorKind::UnsupportedMode,
    );

    // DNS_QUERY builds a pure wire-format query and does not require a HAL
    // method. Check exact bytes against the protocol's independent constants.
    let dns_query = [
        0x13,
        0x34,
        0x12,
        0x16,
        0,
        0,
        3,
        0x40,
        CAP_NETWORK_DNS_QUERY as u8,
        0x50,
    ];
    let report = run_module_code::<_, 8, 2>(RefusingHal, &dns_query, b"a.b").unwrap();
    let expected = [
        0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, b'a', 0x01,
        b'b', 0x00, 0x00, 0x01, 0x00, 0x01,
    ];
    assert_eq!(
        report.return_value,
        Value::Bytes(ByteBuffer::from_slice(&expected).unwrap())
    );

    for hostname in [b"".as_slice(), b".a", b"a..b", &[b'a'; 64], &[b'a'; 254]] {
        let len = hostname.len() as u8;
        let query = [0x12, 1, 0x16, 0, 0, len, 0x40, CAP_NETWORK_DNS_QUERY as u8];
        let result = run_module_code::<_, 8, 2>(RefusingHal, &query, hostname);
        let expected = if hostname.len() > 63 {
            RuntimeErrorKind::ValidationFailed
        } else {
            RuntimeErrorKind::InvalidBytecode
        };
        assert_eq!(
            result.unwrap_err().kind,
            expected,
            "hostname length {}",
            hostname.len()
        );
    }
}

#[test]
fn opened_handles_reach_default_io_refusals_without_success_values() {
    let cases: [&[u8]; 14] = [
        &[
            0x12,
            1,
            0x40,
            CAP_I2C_OPEN as u8,
            0x12,
            4,
            0x12,
            5,
            0x40,
            CAP_I2C_WRITE_U8 as u8,
        ],
        &[
            0x12,
            1,
            0x40,
            CAP_I2C_OPEN as u8,
            0x12,
            4,
            0x40,
            CAP_I2C_READ_U8 as u8,
        ],
        &[
            0x12,
            1,
            0x40,
            CAP_I2C_OPEN as u8,
            0x12,
            4,
            0x12,
            5,
            0x40,
            CAP_I2C_READ as u8,
        ],
        &[
            0x12,
            1,
            0x40,
            CAP_UART_OPEN as u8,
            0x12,
            5,
            0x40,
            CAP_UART_WRITE as u8,
        ],
        &[
            0x12,
            1,
            0x40,
            CAP_UART_OPEN as u8,
            0x40,
            CAP_UART_READ as u8,
        ],
        &[
            0x12,
            1,
            0x40,
            CAP_CAN_OPEN as u8,
            0x12,
            5,
            0x40,
            CAP_CAN_WRITE as u8,
        ],
        &[0x12, 1, 0x40, CAP_CAN_OPEN as u8, 0x40, CAP_CAN_READ as u8],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x12,
            5,
            0x40,
            CAP_NETWORK_TCP_WRITE as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x40,
            CAP_NETWORK_TCP_READ as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x40,
            CAP_NETWORK_TCP_CONNECTED as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x40,
            CAP_NETWORK_TCP_AVAILABLE as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_UDP_OPEN as u8,
            0x12,
            5,
            0x40,
            CAP_NETWORK_UDP_WRITE as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_UDP_OPEN as u8,
            0x40,
            CAP_NETWORK_UDP_READ as u8,
        ],
        &[
            0x12,
            1,
            0x14,
            1,
            0,
            0,
            0,
            0x12,
            5,
            0x40,
            CAP_NETWORK_UDP_OPEN as u8,
            0x40,
            CAP_NETWORK_UDP_AVAILABLE as u8,
        ],
    ];

    for code in cases {
        assert_kind(
            run::<_, 12, 4>(OpeningHal::default(), code),
            RuntimeErrorKind::UnsupportedMode,
        );
    }

    let i2c_write = [
        0x12,
        1,
        0x40,
        CAP_I2C_OPEN as u8,
        0x12,
        4,
        0x16,
        0,
        0,
        1,
        0x40,
        CAP_I2C_WRITE as u8,
    ];
    assert_kind(
        run_module_code::<_, 12, 4>(OpeningHal::default(), &i2c_write, b"x"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let i2c_transfer = [
        0x12,
        1,
        0x40,
        CAP_I2C_OPEN as u8,
        0x12,
        4,
        0x16,
        0,
        0,
        1,
        0x12,
        1,
        0x40,
        CAP_I2C_TRANSFER as u8,
    ];
    assert_kind(
        run_module_code::<_, 12, 4>(OpeningHal::default(), &i2c_transfer, b"x"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let spi_transfer = [
        0x12,
        1,
        0x40,
        CAP_SPI_OPEN as u8,
        0x12,
        4,
        0x16,
        0,
        0,
        1,
        0x12,
        1,
        0x40,
        CAP_SPI_TRANSFER as u8,
    ];
    assert_kind(
        run_module_code::<_, 12, 4>(OpeningHal::default(), &spi_transfer, b"x"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let udp_write_bytes = [
        0x12,
        1,
        0x14,
        1,
        0,
        0,
        0,
        0x12,
        5,
        0x40,
        CAP_NETWORK_UDP_OPEN as u8,
        0x16,
        0,
        0,
        1,
        0x40,
        CAP_NETWORK_UDP_WRITE_BYTES as u8,
    ];
    assert_kind(
        run_module_code::<_, 12, 4>(OpeningHal::default(), &udp_write_bytes, b"x"),
        RuntimeErrorKind::UnsupportedMode,
    );

    let udp_read_bytes = [
        0x12,
        1,
        0x14,
        1,
        0,
        0,
        0,
        0x12,
        5,
        0x40,
        CAP_NETWORK_UDP_OPEN as u8,
        0x12,
        1,
        0x40,
        CAP_NETWORK_UDP_READ_BYTES as u8,
    ];
    assert_kind(
        run::<_, 12, 4>(OpeningHal::default(), &udp_read_bytes),
        RuntimeErrorKind::UnsupportedMode,
    );

    let udp_close = [
        0x12,
        1,
        0x14,
        1,
        0,
        0,
        0,
        0x12,
        5,
        0x40,
        CAP_NETWORK_UDP_OPEN as u8,
        0x40,
        CAP_NETWORK_UDP_CLOSE as u8,
    ];
    // With a board that refuses the close, the program's own close fails,
    // and so does the release that follows the fault: the socket is still
    // held, and the answer says so (BVM22, "When release fails").
    let refusing = || OpeningHal {
        refuse_udp_close: true,
        ..OpeningHal::default()
    };
    let mut vm = Runtime::<OpeningHal, 12, 4>::new(refusing());
    let error = vm.run_code(&udp_close, 512).unwrap_err();
    assert_eq!(
        (error.kind, error.ip),
        (RuntimeErrorKind::CleanupFailed, 11)
    );
    assert!(vm.cleanup_pending() && vm.holds_resources());
    assert_kind(vm.run_code(&[0x00], 1), RuntimeErrorKind::CleanupPending);
    // A board that closes it: the program's close succeeds.
    assert_eq!(
        run::<_, 12, 4>(OpeningHal::default(), &udp_close)
            .unwrap()
            .open_handles,
        0
    );
}

/// A HAL whose abilities the test chooses; nothing else is called.
struct AbilityHal(CapabilitySet);

impl BoardHal for AbilityHal {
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
        self.0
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

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

#[test]
fn admitted_slice_revalidates_only_when_the_capabilities_changed() {
    // `max_stack: 0` fails validation yet `HALT` executes harmlessly, so the
    // outcome shows whether validation ran.
    let module = Module {
        flags: 0,
        max_stack: 0,
        code: &[0x00],
        const_pool: &[],
    };
    let admitted_for = CapabilitySet::blink_mvp();
    let mut runtime: Runtime<AbilityHal, 4, 1> = Runtime::new(AbilityHal(admitted_for));

    let report = runtime
        .run_admitted_module_slice(
            &module,
            admitted_for,
            &mut RunCursor::new(),
            8,
            RunEnd::BACKGROUND,
        )
        .unwrap();
    assert_eq!(report.status, RunStatus::Halted);

    runtime.hal_mut().0 = CapabilitySet::empty();
    let error = runtime
        .run_admitted_module_slice(
            &module,
            admitted_for,
            &mut RunCursor::new(),
            8,
            RunEnd::BACKGROUND,
        )
        .unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::ValidationFailed);

    // The checked entry point is unchanged.
    let error = runtime
        .run_module_slice(&module, &mut RunCursor::new(), 8, RunEnd::BACKGROUND)
        .unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::ValidationFailed);
}
