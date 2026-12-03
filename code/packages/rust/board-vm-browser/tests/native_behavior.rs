use board_vm_browser::{BrowserBoard, DemoEvent, MAX_INSTRUCTION_BUDGET, MAX_TRACE_RECORDS};
use board_vm_protocol::RunStatus;
use board_vm_runtime::{GpioMode, Level};

const ORACLE_MAX_BUDGET: u16 = 1_000;
const ORACLE_TRACE_PREFIX: usize = 24;

fn expected_events(budget: u16) -> (Vec<DemoEvent>, u32) {
    let mut events = Vec::new();
    let mut sleep_total_ms = 0;
    if budget < 3 {
        return (events, sleep_total_ms);
    }

    events.push(DemoEvent::GpioOpen {
        pin: 13,
        mode: GpioMode::Output,
    });
    for phase in 0..usize::from(budget - 3) {
        match phase % 11 {
            2 => events.push(DemoEvent::GpioWrite {
                pin: 13,
                level: Level::High,
            }),
            4 => {
                events.push(DemoEvent::SleepMs(250));
                sleep_total_ms += 250;
            }
            7 => events.push(DemoEvent::GpioWrite {
                pin: 13,
                level: Level::Low,
            }),
            9 => {
                events.push(DemoEvent::SleepMs(250));
                sleep_total_ms += 250;
            }
            _ => {}
        }
    }
    events.push(DemoEvent::GpioClose { pin: 13 });
    (events, sleep_total_ms)
}

#[test]
fn public_adapter_matches_independent_oracle_for_every_allowed_budget() {
    assert_eq!(MAX_INSTRUCTION_BUDGET, ORACLE_MAX_BUDGET);
    assert_eq!(MAX_TRACE_RECORDS, ORACLE_TRACE_PREFIX);
    let mut board = BrowserBoard::new().unwrap();

    for budget in 1..=1_000 {
        let report = board.run_blink(budget).unwrap();
        let (expected, sleep_total_ms) = expected_events(budget);
        let shown = expected.len().min(ORACLE_TRACE_PREFIX);

        assert_eq!(report.instructions_executed, u32::from(budget));
        assert_eq!(report.run_status, RunStatus::Running);
        assert_eq!(report.stop_status, RunStatus::Stopped);
        assert_eq!(report.stop_open_handles, 0);
        assert_eq!(report.virtual_elapsed_delta_ms, sleep_total_ms);
        assert_eq!(report.gpio_close_events, u8::from(budget >= 3));
        assert_eq!(report.events, expected[..shown], "budget={budget}");
        assert_eq!(report.omitted_event_count, expected.len() - shown);
    }

    board.reset().unwrap();
    let after_reset = board.run_blink(3).unwrap();
    assert_eq!(after_reset.virtual_elapsed_delta_ms, 0);
    assert_eq!(after_reset.gpio_close_events, 1);
}
