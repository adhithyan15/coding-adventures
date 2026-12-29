use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn read(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn read_package_file(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn assert_native_bridge_uses_shared_codec(name: &str, path: &str) {
    let bridge = read_package_file(path);
    assert!(
        bridge.contains("BrowserChromeEvent::from_mosaic_event"),
        "{name} must decode events through browser core"
    );
    assert!(
        bridge.contains("browser_bridge_response_json"),
        "{name} must serialize responses through browser core"
    );
}

#[test]
fn venture_chrome_sources_compile_with_matching_theme_topology() {
    let interface =
        mosmodel_compiler::compile(&read("VentureChrome.mil")).expect("compile interface");
    let layout =
        moslayout_compiler::compile(&read("VentureChrome.mll"), Some(&interface.descriptor_json))
            .expect("compile layout");
    let light = mosstyle_compiler::compile(
        &read("VentureChrome.light.msl"),
        Some(&layout.part_map_json),
    )
    .expect("compile light theme");
    let dark =
        mosstyle_compiler::compile(&read("VentureChrome.dark.msl"), Some(&layout.part_map_json))
            .expect("compile dark theme");

    assert_eq!(interface.component.component, "VentureChrome");
    assert_eq!(layout.def.component_name, "VentureChrome");
    assert_eq!(light.def.component_name, "VentureChrome");
    assert_eq!(dark.def.component_name, "VentureChrome");

    let topology = |style: &mosstyle_compiler::StyleDef| {
        style
            .parts
            .iter()
            .map(|part| {
                let mut states: Vec<_> = part
                    .states
                    .iter()
                    .map(|state| state.state.clone())
                    .collect();
                states.sort_unstable();
                (part.name.clone(), states)
            })
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(topology(&light.def), topology(&dark.def));
}

#[test]
fn interface_and_manifest_pin_the_browser_chrome_contract() {
    let interface =
        mosmodel_compiler::compile(&read("VentureChrome.mil")).expect("compile interface");
    let slots: Vec<_> = interface
        .component
        .slots
        .iter()
        .map(|slot| slot.name.as_str())
        .collect();
    assert_eq!(
        &slots[..venture_browser_core::VENTURE_CHROME_SLOT_NAMES.len()],
        venture_browser_core::VENTURE_CHROME_SLOT_NAMES
    );
    assert_eq!(
        slots.last().copied(),
        Some(venture_browser_core::VENTURE_CHROME_HOST_SURFACE_SLOT_NAME)
    );
    assert!(matches!(
        interface.component.slots.last().map(|slot| &slot.r#type),
        Some(mosmodel_compiler::SlotType::Node)
    ));
    let events: Vec<_> = interface
        .component
        .emits
        .iter()
        .map(|event| event.name.as_str())
        .collect();
    assert_eq!(events, venture_browser_core::VENTURE_CHROME_EVENT_NAMES);

    let manifest =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("mosaic-package.toml"))
            .expect("read manifest");
    let package = mosaic_package_manifest::parse(&manifest).expect("parse manifest");
    assert_eq!(package.package.name, "venture-browser");
    assert_eq!(package.components.exports, ["VentureChrome"]);
    assert_eq!(package.host_assets.files.len(), 15);
    assert_eq!(package.host_assets.files[0].backend, "swiftui");
    assert_eq!(
        package.host_assets.files[0].target,
        "Sources/App/MosaicHost.swift"
    );
    assert_eq!(package.host_assets.files[1].backend, "xaml");
    assert_eq!(
        package.host_assets.files[1].source,
        "host/xaml/MosaicHost.cs"
    );
    assert_eq!(package.host_assets.files[1].target, "MosaicHost.cs");
    assert_eq!(package.host_assets.files[2].backend, "flutter");
    assert_eq!(
        package.host_assets.files[2].source,
        "host/flutter/mosaic_host.dart"
    );
    assert_eq!(package.host_assets.files[2].target, "lib/mosaic_host.dart");
    assert_eq!(package.host_assets.files[3].backend, "flutter");
    assert_eq!(
        package.host_assets.files[3].source,
        "host/flutter/venture_chrome_interaction_test.dart"
    );
    assert_eq!(
        package.host_assets.files[3].target,
        "test/venture_chrome_interaction_test.dart"
    );
    assert_eq!(package.host_assets.files[4].backend, "qt");
    assert_eq!(
        package.host_assets.files[4].source,
        "host/qt/MosaicHost.cpp"
    );
    assert_eq!(package.host_assets.files[4].target, "MosaicHost.cpp");
    assert_eq!(package.host_assets.files[5].backend, "qt");
    assert_eq!(package.host_assets.files[5].source, "host/qt/MosaicHost.h");
    assert_eq!(package.host_assets.files[5].target, "MosaicHost.h");
    assert_eq!(package.host_assets.files[6].backend, "qt");
    assert_eq!(
        package.host_assets.files[6].source,
        "host/qt/tst_venture_chrome.qml"
    );
    assert_eq!(
        package.host_assets.files[6].target,
        "test/tst_venture_chrome.qml"
    );
    assert_eq!(package.host_assets.files[7].backend, "compose");
    assert_eq!(
        package.host_assets.files[7].source,
        "host/compose/MosaicHost.kt"
    );
    assert_eq!(
        package.host_assets.files[7].target,
        "src/main/kotlin/MosaicHost.kt"
    );
    assert_eq!(package.host_assets.files[8].backend, "compose");
    assert_eq!(
        package.host_assets.files[8].source,
        "host/compose/VentureChromeInteractionTest.kt"
    );
    assert_eq!(
        package.host_assets.files[8].target,
        "src/test/kotlin/VentureChromeInteractionTest.kt"
    );
    for index in [9, 10] {
        assert_eq!(
            package.host_assets.files[index].source,
            "host/react/VentureChromeInteraction.test.tsx"
        );
        assert_eq!(
            package.host_assets.files[index].target,
            "src/VentureChromeInteraction.test.tsx"
        );
    }
    assert_eq!(package.host_assets.files[9].backend, "react");
    assert_eq!(package.host_assets.files[10].backend, "electron");
    for index in [11, 13] {
        assert_eq!(
            package.host_assets.files[index].source,
            "host/web/package.json"
        );
        assert_eq!(package.host_assets.files[index].target, "package.json");
    }
    for index in [12, 14] {
        assert_eq!(
            package.host_assets.files[index].source,
            "host/web/VentureChromeInteraction.test.js"
        );
        assert_eq!(
            package.host_assets.files[index].target,
            "test/VentureChromeInteraction.test.js"
        );
    }
    assert_eq!(package.host_assets.files[11].backend, "html");
    assert_eq!(package.host_assets.files[12].backend, "html");
    assert_eq!(package.host_assets.files[13].backend, "webcomponent");
    assert_eq!(package.host_assets.files[14].backend, "webcomponent");

    let host = read_package_file("host/swiftui/MosaicHost.swift");
    for symbol in [
        "venture_browser_macos_apply_props",
        "venture_browser_macos_handle_event",
        "venture_browser_macos_render",
        "venture_browser_macos_scroll",
        "venture_browser_macos_scroll_command",
        "venture_browser_macos_control_key",
        "venture_browser_macos_access_key",
        "venture_browser_macos_control_text",
        "venture_browser_macos_control_copy",
        "venture_browser_macos_control_cut",
        "venture_browser_macos_control_paste",
        "venture_browser_macos_caret_tick",
        "venture_browser_macos_ime_candidate_rect",
        "venture_browser_macos_scroll_metrics",
        "venture_browser_macos_scroll_to",
        "venture_browser_macos_activate_link",
        "venture_browser_macos_update_hover",
        "venture_browser_macos_resize",
        "setPropsChangedHandler",
        "propsChangedHandler?()",
        "host?.resize(width: bounds.width, height: bounds.height)",
        "override func keyDown",
        "host?.controlKey",
        "host?.accessKey",
        "host?.controlText",
        "performNativeSurfaceWheel",
        "performNativeAddressCommit",
        "\"addressCommit\": \"native-return\"",
        "focusNativeSurface",
        "\"surfaceFocus\": \"native\"",
        "\"surfaceWheel\": \"scroll\"",
        "\"surfaceScrollbar\": \"native-projection\"",
        "NSScroller",
        "runScrollbarAcceptance",
        "performNativeSurfaceClick",
        "lastSurfaceHistoryEvent",
        "\"surfaceHistory\": \"back-forward\"",
        "\"surfaceHover\": \"status-and-cursor\"",
        "override func mouseMoved",
        "NSCursor.pointingHand.set()",
        "performNativeSurfaceResize",
        "\"surfaceResize\": \"native-reflow\"",
        "lastSurfaceRenderSize",
        "\"surfaceRepaint\": \"resized-frame\"",
        "initial native disabled navigation control dispatched",
        "failed navigation did not preserve the shared browser transaction",
        "\"failedNavigation\": \"transaction-retained\"",
        "native disabled Forward button dispatched",
        "native disabled Back button dispatched",
        "\"navigationState\": \"native-disabled-transitions\"",
        "navigateHistory(eventName:",
        "VENTURE_BROWSER_ACCEPTANCE_PATH",
        "\"backend\": \"swiftui\"",
    ] {
        assert!(host.contains(symbol), "SwiftUI host omits {symbol}");
    }

    let host = read_package_file("host/xaml/MosaicHost.cs");
    for symbol in [
        "venture_browser_windows_apply_props",
        "venture_browser_windows_handle_event",
        "venture_browser_windows_render_bgra",
        "venture_browser_windows_scroll",
        "venture_browser_windows_scroll_command",
        "venture_browser_windows_control_key",
        "venture_browser_windows_access_key",
        "venture_browser_windows_control_text",
        "venture_browser_windows_control_copy",
        "venture_browser_windows_control_cut",
        "venture_browser_windows_control_paste",
        "venture_browser_windows_caret_tick",
        "venture_browser_windows_ime_candidate_rect",
        "venture_browser_windows_scroll_metrics",
        "venture_browser_windows_scroll_to",
        "venture_browser_windows_activate_link",
        "venture_browser_windows_update_hover",
        "venture_browser_windows_resize",
        "WriteableBitmap",
        "component.ContentSurface",
        "SizeChanged += OnSizeChanged",
        "Native.Resize(browser, e.NewSize.Width, e.NewSize.Height)",
        "private void OnKeyDown",
        "CharacterReceived += OnCharacterReceived",
        "Native.ControlKey",
        "Native.AccessKey",
        "Native.ControlText",
        "RunFocusAcceptance",
        "CommitAddressWithEnter",
        "GetFocus()",
        "PostMessage(",
        "addressCommit = \"native-return\"",
        "FocusState != Microsoft.UI.Xaml.FocusState.Unfocused",
        "surfaceFocus = \"native\"",
        "RunWheelAcceptance",
        "ScrollByWheelDelta",
        "surfaceWheel = \"scroll\"",
        "surfaceScrollbar = \"native-projection\"",
        "RunScrollbarAcceptance",
        "ScrollBar",
        "RunHistoryKeyboardAcceptance",
        "surfaceHistory = \"back-forward\"",
        "surfaceHover = \"status-and-cursor\"",
        "PointerMoved += OnPointerMoved",
        "InputSystemCursorShape.Hand",
        "RunPointerAcceptance",
        "RunResizeAcceptance",
        "surfaceResize = \"native-reflow\"",
        "acceptedRenderBaselineWidth",
        "surfaceRepaint = \"resized-frame\"",
        "initial native navigation control state did not match",
        "native navigation controls did not update after Forward",
        "WaitForFailedNavigationAsync",
        "failedNavigation = \"transaction-retained\"",
        "navigationState = \"native-disabled-transitions\"",
        "ActivateSurfacePoint",
        "Focus(FocusState.Pointer)",
        "VentureContentSurface : ContentControl",
        "VENTURE_BROWSER_ACCEPTANCE_PATH",
        "\\\"backend\\\":\\\"xaml\\\"",
    ] {
        assert!(host.contains(symbol), "XAML host omits {symbol}");
    }
    let hover_acceptance = host
        .split("internal bool RunHoverAcceptance(string linkUrl)")
        .nth(1)
        .and_then(|source| source.split("internal async").next())
        .expect("extract WinUI hover acceptance");
    assert!(
        hover_acceptance.contains("HandleKey(VirtualKey.Home")
            && hover_acceptance.contains("UpdateHoverAt"),
        "WinUI must reset the shared viewport before checking the top-of-document link"
    );
    let pointer_acceptance = host
        .split("internal bool RunPointerAcceptance()")
        .nth(1)
        .and_then(|source| source.split("internal bool RunHoverAcceptance").next())
        .expect("extract WinUI pointer acceptance");
    assert!(
        pointer_acceptance.contains("ActivateSurfacePoint")
            && !pointer_acceptance.contains("HandleKey(VirtualKey.Home"),
        "WinUI click acceptance must reuse the viewport position established by hover"
    );
    let swift_host = read_package_file("host/swiftui/MosaicHost.swift");
    let xaml_host = read_package_file("host/xaml/MosaicHost.cs");
    for symbol in [
        "file_picker_request",
        "control_file",
        "presentFilePickerIfRequested",
    ] {
        assert!(
            swift_host.contains(symbol),
            "SwiftUI file adapter omits {symbol}"
        );
    }
    for symbol in ["FilePickerRequest", "ControlFile", "FilePickerRequested"] {
        assert!(
            xaml_host.contains(symbol),
            "XAML file adapter omits {symbol}"
        );
    }
    for command in venture_browser_core::VENTURE_SCROLL_COMMAND_NAMES {
        assert!(
            swift_host.contains(command),
            "SwiftUI host omits shared scroll command {command}"
        );
        assert!(
            xaml_host.contains(command),
            "XAML host omits shared scroll command {command}"
        );
    }

    let flutter_host = read_package_file("host/flutter/mosaic_host.dart");
    for symbol in [
        "venture_browser_flutter_new",
        "venture_browser_flutter_handle_event",
        "venture_browser_flutter_control_key",
        "venture_browser_flutter_access_key",
        "venture_browser_flutter_control_text",
        "venture_browser_flutter_control_copy",
        "venture_browser_flutter_control_cut",
        "venture_browser_flutter_control_paste",
        "venture_browser_flutter_caret_tick",
        "venture_browser_flutter_ime_candidate_rect",
        "venture_browser_flutter_file_picker_request",
        "venture_browser_flutter_control_file",
        "submitPickedFile",
        "venture_browser_flutter_render_rgba",
        "VentureContentSurface",
        "PointerScrollEvent",
        "activateLink",
        "updateHover",
        "setPropsChangedHandler",
        "RawImage",
    ] {
        assert!(
            flutter_host.contains(symbol),
            "Flutter live host omits {symbol}"
        );
    }

    let flutter_acceptance = read_package_file("host/flutter/venture_chrome_interaction_test.dart");
    for symbol in [
        "MosaicApp(mosaicHost: host)",
        "package-owned Flutter shell drives the live shared browser and Cairo page",
        "MosaicHost.open",
        "tester.testTextInput.receiveAction(TextInputAction.done)",
        "PointerScrollEvent",
        "PointerHoverEvent",
        "Flutter Link Target",
    ] {
        assert!(
            flutter_acceptance.contains(symbol),
            "Flutter interaction acceptance omits {symbol}"
        );
    }

    let qt_acceptance = read_package_file("host/qt/tst_venture_chrome.qml");
    for symbol in [
        "disabled_native_controls_suppress_dispatch",
        "address_return_crosses_the_mosaic_host_seam",
        "go_crosses_the_mosaic_host_seam",
        "keyClick(Qt.Key_Return)",
        "keyClick(Qt.Key_Space)",
        "Navigated through MosaicHost",
    ] {
        assert!(
            qt_acceptance.contains(symbol),
            "Qt interaction acceptance omits {symbol}"
        );
    }

    let qt_host = read_package_file("host/qt/MosaicHost.cpp");
    for symbol in [
        "VentureContentSurface::paint",
        "venture_browser_qt_",
        "MosaicHost::handleEvent",
        "MosaicHost::publishProps",
        "MosaicHost::activateLink",
        "MosaicHost::scrollCommand",
        "MosaicHost::controlKey",
        "MosaicHost::accessKey",
        "MosaicHost::controlText",
        "controlCopy_",
        "controlCut_",
        "controlPaste_",
        "caretTick_",
        "imeCandidateRect_",
        "filePickerRequest_",
        "controlFile_",
        "MosaicHost::presentFilePicker",
        "MosaicHost::scrollOffset",
        "MosaicHost::runInteractionAcceptance",
        "MosaicHost::scheduleAcceptance",
        "VENTURE_BROWSER_ACCEPTANCE_PATH",
        "VENTURE_BROWSER_INTERACTION_URL",
        "VENTURE_BROWSER_INTERACTION_LINK_URL",
        "generated address/history controls or live surface are unavailable",
        "native wheel did not scroll the shared viewport",
        "native hover did not project the live link URL",
        "historyControls",
        "surfaceMounted",
    ] {
        assert!(qt_host.contains(symbol), "Qt live host omits {symbol}");
    }

    let compose_host = read_package_file("host/compose/MosaicHost.kt");
    for symbol in [
        "venture_browser_compose_new",
        "venture_browser_compose_handle_event",
        "venture_browser_compose_control_key",
        "venture_browser_compose_access_key",
        "venture_browser_compose_control_text",
        "venture_browser_compose_control_copy",
        "venture_browser_compose_control_cut",
        "venture_browser_compose_control_paste",
        "venture_browser_compose_caret_tick",
        "venture_browser_compose_ime_candidate_rect",
        "venture_browser_compose_file_picker_request",
        "venture_browser_compose_control_file",
        "presentFilePickerIfRequested",
        "venture_browser_compose_render_rgba",
        "VentureContentSurface",
        "PointerEventType.Scroll",
        "activateLink",
        "updateHover",
        "setPropsChangedHandler",
        "toComposeImageBitmap",
    ] {
        assert!(
            compose_host.contains(symbol),
            "Compose live host omits {symbol}"
        );
    }

    let compose_acceptance = read_package_file("host/compose/VentureChromeInteractionTest.kt");
    for symbol in [
        "MosaicApp(host)",
        "packageOwnedComposeShellDrivesTheLiveSharedBrowserAndCairoPage",
        "MosaicHost.open",
        "performTextReplacement(targetUrl)",
        "performImeAction()",
        "performMouseInput",
        "Compose Link Target",
    ] {
        assert!(
            compose_acceptance.contains(symbol),
            "Compose interaction acceptance omits {symbol}"
        );
    }

    let react_acceptance = read_package_file("host/react/VentureChromeInteraction.test.tsx");
    for symbol in [
        "React and Electron renderer controls cross the Mosaic host seam",
        "button.click()",
        "enabledAddress.dispatchEvent",
        "mosaic-host-ready",
        "Navigated through MosaicHost",
    ] {
        assert!(
            react_acceptance.contains(symbol),
            "React/Electron interaction acceptance omits {symbol}"
        );
    }

    let web_acceptance = read_package_file("host/web/VentureChromeInteraction.test.js");
    for symbol in [
        "controls cross the Mosaic host seam",
        "disabled native buttons must suppress dispatch",
        "mosaic-host-ready",
        "addressChange",
        "Handled navigate through MosaicHost",
    ] {
        assert!(
            web_acceptance.contains(symbol),
            "HTML/Web Component interaction acceptance omits {symbol}"
        );
    }
}

#[test]
fn native_hosts_forward_access_key_chords_to_shared_policy() {
    let hosts = [
        (
            "SwiftUI",
            read_package_file("host/swiftui/MosaicHost.swift"),
            [
                "venture_browser_macos_access_key",
                "host?.accessKey",
                ".control, .option",
            ],
        ),
        (
            "XAML",
            read_package_file("host/xaml/MosaicHost.cs"),
            [
                "venture_browser_windows_access_key",
                "Native.AccessKey",
                "menuKeyDown",
            ],
        ),
        (
            "Qt",
            read_package_file("host/qt/MosaicHost.cpp"),
            ["access_key", "MosaicHost::accessKey", "Qt::AltModifier"],
        ),
        (
            "Flutter",
            read_package_file("host/flutter/mosaic_host.dart"),
            [
                "venture_browser_flutter_access_key",
                "widget.host.accessKey",
                "isAltPressed",
            ],
        ),
        (
            "Compose",
            read_package_file("host/compose/MosaicHost.kt"),
            [
                "venture_browser_compose_access_key",
                "host.accessKey",
                "event.isAltPressed",
            ],
        ),
    ];
    for (name, source, required) in hosts {
        for token in required {
            assert!(
                source.contains(token),
                "{name} access-key seam omits {token}"
            );
        }
        assert!(
            !source.contains("duplicate-access-key")
                && !source.contains("access_key_candidates")
                && !source.contains("access_key_diagnostics"),
            "{name} must not own access-key selection or diagnostics"
        );
    }
}

#[test]
fn find_in_page_uses_one_shared_transaction_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot find-query",
        "slot find-result-label",
        "slot find-open",
        "slot find-disabled",
        "emit onFindOpen",
        "emit onFindChange",
        "emit onFindNext",
        "emit onFindPrevious",
        "emit onFindClose",
    ] {
        assert!(interface.contains(symbol), "find interface omits {symbol}");
    }
    for symbol in [
        "HostInput [ find-input ]",
        "HostButton [ find-button ]",
        "HostButton [ find-previous-button ]",
        "HostButton [ find-next-button ]",
        "HostButton [ find-close-button ]",
    ] {
        assert!(layout.contains(symbol), "find layout omits {symbol}");
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "pub struct BrowserFindState",
        "pub struct BrowserFindDiagnostic",
        "MAX_FIND_MATCHES",
        "pub fn find_in_page",
        "pub fn find_next",
        "pub fn find_previous",
        "fn refresh_find_presentation",
    ] {
        assert!(core.contains(symbol), "shared find core omits {symbol}");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/web/VentureChromeInteraction.test.js",
    ] {
        let acceptance = read_package_file(path);
        assert!(acceptance.contains("findNext") || acceptance.contains("onFindNext"));
    }
}

#[test]
fn stop_loading_uses_one_shared_cancellation_transaction_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot stop-disabled"));
    assert!(interface.contains("emit onStop"));
    assert!(layout.contains("HostButton [ stop-button ]"));
    assert!(layout.contains("disabled : slot: stop-disabled"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "StopLoading",
        "pub fn stop_loading",
        "CancelSubresources(Vec<BrowserSubresourceRequest>)",
        "IgnoredStaleNavigation",
        "Loading stopped",
    ] {
        assert!(core.contains(symbol), "shared Stop core omits {symbol}");
    }

    for (name, path, seam) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VentureSubresourcesCancelled",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "SubresourcesCancelled"),
        ("Qt", "host/qt/MosaicHost.cpp", "subresourcesCancelled"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastCancelledSubresources",
        ),
        (
            "Compose",
            "host/compose/MosaicHost.kt",
            "lastCancelledSubresources",
        ),
    ] {
        let host = read_package_file(path);
        assert!(
            host.contains("cancel-subresources"),
            "{name} omits the typed cancellation effect"
        );
        assert!(host.contains(seam), "{name} omits its scheduler seam");
    }

    for path in [
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/web/VentureChromeInteraction.test.js",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("stop-button") || acceptance.contains("Stop"),
            "generated-host acceptance omits Stop in {path}"
        );
    }
}

