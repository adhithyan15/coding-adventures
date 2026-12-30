//! # Existing Button source reaches the Button operation contract
use mosaic_button_host::{ButtonSource, PresentationKind};

const MIL: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mil");
const MLL: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mll");
const LIGHT: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.light.msl");

#[test]
fn authored_model_layout_and_branded_style_compile_without_a_backend_case() {
    let source = ButtonSource::compile(MIL, MLL, Some(LIGHT)).unwrap();
    assert_eq!(source.component(), "Button");
    assert_eq!(source.emit_name(), "onClick");
    assert!(source.variant_values().contains(&"primary".to_string()));
    assert!(source.size_values().contains(&"lg".to_string()));
    assert_eq!(source.presentation(), PresentationKind::Styled);
}

#[test]
fn nonstandard_emit_is_carried_from_model_through_hostbutton_layout() {
    let mil = MIL.replace("emit onClick ;", "emit onSave ;");
    let mll = MLL.replace("emit: onClick", "emit: onSave");
    let source = ButtonSource::compile(&mil, &mll, None).unwrap();
    assert_eq!(source.emit_name(), "onSave");
}

#[test]
fn mismatched_emit_and_extra_operation_are_refused_before_mount() {
    let bad_emit = MLL.replace("emit: onClick", "emit: onSave");
    assert!(ButtonSource::compile(MIL, &bad_emit, None).is_err());
    let extra = MLL.replace(
        "onClick : emit: onClick",
        "onClick : emit: onClick, mystery : true",
    );
    assert!(ButtonSource::compile(MIL, &extra, None).is_err());
    let child = MLL.replace("  )\n}", "  ) { Text (content: \"child\") }\n}");
    assert!(ButtonSource::compile(MIL, &child, None).is_err());
}

#[test]
fn source_that_points_at_unresolved_wrapper_is_not_synthesized_as_hostbutton() {
    let wrapper = MLL.replace("HostButton [ button ]", "pkg::elsewhere::Button [ button ]");
    assert!(ButtonSource::compile(MIL, &wrapper, None).is_err());
}

#[test]
fn native_default_and_renamed_outer_component_use_the_same_hostbutton_path() {
    let source = ButtonSource::compile(MIL, MLL, None).unwrap();
    assert_eq!(source.presentation(), PresentationKind::NativeDefault);
    let mil = MIL.replace("component Button", "component NativeDefaultButton");
    let mll = MLL.replace("layout Button", "layout NativeDefaultButton");
    let native_default = ButtonSource::compile(&mil, &mll, None).unwrap();
    assert_eq!(native_default.component(), "NativeDefaultButton");
}

#[test]
fn unknown_model_slot_is_rejected_instead_of_being_silently_ignored() {
    let mil = MIL.replace(
        "  emit onClick ;",
        "  slot alternate-action : text ;\n  emit onClick ;",
    );
    assert!(ButtonSource::compile(&mil, MLL, None).is_err());
}

#[test]
fn literal_layout_axis_binding_is_rejected_when_the_host_would_ignore_it() {
    let literal = MLL.replace(
        "label : slot: label ,",
        "label : slot: label , variant : primary ,",
    );
    assert!(ButtonSource::compile(MIL, &literal, None).is_err());
}
