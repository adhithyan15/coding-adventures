//! `output`, `meter` and `progress`: HTML's value normalization rules.

mod common;
use browser_form_controls::*;
use common::*;

fn first(source: &str) -> LiveValueState {
    model(source).live_value_states().remove(0)
}

fn problems(state: &LiveValueState) -> Vec<&'static str> {
    codes(&state.diagnostics)
}

/// Meter: max is at least min, and every other value is clamped into range.
#[test]
fn meter_clamping() {
    let state = first("<meter min=10 max=5 value=99 low=-1 high=50 optimum=80></meter>");
    assert_eq!(
        (
            state.minimum,
            state.maximum,
            state.value,
            state.low,
            state.high,
            state.optimum
        ),
        (
            Some(10.0),
            Some(10.0),
            Some(10.0),
            Some(10.0),
            Some(10.0),
            Some(10.0)
        )
    );
    assert_eq!(state.position, None);
    assert_eq!(problems(&state), ["invalid-meter-range"]);
    let default = first("<meter></meter>");
    assert_eq!(
        (
            default.minimum,
            default.maximum,
            default.value,
            default.optimum
        ),
        (Some(0.0), Some(1.0), Some(0.0), Some(0.5))
    );
    let inverted = first("<meter min=0 max=10 low=6 high=4 value=5></meter>");
    assert_eq!((inverted.low, inverted.high), (Some(6.0), Some(6.0)));
    assert_eq!(problems(&inverted), ["invalid-meter-threshold-order"]);
}

/// The region of a meter value depends on where the optimum lies.
#[test]
fn meter_regions() {
    use MeterValueRegion::*;
    let region = |optimum: u32, value: u32| {
        first(&format!(
            "<meter max=10 low=3 high=7 optimum={optimum} value={value}></meter>"
        ))
        .meter_region
        .unwrap()
    };
    for (optimum, expected) in [
        (1, [Optimum, Optimum, Suboptimal, Suboptimal, EvenLessGood]),
        (9, [EvenLessGood, Suboptimal, Suboptimal, Optimum, Optimum]),
        (5, [Suboptimal, Optimum, Optimum, Optimum, Suboptimal]),
    ] {
        let found = [1, 3, 5, 7, 9].map(|value| region(optimum, value));
        assert_eq!(found, expected, "optimum={optimum}");
    }
    assert_eq!(Optimum.as_str(), "optimum");
    assert_eq!(Suboptimal.as_str(), "suboptimal");
    assert_eq!(EvenLessGood.as_str(), "even-less-good");
}

/// Malformed numbers are reported and treated as absent.
#[test]
fn malformed_attributes() {
    let state = first("<meter min=a max=b low=c high=d optimum=inf value=e></meter>");
    assert_eq!(
        problems(&state),
        [
            "invalid-meter-value",
            "invalid-minimum",
            "invalid-maximum",
            "invalid-low",
            "invalid-high",
            "invalid-optimum",
        ]
    );
    assert_eq!(state.value_text, "0 of 1");
    let progress = first("<progress max=0 value=oops></progress>");
    assert_eq!(
        problems(&progress),
        ["invalid-progress-value", "non-positive-progress-maximum"]
    );
    assert_eq!((progress.value, progress.maximum), (Some(0.0), Some(1.0)));
}

/// Progress without `value` is indeterminate; with one it is clamped into
/// `0..=max`. Script can move between the two.
#[test]
fn progress() {
    let mut model = model("<progress id=p max=4>fallback</progress><progress value=9></progress>");
    let [unknown, over] = [0, 1].map(|index| model.live_value_states()[index].clone());
    assert!(unknown.indeterminate);
    assert_eq!(
        (unknown.value, unknown.position, unknown.value_text.as_str()),
        (None, None, "indeterminate")
    );
    assert_eq!((over.value, over.position), (Some(1.0), Some(1.0)));
    assert_eq!(
        model.set_live_value(&unknown.key, Some("1")),
        Some(ControlEffect::LiveValueChanged {
            key: unknown.key.clone(),
            value: "1 of 4".into()
        })
    );
    assert_eq!(model.set_live_value(&unknown.key, Some("1")), None);
    model.set_live_value(&unknown.key, None);
    assert!(model.live_value_state(&unknown.key).unwrap().indeterminate);
    assert_eq!(model.set_live_value("nope", None), None);
    assert_eq!(model.live_value_state("nope"), None);
}