#[test]
fn copy_address_uses_one_typed_clipboard_effect_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot copy-address-disabled"));
    assert!(interface.contains("emit onCopyAddress"));
    assert!(layout.contains("HostButton [ copy-address-button ]"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "CopyPageAddress",
        "WriteClipboard(String)",
        "Page address copied",
    ] {
        assert!(
            core.contains(symbol),
            "shared copy-address core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "NSPasteboard.general.setString",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "Clipboard.SetContent"),
        (
            "Qt",
            "host/qt/MosaicHost.cpp",
            "QGuiApplication::clipboard()->setText",
        ),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "Clipboard.setData",
        ),
        (
            "Compose",
            "host/compose/MosaicHost.kt",
            "systemClipboard.setContents",
        ),
    ] {
        let host = read_package_file(path);
        assert!(
            host.contains("write-clipboard"),
            "{name} omits the clipboard effect"
        );
        assert!(
            host.contains(presenter),
            "{name} omits its clipboard presenter"
        );
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }
}

#[test]
fn open_page_reuses_one_typed_browsing_context_effect_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot open-page-disabled"));
    assert!(interface.contains("emit onOpenPageInNewWindow"));
    assert!(layout.contains("HostButton [ open-page-button ]"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "OpenPageInNewWindow",
        "BrowserBrowsingContextTarget::Blank",
        "New window requested",
    ] {
        assert!(
            core.contains(symbol),
            "shared open-page core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VentureOpenBrowsingContext",
        ),
        (
            "XAML",
            "host/xaml/MosaicHost.cs",
            "BrowsingContextRequested",
        ),
        ("Qt", "host/qt/MosaicHost.cpp", "browsingContextRequested"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastBrowsingContextRequest",
        ),
        (
            "Compose",
            "host/compose/MosaicHost.kt",
            "lastBrowsingContextRequest",
        ),
    ] {
        let host = read_package_file(path);
        assert!(
            host.contains("open-browsing-context"),
            "{name} omits the shared effect"
        );
        assert!(host.contains(presenter), "{name} omits its presenter seam");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }
}

