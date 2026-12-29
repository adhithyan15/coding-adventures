use board_vm_browser::{BrowserBoard, DemoEvent, MAX_INSTRUCTION_BUDGET, MAX_TRACE_RECORDS};
use board_vm_protocol::RunStatus;
use board_vm_runtime::{GpioMode, Level};

const ORACLE_MAX_BUDGET: u16 = 1_000;
const ORACLE_TRACE_PREFIX: usize = 24;

/// The first check point at or past `budget`: the sleeps return 5 and 10
/// instructions into each 11-instruction lap, and the lap ends with its jump.
fn expected_count(budget: u16) -> u32 {
    (0..)
        .flat_map(|lap| [5, 10, 11].map(|at| 3 + 11 * lap + at))
        .find(|&stop| stop >= u32::from(budget))
        .expect("the laps go on")
}

fn expected_events(budget: u16) -> (Vec<DemoEvent>, u32) {
    let mut events = Vec::new();
    let mut sleep_total_ms = 0;
    events.push(DemoEvent::GpioOpen {
        pin: 13,
        mode: GpioMode::Output,
    });
    for phase in 0..expected_count(budget) as usize - 3 {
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

        assert_eq!(report.instructions_executed, expected_count(budget));
        assert_eq!(report.run_status, RunStatus::Running);
        assert_eq!(report.stop_status, RunStatus::Stopped);
        assert_eq!(report.stop_open_handles, 0);
        assert_eq!(report.virtual_elapsed_delta_ms, sleep_total_ms);
        assert_eq!(report.gpio_close_events, 1);
        assert_eq!(report.events, expected[..shown], "budget={budget}");
        assert_eq!(report.omitted_event_count, expected.len() - shown);
    }

    board.reset().unwrap();
    let after_reset = board.run_blink(3).unwrap();
    assert_eq!(after_reset.virtual_elapsed_delta_ms, 250);
    assert_eq!(after_reset.gpio_close_events, 1);
}

#[test]
fn public_invalid_budgets_leave_the_session_usable_through_run_and_reset() {
    let mut board = BrowserBoard::new().unwrap();

    for budget in [0, 1_001, u16::MAX] {
        assert_eq!(
            board.run_blink(budget),
            Err(board_vm_browser::DemoError::InvalidInstructionBudget),
            "budget={budget}"
        );
    }

    let first = board.run_blink(1).unwrap();
    let (expected_first_events, expected_first_elapsed) = expected_events(1);
    assert_eq!(first.instructions_executed, 8);
    assert_eq!(first.run_status, RunStatus::Running);
    assert_eq!(first.stop_status, RunStatus::Stopped);
    assert_eq!(first.stop_open_handles, 0);
    assert_eq!(first.virtual_elapsed_delta_ms, expected_first_elapsed);
    assert_eq!(first.gpio_close_events, 1);
    assert_eq!(first.events, expected_first_events);
    assert_eq!(first.omitted_event_count, 0);

    board.reset().unwrap();

    let after_reset = board.run_blink(3).unwrap();
    let (expected_reset_events, expected_reset_elapsed) = expected_events(3);
    assert_eq!(after_reset.instructions_executed, 8);
    assert_eq!(after_reset.run_status, RunStatus::Running);
    assert_eq!(after_reset.stop_status, RunStatus::Stopped);
    assert_eq!(after_reset.stop_open_handles, 0);
    assert_eq!(after_reset.virtual_elapsed_delta_ms, expected_reset_elapsed);
    assert_eq!(after_reset.gpio_close_events, 1);
    assert_eq!(after_reset.events, expected_reset_events);
    assert_eq!(after_reset.omitted_event_count, 0);
}
