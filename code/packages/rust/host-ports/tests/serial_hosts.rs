//! A serial number in a URL's host name, or split between a device's two
//! names, is not shown. All text is made up.

use host_ports::*;

fn shown(url: &str) -> String {
    let request = HttpRequest {
        method: Method::Get,
        url: url.into(),
        headers: Vec::new(),
        body: Vec::new(),
        max_response: 0,
    };
    format!("{request:?}")
}

/// Printers name themselves on a network after their serial numbers.
#[test]
fn a_serial_shaped_host_is_not_shown() {
    for (url, want) in [
        ("https://ZQXJ48213977.local:631/ipp", "https://<host>:631"),
        ("https://ZQXJ48213977.local/", "https://<host>"),
        ("http://printer-ZQXJ48213977:80", "http://<host>:80"),
        ("https://u:pw@box.SN482139.example/p", "https://<host>"),
        ("https://ZQXJ-4821-3977.local", "https://<host>"),
        ("https://[ZQXJ48213977]:1/", "<url>"),
        ("https://[fe80::1%25ZQXJ48213977]:1/", "<url>"),
        ("https://[fe80::1%25482139]:1/", "https://<host>:1"),
        ("https://[482139]/", "https://<host>"),
        ("https://482139772001:9/", "https://<host>:9"),
        ("ZQXJ48213977://h.test/", "<url>"),
    ] {
        let text = shown(url);
        assert!(text.contains(&format!("url: \"{want}\"")), "{url}: {text}");
        for part in ["48213977", "4821", "482139"] {
            assert!(!text.contains(part), "{url}: {text}");
        }
    }
    // A label too long to be checked whole is not shown.
    let long = format!("https://{}ZQXJ48213977/", "a".repeat(128));
    assert!(shown(&long).contains("url: \"https://<host>\""));
}

#[test]
fn addresses_and_ordinary_names_are_still_shown() {
    for url in [
        "https://192.168.100.200:631",
        "https://[2001:db8::4821:3977]:631",
        "https://[fe80::1%251]",
        "https://office-printer.local.:631",
        "https://h.test",
    ] {
        let text = shown(&format!("{url}/path"));
        assert!(text.contains(&format!("url: \"{url}\"")), "{url}: {text}");
    }
}

fn names(manufacturer: &str, name: &str) -> (Option<String>, Option<String>) {
    let usb = UsbFacts {
        manufacturer: Some(BoundedText::cut(manufacturer)),
        name: Some(BoundedText::cut(name)),
        ..UsbFacts::default()
    };
    (
        usb.shown_manufacturer().map(String::from),
        usb.shown_name().map(String::from),
    )
}

#[test]
fn a_serial_split_between_the_two_names_hides_both() {
    assert_eq!(names("ZQX", "J48213977"), (None, None));
    // Neither half looks like a serial by itself.
    assert_eq!(names("ZQXJ4821", "3977"), (None, None));
    assert_eq!(names("Box 482", "139 Label"), (None, None));
    // At the far ends of the longest names.
    let manufacturer = format!("{}ZQXJ4821", "é ".repeat(40));
    assert_eq!(
        names(&manufacturer, &format!("3977{}", " é".repeat(40))),
        (None, None)
    );
}

#[test]
fn a_serial_in_the_id_split_between_the_names_hides_both() {
    let usb = UsbFacts {
        device_id: Some(DeviceIdBytes::new(b"SN:ZQXJKWVM;".to_vec())),
        manufacturer: Some(BoundedText::cut("Box ZQ")),
        name: Some(BoundedText::cut("XJ Label")),
        ..UsbFacts::default()
    };
    assert_eq!((usb.shown_manufacturer(), usb.shown_name()), (None, None));
}

#[test]
fn ordinary_names_are_both_shown() {
    let long = "é".repeat(64);
    for (manufacturer, name) in [("Acme", "LP-800"), (long.as_str(), long.as_str())] {
        assert_eq!(
            names(manufacturer, name),
            (Some(manufacturer.into()), Some(name.into()))
        );
    }
}