#[test]
fn save_page_reuses_one_typed_download_effect_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot save-page-disabled"));
    assert!(interface.contains("emit onSavePage"));
    assert!(layout.contains("HostButton [ save-page-button ]"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "BrowserChromeAction::SavePage",
        "BrowserHostEffect::Download",
        "Page download requested",
    ] {
        assert!(
            core.contains(symbol),
            "shared save-page core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VentureDownloadRequested",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "DownloadRequested"),
        ("Qt", "host/qt/MosaicHost.cpp", "downloadRequested"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastDownloadRequest",
        ),
        (
            "Compose",
            "host/compose/MosaicHost.kt",
            "lastDownloadRequest",
        ),
    ] {
        let host = read_package_file(path);
        assert!(host.contains("download"), "{name} omits the shared effect");
        assert!(host.contains(presenter), "{name} omits its presenter seam");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("save-page-button")
                || acceptance.contains("Save Page")
                || acceptance.contains("onSavePage")
                || acceptance.contains("savePage")
                || acceptance.contains("save-page")
                || acceptance.contains("lastDownloadRequest"),
            "{path} omits Save Page acceptance"
        );
    }
}

#[test]
fn print_page_uses_one_typed_presenter_request_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot print-page-disabled"));
    assert!(interface.contains("emit onPrintPage"));
    assert!(layout.contains("HostButton [ print-page-button ]"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "BrowserChromeAction::PrintPage",
        "BrowserHostEffect::Print",
        "Print dialog requested",
    ] {
        assert!(
            core.contains(symbol),
            "shared print-page core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VenturePrintRequested",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "PrintRequested"),
        ("Qt", "host/qt/MosaicHost.cpp", "printRequested"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastPrintRequest",
        ),
        ("Compose", "host/compose/MosaicHost.kt", "lastPrintRequest"),
    ] {
        let host = read_package_file(path);
        assert!(host.contains("print"), "{name} omits the shared effect");
        assert!(host.contains(presenter), "{name} omits its presenter seam");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("print-page-button")
                || acceptance.contains("Print Page")
                || acceptance.contains("onPrintPage")
                || acceptance.contains("printPage")
                || acceptance.contains("lastPrintRequest"),
            "{path} omits Print Page acceptance"
        );
    }
}