/// An output shows its text; `None` restores the authored fallback. A
/// calculation sees the current values of the controls named by `for`.
#[test]
fn output() {
    let mut model =
        model("<input id=a value=2><output id=o for='a missing'>none</output><meter id=m></meter>");
    let [output, meter] = [0, 1].map(|index| model.live_value_states()[index].clone());
    assert_eq!(output.text, "none");
    assert_eq!(problems(&output), ["unresolved-output-dependency"]);
    assert_eq!(
        model.output_dependencies(&output.key),
        vec![
            OutputDependencyValue {
                id: "a".into(),
                key: Some(key(&model, "a")),
                value: "2".into()
            },
            OutputDependencyValue {
                id: "missing".into(),
                key: None,
                value: String::new()
            },
        ]
    );
    assert!(model.output_dependencies("nope").is_empty());
    assert_eq!(
        model.recalculate_output(&output.key, |deps| format!("got {}", deps[0].value)),
        Some(ControlEffect::LiveValueChanged {
            key: output.key.clone(),
            value: "got 2".into()
        })
    );
    model.set_live_value(&output.key, None);
    assert_eq!(model.live_value_state(&output.key).unwrap().text, "none");
    assert_eq!(
        model.recalculate_output(&meter.key, |_| String::new()),
        None
    );
    assert_eq!(model.recalculate_output("nope", |_| String::new()), None);
    assert!(model
        .live_value_state(&meter.key)
        .unwrap()
        .dependencies
        .is_empty());
}

/// Resolved dependencies add no diagnostic.
#[test]
fn a_resolved_output() {
    let model = model("<input id=a><output for=a></output>");
    let state = model.live_value_states().remove(0);
    assert!(state.diagnostics.is_empty());
    assert!(model
        .live_value_state(&state.key)
        .unwrap()
        .diagnostics
        .is_empty());
}

/// The host projection names the kind and writes absent values as null.
#[test]
fn host_json() {
    let model = model(
        "<input id=a value=1><meter id=m title=t aria-label=L aria-describedby=d value=1></meter>\
         <span id=d>Desc</span><output id=o for='a gone'>x</output><progress></progress>",
    );
    let json = model.live_value_states_host_json();
    let key = |index: usize| model.live_value_states()[index].key.clone();
    assert_eq!(
        json,
        format!(
            "[{{\"key\":\"{}\",\"kind\":\"meter\",\"text\":\"1\",\"value\":1,\"minimum\":0,\
             \"maximum\":1,\"low\":0,\"high\":1,\"optimum\":0.5,\"position\":1,\
             \"indeterminate\":false,\"meterRegion\":\"optimum\",\"accessibleName\":\"L\",\
             \"accessibleDescription\":\"Desc\",\"valueText\":\"1 of 1\",\"dependencies\":[],\
             \"diagnostics\":[]}},\
             {{\"key\":\"{}\",\"kind\":\"output\",\"text\":\"x\",\"value\":null,\"minimum\":null,\
             \"maximum\":null,\"low\":null,\"high\":null,\"optimum\":null,\"position\":null,\
             \"indeterminate\":false,\"meterRegion\":null,\"accessibleName\":null,\
             \"accessibleDescription\":null,\"valueText\":\"x\",\"dependencies\":\
             [{{\"id\":\"a\",\"key\":\"{}\",\"value\":\"1\"}},\
             {{\"id\":\"gone\",\"key\":null,\"value\":\"\"}}],\"diagnostics\":\
             [{{\"code\":\"unresolved-output-dependency\",\
             \"message\":\"output dependency does not resolve to a form control\"}}]}},\
             {{\"key\":\"{}\",\"kind\":\"progress\",\"text\":\"\",\"value\":null,\"minimum\":0,\
             \"maximum\":1,\"low\":null,\"high\":null,\"optimum\":null,\"position\":null,\
             \"indeterminate\":true,\"meterRegion\":null,\"accessibleName\":null,\
             \"accessibleDescription\":null,\"valueText\":\"indeterminate\",\"dependencies\":[],\
             \"diagnostics\":[]}}]",
            key(0),
            key(1),
            self::common::key(&model, "a"),
            key(2),
        )
    );
}