#[test]
fn share_page_uses_one_typed_presenter_request_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    assert!(interface.contains("slot share-page-disabled"));
    assert!(interface.contains("emit onSharePage"));
    assert!(layout.contains("HostButton [ share-page-button ]"));

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "BrowserChromeAction::SharePage",
        "BrowserHostEffect::Share",
        "BrowserShareRequest",
        "Share sheet requested",
    ] {
        assert!(
            core.contains(symbol),
            "shared share-page core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VentureShareRequested",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "ShareRequested"),
        ("Qt", "host/qt/MosaicHost.cpp", "shareRequested"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastShareRequest",
        ),
        ("Compose", "host/compose/MosaicHost.kt", "lastShareRequest"),
    ] {
        let host = read_package_file(path);
        assert!(host.contains("share"), "{name} omits the shared effect");
        assert!(host.contains(presenter), "{name} omits its presenter seam");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("share-page-button")
                || acceptance.contains("Share Page")
                || acceptance.contains("onSharePage")
                || acceptance.contains("sharePage")
                || acceptance.contains("lastShareRequest"),
            "{path} omits Share Page acceptance"
        );
    }
}

#[test]
fn bookmark_catalog_uses_one_ordered_shared_state_machine_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot bookmarks-label",
        "slot bookmarks-open",
        "slot bookmarks-position",
        "slot bookmarks-title",
        "slot bookmarks-address",
        "emit onBookmarksOpen",
        "emit onBookmarksPrevious",
        "emit onBookmarksNext",
        "emit onBookmarksNavigate",
        "emit onBookmarksClose",
    ] {
        assert!(
            interface.contains(symbol),
            "bookmark interface omits {symbol}"
        );
    }
    for control in [
        "bookmarks-button",
        "bookmarks-panel",
        "bookmarks-previous-button",
        "bookmarks-next-button",
        "bookmarks-open-button",
        "bookmarks-close-button",
    ] {
        assert!(layout.contains(control), "bookmark layout omits {control}");
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "OpenBookmarkCatalog",
        "BrowseBookmarkCatalog",
        "CloseBookmarkCatalog",
        "bookmark_selection",
        "Bookmarks ({}",
        "bookmark_catalog_wraps_and_opens_the_selected_entry",
    ] {
        assert!(core.contains(symbol), "shared bookmark core omits {symbol}");
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("bookmarks-button") || acceptance.contains("Bookmarks (1)"),
            "{path} omits bookmark catalog acceptance"
        );
    }

    for (path, mapping) in [
        ("host/qt/MosaicHost.cpp", "bookmarksPosition"),
        ("host/xaml/MosaicHost.cs", "BookmarksPosition"),
    ] {
        assert!(
            read_package_file(path).contains(mapping),
            "{path} omits bookmark catalog bridge hydration"
        );
    }
}

#[test]
fn history_catalog_uses_one_identity_preserving_transaction_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot history-label",
        "slot history-open",
        "slot history-position",
        "slot history-title",
        "slot history-address",
        "emit onHistoryOpen",
        "emit onHistoryPrevious",
        "emit onHistoryNext",
        "emit onHistoryNavigate",
        "emit onHistoryClose",
    ] {
        assert!(
            interface.contains(symbol),
            "history interface omits {symbol}"
        );
    }
    for control in [
        "history-button",
        "library-actions",
        "history-panel",
        "history-previous-button",
        "history-next-button",
        "history-open-button",
        "history-close-button",
    ] {
        assert!(layout.contains(control), "history layout omits {control}");
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "OpenHistoryCatalog",
        "BrowseHistoryCatalog",
        "CloseHistoryCatalog",
        "history_selection",
        "History ({})",
        "history_catalog_wraps_and_traverses_to_stable_duplicate_entries",
    ] {
        assert!(core.contains(symbol), "shared history core omits {symbol}");
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("history-button") || acceptance.contains("History (2)"),
            "{path} omits history catalog acceptance"
        );
    }

    for (path, mapping) in [
        ("host/qt/MosaicHost.cpp", "historyTitle"),
        ("host/xaml/MosaicHost.cs", "HistoryTitle"),
    ] {
        assert!(
            read_package_file(path).contains(mapping),
            "{path} omits history catalog bridge hydration"
        );
    }
}

#[test]
fn page_info_uses_one_typed_response_snapshot_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot page-info-disabled",
        "slot page-info-open",
        "slot page-info-title",
        "slot page-info-address",
        "slot page-info-requested-address",
        "slot page-info-status",
        "slot page-info-resources",
        "emit onPageInfo",
        "emit onPageInfoClose",
    ] {
        assert!(
            interface.contains(symbol),
            "page-info interface omits {symbol}"
        );
    }
    for control in [
        "page-info-button",
        "page-info-panel",
        "page-info-close-button",
    ] {
        assert!(layout.contains(control), "page-info layout omits {control}");
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "BrowserChromeAction::PageInfo",
        "BrowserHostEffect::PageInfo",
        "BrowserPageInfoRequest",
        "Page information shown",
        "show_page_info",
        "page_info_resources",
        "image_resource_count",
        "stylesheet_failure_count",
    ] {
        assert!(
            core.contains(symbol),
            "shared page-info core omits {symbol}"
        );
    }

    for (name, path, presenter) in [
        (
            "SwiftUI",
            "host/swiftui/MosaicHost.swift",
            "VenturePageInfoRequested",
        ),
        ("XAML", "host/xaml/MosaicHost.cs", "PageInfoRequested"),
        ("Qt", "host/qt/MosaicHost.cpp", "pageInfoRequested"),
        (
            "Flutter",
            "host/flutter/mosaic_host.dart",
            "lastPageInfoRequest",
        ),
        (
            "Compose",
            "host/compose/MosaicHost.kt",
            "lastPageInfoRequest",
        ),
    ] {
        let host = read_package_file(path);
        assert!(host.contains("page-info"), "{name} omits the shared effect");
        assert!(host.contains(presenter), "{name} omits its presenter seam");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("page-info-button")
                || acceptance.contains("Page Information")
                || acceptance.contains("onPageInfo")
                || acceptance.contains("pageInfo")
                || acceptance.contains("lastPageInfoRequest"),
            "{path} omits Page Information acceptance"
        );
    }

    let swiftui_acceptance = read_package_file("host/swiftui/MosaicHost.swift");
    for symbol in [
        "page-info-close-button",
        "onPageInfoClose",
        "shared-open-close",
    ] {
        assert!(
            swiftui_acceptance.contains(symbol),
            "SwiftUI acceptance omits the shared Page Information panel lifecycle: {symbol}"
        );
    }
}

#[test]
fn view_source_uses_one_retained_snapshot_and_visible_lifecycle_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot view-source-open",
        "slot view-source-title",
        "slot view-source-address",
        "slot view-source-content",
        "emit onViewSource",
        "emit onViewSourceCopy",
        "emit onViewSourceClose",
    ] {
        assert!(
            interface.contains(symbol),
            "view-source interface omits {symbol}"
        );
    }
    for control in [
        "view-source-button",
        "view-source-panel",
        "view-source-copy-button",
        "view-source-close-button",
        "HostScroll [ view-source-content ]",
        "view-source-content",
    ] {
        assert!(
            layout.contains(control),
            "view-source layout omits {control}"
        );
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "BrowserSourceSnapshot",
        "BrowserChromeAction::ViewSource",
        "BrowserChromeAction::CopyViewSource",
        "BrowserChromeAction::CloseViewSource",
        "pub fn view_source(page: &BrowserPage)",
        "Page source shown",
        "Page source copied",
        "show_source_view",
        "view_source_content",
    ] {
        assert!(
            core.contains(symbol),
            "shared view-source core omits {symbol}"
        );
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("view-source-button")
                || acceptance.contains("View Source")
                || acceptance.contains("onViewSource")
                || acceptance.contains("viewSource")
                || acceptance.contains("lastAuxiliaryDocument"),
            "{path} omits View Source acceptance"
        );
        assert!(
            acceptance.contains("view-source-copy-button")
                || acceptance.contains("Copy Source")
                || acceptance.contains("onViewSourceCopy")
                || acceptance.contains("viewSourceCopy"),
            "{path} omits Copy Source acceptance"
        );
    }

    let swiftui_acceptance = read_package_file("host/swiftui/MosaicHost.swift");
    for symbol in [
        "view-source-close-button",
        "view-source-copy-button",
        "onViewSourceCopy",
        "onViewSourceClose",
        "sourceContent.contains",
        "viewSourcePanel",
    ] {
        assert!(
            swiftui_acceptance.contains(symbol),
            "SwiftUI acceptance omits the shared View Source panel lifecycle: {symbol}"
        );
    }
}

#[test]
fn page_zoom_uses_one_shared_scale_and_reflow_policy_across_generated_hosts() {
    let interface = read_package_file("src/VentureChrome.mil");
    let layout = read_package_file("src/VentureChrome.mll");
    for symbol in [
        "slot zoom-label",
        "emit onZoomOut",
        "emit onZoomReset",
        "emit onZoomIn",
    ] {
        assert!(interface.contains(symbol), "zoom interface omits {symbol}");
    }
    for control in ["zoom-out-button", "zoom-reset-button", "zoom-in-button"] {
        assert!(layout.contains(control), "zoom layout omits {control}");
    }

    let core = read_package_file("../../../packages/rust/venture-browser-core/src/lib.rs");
    for symbol in [
        "paint_viewport",
        "page_reflow_required",
        "zoom_percent",
        "ZoomReset",
    ] {
        assert!(core.contains(symbol), "shared zoom core omits {symbol}");
    }

    for (name, path) in [
        (
            "Cairo",
            "../../../packages/rust/venture-browser-cairo/src/lib.rs",
        ),
        (
            "macOS",
            "../../../packages/rust/venture-browser-macos/src/lib.rs",
        ),
        (
            "Windows",
            "../../../packages/rust/venture-browser-windows/src/lib.rs",
        ),
    ] {
        assert_native_bridge_uses_shared_codec(name, path);
    }

    for path in [
        "host/compose/VentureChromeInteractionTest.kt",
        "host/flutter/venture_chrome_interaction_test.dart",
        "host/qt/tst_venture_chrome.qml",
        "host/react/VentureChromeInteraction.test.tsx",
        "host/swiftui/MosaicHost.swift",
        "host/web/VentureChromeInteraction.test.js",
        "host/xaml/MosaicHost.cs",
    ] {
        let acceptance = read_package_file(path);
        assert!(
            acceptance.contains("zoom-in-button")
                || acceptance.contains("Zoom In")
                || acceptance.contains("zoomIn"),
            "{path} omits page zoom acceptance"
        );
    }
}

#[test]
fn real_page_visual_fixture_remains_a_package_acceptance_dependency() {
    let capture = venture_browser_visual_fixtures::capture("http://venture.test")
        .expect("capture Venture's deterministic real-page fixture");
    capture.assert_valid();
    let controls = venture_browser_visual_fixtures::load_form_controls_page("http://venture.test")
        .expect("load Venture's deterministic form-control fixture");
    assert_eq!(controls.paint.controls.len(), 17);
    assert!(controls
        .paint
        .controls
        .iter()
        .any(|control| control.disabled));
}

#[test]
fn browsing_context_effects_are_available_to_every_native_host() {
    let page = venture_browser_visual_fixtures::load_browsing_context_page("http://venture.test")
        .expect("load deterministic browsing-context fixture");
    assert_eq!(page.paint.links.len(), 3);
    assert_eq!(
        page.paint.links[0].effective_target.as_deref(),
        Some("reports")
    );
    assert_eq!(
        page.paint.links[1].effective_target.as_deref(),
        Some("_blank")
    );
    assert!(page.paint.links[1].rel_noreferrer);
    assert_eq!(page.paint.links[2].download.as_deref(), Some("report.html"));

    let hosts = [
        (
            "host/swiftui/MosaicHost.swift",
            "venture_browser_macos_take_effect",
        ),
        (
            "host/xaml/MosaicHost.cs",
            "venture_browser_windows_take_effect",
        ),
        (
            "host/flutter/mosaic_host.dart",
            "venture_browser_flutter_take_effect",
        ),
        ("host/qt/MosaicHost.cpp", "take_effect"),
        (
            "host/compose/MosaicHost.kt",
            "venture_browser_compose_take_effect",
        ),
    ];
    for (path, symbol) in hosts {
        let source = read_package_file(path);
        assert!(source.contains(symbol), "{path} must consume {symbol}");
        assert!(
            source.contains("open-browsing-context"),
            "{path} must forward browsing-context effects"
        );
        assert!(
            source.contains("download"),
            "{path} must forward download effects"
        );
    }

    assert_eq!(
        venture_browser_core::BrowserBrowsingContextTarget::from_effective_target(Some("_parent")),
        venture_browser_core::BrowserBrowsingContextTarget::Parent
    );
    assert_eq!(
        venture_browser_core::BrowserBrowsingContextTarget::from_effective_target(Some("reports")),
        venture_browser_core::BrowserBrowsingContextTarget::Named("reports".into())
    );
}

#[test]
fn native_rust_hosts_share_one_mosaic_bridge_codec() {
    for path in [
        "../../../packages/rust/venture-browser-macos/src/lib.rs",
        "../../../packages/rust/venture-browser-windows/src/lib.rs",
        "../../../packages/rust/venture-browser-cairo/src/lib.rs",
    ] {
        let source = read_package_file(path);
        assert!(
            source.contains("browser_bridge_response_json"),
            "{path} must use the shared response codec"
        );
        assert!(
            source.contains("BrowserChromeEvent::from_mosaic_event"),
            "{path} must use the shared event decoder"
        );
        assert!(
            !source.contains("fn effect_json(") && !source.contains("\"onPageInfo\" =>"),
            "{path} must not recreate shared bridge policy"
        );
    }
}

#[test]
fn image_map_regions_are_available_to_every_native_host() {
    let page = venture_browser_visual_fixtures::load_image_map_page("http://venture.test")
        .expect("load deterministic client-side image-map fixture");
    let regions = page
        .paint
        .links
        .iter()
        .filter(|link| link.image_map_order.is_some())
        .collect::<Vec<_>>();
    assert_eq!(regions.len(), 4);
    assert!(regions.iter().all(|region| region.key.is_some()));
    assert!(regions.iter().all(|region| region.shape.is_some()));
    assert!(regions.iter().any(|region| {
        region.accessible_name.as_deref() == Some("Studio")
            && region.effective_target.as_deref() == Some("_blank")
    }));

    for path in [
        "host/swiftui/MosaicHost.swift",
        "host/xaml/MosaicHost.cs",
        "host/flutter/mosaic_host.dart",
        "host/qt/MosaicHost.cpp",
        "host/compose/MosaicHost.kt",
    ] {
        let source = read_package_file(path);
        assert!(
            source.contains("activate_link"),
            "{path} must forward pointer activation to shared image-map hit testing"
        );
    }
}

#[test]
fn native_hosts_forward_tab_to_shared_page_focus_navigation() {
    for (path, marker) in [
        (
            "host/swiftui/MosaicHost.swift",
            "case 48: controlKey = \"tab\"",
        ),
        ("host/xaml/MosaicHost.cs", "VirtualKey.Tab => \"tab\""),
        (
            "host/flutter/mosaic_host.dart",
            "LogicalKeyboardKey.tab => 'tab'",
        ),
        ("host/qt/MosaicHost.cpp", "Qt::Key_Tab"),
        (
            "host/compose/MosaicHost.kt",
            "event.key == Key.Tab -> \"tab\"",
        ),
    ] {
        let source = read_package_file(path);
        assert!(
            source.contains(marker),
            "{path} must forward Tab without owning page focus order"
        );
    }
    assert_eq!(
        venture_browser_core::ControlKey::from_name("tab"),
        Some(venture_browser_core::ControlKey::Tab)
    );
}

#[test]
fn form_group_fixture_keeps_label_and_disabledness_policy_host_neutral() {
    let page = venture_browser_visual_fixtures::load_form_groups_page("http://venture.test")
        .expect("load Venture's deterministic form-group fixture");
    let controls = venture_browser_core::BrowserControlModel::from_render_tree(&page.render_tree);

    assert!(controls
        .control("control:2:id:legend-control")
        .is_some_and(|control| !control.disabled));
    assert!(controls
        .control("control:3:id:blocked-control")
        .is_some_and(|control| control.disabled));
    assert_eq!(
        page.paint
            .controls
            .iter()
            .filter(|region| region.label_activation)
            .count(),
        4
    );
}

#[test]
fn typed_input_fixture_uses_the_shared_host_neutral_value_contract() {
    use venture_browser_core::{BrowserControlModel, ControlAccessibilityAction, ControlKey};

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<input id='name' maxlength='3' value='é'>\
         <input id='mail' type='email' value='invalid'>\
         <input id='site' type='url' value='http://['>\
         <input id='count' type='number' min='0' max='6' step='2' value='3'>",
    )
    .expect("parse deterministic typed-input fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);

    controls.focus("control:0:id:name");
    controls.text_input("abcd");
    assert_eq!(controls.control("control:0:id:name").unwrap().value, "éab");
    assert_eq!(
        controls
            .value_state("control:1:id:mail")
            .unwrap()
            .diagnostics[0]
            .code,
        "type-mismatch"
    );
    assert_eq!(
        controls
            .value_state("control:2:id:site")
            .unwrap()
            .diagnostics[0]
            .code,
        "type-mismatch"
    );

    controls.focus("control:3:id:count");
    assert!(
        !controls
            .value_state("control:3:id:count")
            .unwrap()
            .selection_supported
    );
    controls.key_down(ControlKey::ArrowUp);
    controls.accessibility_action(ControlAccessibilityAction::Increment);
    let number = controls.value_state("control:3:id:count").unwrap();
    assert_eq!(number.numeric_value, Some(6.0));
    assert!(number.is_valid());
}

#[test]
fn choice_range_fixture_uses_the_shared_host_neutral_contract() {
    use venture_browser_core::{BrowserControlModel, ControlAccessibilityAction, ControlKey};

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<select id='tags' multiple><option value='a' selected>A</option>\
         <optgroup disabled><option value='b'>B</option></optgroup>\
         <option value='c'>C</option></select>\
         <input id='check' type='checkbox'>\
         <input id='level' type='range' min='0' max='10' step='2' value='3'>",
    )
    .expect("parse deterministic choice/range fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);

    controls.focus("control:0:id:tags");
    controls.key_down_with_shift(ControlKey::ArrowDown, true);
    assert_eq!(
        controls.selected_values("control:0:id:tags").unwrap(),
        vec!["a", "c"]
    );
    assert!(controls.choice_state("control:0:id:tags").unwrap().options[1].disabled);

    controls.focus("control:1:id:check");
    controls.accessibility_action(ControlAccessibilityAction::SetIndeterminate(true));
    controls.accessibility_action(ControlAccessibilityAction::Toggle);
    let checkbox = controls.choice_state("control:1:id:check").unwrap();
    assert_eq!(checkbox.checked, Some(true));
    assert!(!checkbox.indeterminate);

    controls.focus("control:2:id:level");
    controls.accessibility_action(ControlAccessibilityAction::Increment);
    let range = controls.choice_state("control:2:id:level").unwrap();
    assert_eq!(range.role, "slider");
    assert_eq!(range.value, Some(6.0));
}

#[test]
fn temporal_color_fixture_uses_the_shared_host_neutral_contract() {
    use venture_browser_core::{BrowserControlModel, ControlAccessibilityAction, ControlKey};

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<input id='day' type='date' min='2024-01-01' max='2024-01-09' step='2' value='2024-01-02'>\
         <input id='month' type='month' value='2024-07'>\
         <input id='week' type='week' value='2020-W53'>\
         <input id='clock' type='time' value='09:30:05.120' step='0.5'>\
         <input id='local' type='datetime-local' value='2024-02-29T09:30'>\
         <input id='ink' type='color' value='#A0b1C2'>",
    )
    .expect("parse deterministic temporal/color fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);

    controls.focus("control:0:id:day");
    assert_eq!(
        controls
            .value_state("control:0:id:day")
            .unwrap()
            .diagnostics[0]
            .code,
        "step-mismatch"
    );
    controls.key_down(ControlKey::ArrowUp);
    controls.accessibility_action(ControlAccessibilityAction::Increment);
    assert_eq!(
        controls.control("control:0:id:day").unwrap().value,
        "2024-01-05"
    );
    assert_eq!(
        controls
            .value_state("control:3:id:clock")
            .unwrap()
            .value_text
            .as_deref(),
        Some("09:30:05.12")
    );
    assert_eq!(
        controls
            .value_state("control:4:id:local")
            .unwrap()
            .value_text
            .as_deref(),
        Some("2024-02-29T09:30")
    );

    controls.focus("control:5:id:ink");
    controls.accessibility_action(ControlAccessibilityAction::SetValue("#00FF7f".into()));
    assert_eq!(
        controls
            .value_state("control:5:id:ink")
            .unwrap()
            .value_text
            .as_deref(),
        Some("#00ff7f")
    );
}

#[test]
fn file_fixture_uses_the_shared_path_free_picker_contract() {
    use venture_browser_core::{
        BrowserControlModel, ControlEffect, FileAcceptFilter, HostFileSelection,
    };

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<form><input id='asset' name='asset' type='file' accept='image/*,.txt' multiple required></form>",
    )
    .expect("parse deterministic file fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:asset";
    let request = controls.file_picker_request(key).unwrap();
    assert_eq!(
        request.accept,
        vec![
            FileAcceptFilter::MediaRange("image".into()),
            FileAcceptFilter::Extension(".txt".into()),
        ]
    );
    assert!(request.multiple);

    assert!(matches!(
        controls.apply_file_selection(
            key,
            vec![HostFileSelection::new(
                "fixture:1",
                "/host/private/receipt.txt",
                Some("text/plain".into()),
                b"venture".to_vec(),
            )],
        ),
        Some(ControlEffect::FilesChanged { .. })
    ));
    let state = controls.file_state(key).unwrap();
    assert_eq!(state.files[0].name, "receipt.txt");
    assert_eq!(state.files[0].size, 7);
    assert!(!controls
        .control(key)
        .unwrap()
        .value
        .contains("/host/private"));
}

#[test]
fn datalist_fixture_uses_bounded_shared_picker_policy_and_native_abis() {
    use venture_browser_core::{
        BrowserControlModel, ControlEffect, ControlKey, ControlSuggestionPickerAction,
    };

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<input id='city' list='cities'><datalist id='cities'>\
         <option value='SFO' label='San Francisco'><option value='SEA'>\
         <option value='PDX' disabled></datalist>",
    )
    .expect("parse deterministic datalist fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);
    let key = "control:0:id:city";
    controls.focus(key).unwrap();
    controls.open_suggestions(key, "san", 8).unwrap();
    assert_eq!(
        controls.suggestion_state(key).unwrap().options[0].value,
        "SFO"
    );
    controls
        .apply_suggestion_picker_action(key, ControlSuggestionPickerAction::Cancel)
        .unwrap();
    controls.key_down(ControlKey::ArrowDown).unwrap();
    assert!(matches!(
        controls.key_down(ControlKey::Enter),
        Some(ControlEffect::SuggestionCommitted { value, .. }) if value == "SFO"
    ));

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/rust");
    for (package, prefix) in [
        ("venture-browser-macos", "venture_browser_macos"),
        ("venture-browser-windows", "venture_browser_windows"),
        ("venture-browser-cairo", "venture_browser_qt"),
    ] {
        let source = fs::read_to_string(root.join(package).join("src/lib.rs")).unwrap();
        for suffix in ["suggestion_state", "suggestion_query", "suggestion_action"] {
            let symbol = format!("{prefix}_{suffix}");
            assert!(source.contains(&symbol), "{package} omits {symbol}");
        }
    }
}

#[test]
fn live_value_fixture_uses_shared_semantics_and_native_projection_abis() {
    use venture_browser_core::{BrowserControlModel, LiveValueKind, MeterValueRegion};

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<input id='count' value='3'><output id='total' for='count'>pending</output>\
         <meter id='score' min='0' max='10' low='3' high='7' optimum='9' value='2'>2</meter>\
         <progress id='load' max='4'>Loading</progress>",
    )
    .expect("parse deterministic live-value fixture");
    let controls = BrowserControlModel::from_render_tree(&tree);
    assert_eq!(controls.live_value_states().len(), 3);
    assert_eq!(
        controls.live_value_state("live:0:id:total").unwrap().kind,
        LiveValueKind::Output
    );
    assert_eq!(
        controls
            .live_value_state("live:1:id:score")
            .unwrap()
            .meter_region,
        Some(MeterValueRegion::EvenLessGood)
    );
    assert!(
        controls
            .live_value_state("live:2:id:load")
            .unwrap()
            .indeterminate
    );

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packages/rust");
    for (package, prefixes) in [
        ("venture-browser-macos", vec!["venture_browser_macos"]),
        ("venture-browser-windows", vec!["venture_browser_windows"]),
        (
            "venture-browser-cairo",
            vec![
                "venture_browser_qt",
                "venture_browser_flutter",
                "venture_browser_compose",
            ],
        ),
    ] {
        let source = fs::read_to_string(root.join(package).join("src/lib.rs")).unwrap();
        for prefix in prefixes {
            let symbol = format!("{prefix}_live_value_states");
            assert!(source.contains(&symbol), "{package} omits {symbol}");
        }
    }
}

#[test]
fn image_submit_and_dirname_fixture_uses_shared_semantics() {
    use venture_browser_core::{
        BrowserControlModel, ControlAccessibilityAction, ControlEffect, ControlTextDirection,
        ImageSubmitCoordinates,
    };

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<form dir='rtl'><input id='q' name='q' dirname='q.dir' dir='auto' value='שלום'>\
         <input id='pin' type='image' name='pin' alt='Choose location'></form>",
    )
    .expect("parse deterministic image/dirname fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);
    assert_eq!(
        controls.directionality("control:0:id:q"),
        Some(ControlTextDirection::Rtl)
    );
    controls.focus("control:0:id:q");
    controls.accessibility_action(ControlAccessibilityAction::SetValue("Venture".into()));
    assert_eq!(
        controls.directionality("control:0:id:q"),
        Some(ControlTextDirection::Ltr)
    );
    controls.focus("control:1:id:pin");
    assert!(matches!(
        controls.accessibility_action(ControlAccessibilityAction::Activate),
        Some(ControlEffect::Activated(_))
    ));
    assert_eq!(
        ImageSubmitCoordinates::from_local_point(18.8, 4.2),
        ImageSubmitCoordinates { x: 18, y: 4 }
    );
}

#[test]
fn form_associated_custom_element_fixture_uses_shared_internals() {
    use venture_browser_core::{
        BrowserControlModel, CustomElementAccessibilityAction,
        CustomElementAccessibilityProjection, CustomElementAccessibilityValue,
        CustomElementFormValue, CustomElementLifecycleEvent, CustomElementValidity,
    };

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<label for='rating'>Rating</label><form id='review'>\
         <input name='before' value='a'>\
         <x-rating id='rating' name='score' role='slider'></x-rating>\
         <input name='after' value='z'></form>",
    )
    .expect("parse deterministic form-associated custom-element fixture");
    let mut controls = BrowserControlModel::from_render_tree(&tree);
    let key = controls.form_associated_custom_elements()[0].key.clone();
    controls
        .attach_form_associated_custom_element(&key)
        .unwrap();
    controls
        .set_custom_element_form_value(
            &key,
            Some(CustomElementFormValue::Text("3".into())),
            Some(CustomElementFormValue::Text("rating:3".into())),
        )
        .unwrap();
    controls
        .set_custom_element_accessibility_projection(
            &key,
            CustomElementAccessibilityProjection {
                role: Some("spinbutton".into()),
                name: Some("Review rating".into()),
                description: None,
            },
        )
        .unwrap();
    controls
        .set_custom_element_accessibility_value(
            &key,
            CustomElementAccessibilityValue {
                value_text: Some("3 of 5".into()),
                minimum: Some(1.0),
                maximum: Some(5.0),
                step: Some(1.0),
            },
        )
        .unwrap();
    controls
        .custom_element_accessibility_action(&key, CustomElementAccessibilityAction::Increment)
        .unwrap();
    let state = controls.custom_element_accessibility_state(&key).unwrap();
    assert_eq!(state.role.as_deref(), Some("spinbutton"));
    assert_eq!(state.value.as_deref(), Some("4"));
    assert_eq!(state.labels, vec!["Rating"]);

    controls
        .set_custom_element_validity(
            &key,
            CustomElementValidity {
                custom_error: true,
                ..CustomElementValidity::default()
            },
            Some("Choose five stars".into()),
            Some("rating".into()),
        )
        .unwrap();
    assert_eq!(
        controls.custom_element_diagnostics(Some("review"), 0).len(),
        1
    );
    controls.reset_form(Some("review"), Some(0));
    assert!(controls
        .take_custom_element_lifecycle_events()
        .iter()
        .any(|event| matches!(event, CustomElementLifecycleEvent::FormReset { .. })));
}

#[test]
fn scripted_form_lifecycle_fixture_is_host_neutral() {
    use coding_adventures_html_parser::{BrowserDocument, BrowserRenderTree};
    use venture_browser_core::{
        dispatch_request_submit, BrowserControlModel, FormActivation, FormDataEntry, FormDataValue,
        FormLifecycleEvent,
    };

    let source = "<form id='search' action='/find'><input name='q' value='venture'>\
                  <button id='go' name='intent' value='search'>Search</button></form>";
    let parsed = coding_adventures_html_parser::parse_html(source).unwrap();
    let tree =
        BrowserRenderTree::from_document_with_document_url(&parsed, "http://example.test/form");
    let document = BrowserDocument::from_document(&parsed);
    let controls = BrowserControlModel::from_render_tree(&tree);
    let outcome = dispatch_request_submit(
        &document,
        &controls,
        0,
        Some("control:1:id:go"),
        "http://example.test/form",
        |event| {
            if let Some(entries) = event.form_data_mut() {
                entries.push(FormDataEntry {
                    name: "host".into(),
                    value: FormDataValue::Text("shared".into()),
                });
            }
        },
    )
    .unwrap();
    assert!(matches!(
        outcome.events[0],
        FormLifecycleEvent::Submit { .. }
    ));
    assert!(matches!(
        outcome.events[1],
        FormLifecycleEvent::FormData { .. }
    ));
    let FormActivation::Navigate(navigation) = outcome.activation else {
        panic!("expected scripted navigation");
    };
    assert_eq!(
        navigation.url,
        "http://example.test/find?q=venture&intent=search&host=shared"
    );
}

#[test]
fn form_state_and_autofill_fixture_is_host_neutral() {
    use venture_browser_core::{
        BrowserControlModel, ControlAutofillTransaction, ControlAutofillValue,
        ControlMutationEventKind, ControlStatePrivacy,
    };

    let tree = coding_adventures_html_parser::parse_browser_render_tree(
        "<form autocomplete='on'>\
         <input id='name' name='given-name' value='Ada' autocomplete='section-user given-name'>\
         <input id='password' type='password' autocomplete='current-password'></form>",
    )
    .unwrap();
    let mut controls = BrowserControlModel::from_render_tree(&tree);
    let snapshot = controls.capture_state(ControlStatePrivacy::Public);
    let outcome = controls.apply_autofill(&ControlAutofillTransaction {
        privacy: ControlStatePrivacy::Public,
        values: vec![
            ControlAutofillValue {
                section: Some("section-user".into()),
                purpose: "given-name".into(),
                value: "Grace".into(),
            },
            ControlAutofillValue {
                section: None,
                purpose: "current-password".into(),
                value: "host-secret".into(),
            },
        ],
    });
    assert_eq!(
        controls.control("control:0:id:name").unwrap().value,
        "Grace"
    );
    assert_eq!(controls.control("control:1:id:password").unwrap().value, "");
    assert_eq!(
        outcome
            .events
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        vec![
            ControlMutationEventKind::Input,
            ControlMutationEventKind::Change
        ]
    );
    controls.restore_state(&snapshot);
    assert_eq!(controls.control("control:0:id:name").unwrap().value, "Ada");
}

#[test]
fn backend_build_scripts_cover_the_complete_matrix_and_direct_builds() {
    let build = read_package_file("BUILD");
    let build_windows = read_package_file("BUILD_windows");
    let shell = read_package_file("scripts/build-all.sh");
    let powershell = read_package_file("scripts/build-all.ps1");
    assert!(
        build.contains("./scripts/build-all.sh"),
        "POSIX BUILD must execute the generated-shell matrix"
    );
    assert!(
        build.starts_with("#!/bin/sh\n")
            && !build.contains("BASH_SOURCE")
            && !build.contains("pipefail"),
        "POSIX BUILD must remain compatible with the build tool's /bin/sh executor"
    );
    assert!(
        build_windows.contains("scripts\\build-all.ps1"),
        "Windows BUILD must execute the generated-shell matrix"
    );
    assert!(
        shell.contains("venture-browser-macos") && shell.contains("swiftui_project_launch"),
        "POSIX matrix must run the primary macOS direct-launch gate"
    );
    assert!(
        powershell.contains("venture-browser-windows") && powershell.contains("xaml_project_build"),
        "Windows matrix must run the primary Windows direct-launch gate"
    );
    assert!(
        powershell.contains("cmd.exe /d /c \"java -version 2>&1\""),
        "Windows matrix must capture Java's stderr without turning it into a terminating error"
    );
    assert!(
        shell.contains("VENTURE_BOOKMARKS_PATH=\"$flutter_bookmarks_path\"")
            && shell.contains("VENTURE_BOOKMARKS_PATH=\"$compose_bookmarks_path\""),
        "POSIX native acceptance gates must use isolated bookmark profiles"
    );
    assert!(
        powershell.contains("$env:VENTURE_BOOKMARKS_PATH = $xamlBookmarksPath")
            && powershell.contains("$env:VENTURE_BOOKMARKS_PATH = $flutterBookmarksPath")
            && powershell.contains("$env:VENTURE_BOOKMARKS_PATH = $composeBookmarksPath"),
        "PowerShell native acceptance gates must use isolated bookmark profiles"
    );
    // The build matrix is the compiler's own backend list: both scripts ask
    // `mosaic-compile backends` instead of keeping a copy, so a new Mosaic
    // backend joins the Venture build without editing them. A copied list is
    // what this test used to police, name by name.
    assert!(
        shell.contains("-- backends))"),
        "POSIX build must read its matrix from `mosaic-compile backends`"
    );
    assert!(
        powershell.contains("$backendListArgs += @(\"--\", \"backends\")"),
        "PowerShell build must read its matrix from `mosaic-compile backends`"
    );
    for script in [&shell, &powershell] {
        assert!(
            !script.contains("\"react\", \"electron\", \"swiftui\"")
                && !script.contains("backends=(react electron"),
            "a build script carries its own backend list again"
        );
    }

    for required in [
        "--emit-project",
        "npm run build",
        "npm test",
        "npx --yes npm@11.19.1 audit --audit-level=high",
        "audit_web_project",
        "node --check",
        "swift build",
        "cargo \"${bridge_args[@]}\"",
        "libventure_browser_macos.dylib",
        "venture-browser-cairo",
        "libventure_browser_cairo",
        "venture-browser-qt",
        "libventure_browser_qt",
        "qt_project_launch",
        "VENTURE_QT_ACCEPTANCE_REQUIRED=1",
        "cmake --build",
        "qmltestrunner -platform offscreen -style Basic -input test -import .",
        "dotnet build",
        "flutter build",
        "flutter test test/venture_chrome_interaction_test.dart",
        "gradle --no-daemon test build",
        "--strict",
    ] {
        assert!(shell.contains(required), "POSIX build omits {required}");
    }
    for required in [
        "--emit-project",
        "npm",
        "@(\"test\")",
        "npm@11.19.1",
        "Invoke-NpmAudit",
        "Start-Sleep -Seconds 15",
        "node",
        "swift",
        "venture-browser-macos",
        "libventure_browser_macos.dylib",
        "venture-browser-cairo",
        "venture_browser_cairo",
        "venture-browser-qt",
        "venture_browser_qt",
        "qt_project_launch",
        "VENTURE_QT_ACCEPTANCE_REQUIRED",
        "venture-browser-windows",
        "venture_browser_windows.dll",
        "-p:Platform=x64",
        "cmake",
        "qmltestrunner",
        "dotnet",
        "flutter",
        "venture_chrome_interaction_test.dart",
        "gradle",
        "@(\"--no-daemon\", \"test\", \"build\")",
        "$Strict",
    ] {
        assert!(
            powershell.contains(required),
            "PowerShell build omits {required}"
        );
    }
}

/// The XAML host loads its Rust bridge by name, so the DLL has to sit beside
/// the built executable. The generated project does not copy it, and only a
/// Windows launch would notice, so the places that do are pinned here.
#[test]
fn the_xaml_bridge_is_installed_beside_the_built_executable() {
    let powershell = read_package_file("scripts/build-all.ps1");
    assert!(powershell.contains("Join-Path $xamlExecutable.DirectoryName"));
    assert!(powershell.contains("Copy-Item -Force -LiteralPath $xamlBridge"));
    assert!(powershell.contains(r#""venture_browser_windows.dll""#));
    let launch = include_str!(
        "../../../../packages/rust/venture-browser-windows/tests/xaml_project_build.rs"
    );
    assert!(launch.contains(r#"executable.with_file_name("venture_browser_windows.dll")"#));
    let host = read_package_file("host/xaml/MosaicHost.cs");
    assert!(host.contains("error is DllNotFoundException"));
    assert!(host.contains("native-load-failed file={file} beside-exe={beside}"));
}

#[test]
fn shared_disclosure_fixture_is_available_to_every_generated_host() {
    let page = venture_browser_visual_fixtures::load_disclosure_page("http://venture.test")
        .expect("load disclosure fixture");
    assert_eq!(page.paint.disclosures.len(), 3);
    assert_eq!(page.paint.disclosures[0].key, "disclosure:id:shipping");
    assert!(!page.paint.disclosures[0].open);
    assert!(page.paint.disclosures[1].open);
}
