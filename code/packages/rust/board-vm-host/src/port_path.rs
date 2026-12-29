//! Which text names a serial port.
//!
//! A port path that arrives from a person is their choice.  One that arrives
//! as *text from a tool* is not: an upload tool prints `New upload port: ...`,
//! and whatever follows would be the next thing this host opens.  So it is
//! opened only if it is a name the device scan could itself have listed, or
//! exactly the port the person gave (a udev alias such as `/dev/arduino`).
//!
//! | platform | accepted |
//! | --- | --- |
//! | Unix | `/dev/<scanned name>`, `/dev/serial/by-id/<entry>` |
//! | Windows | `COM<n>`, `\\.\COM<n>` |
//!
//! `<scanned name>` and `<entry>` are letters, digits, `.`, `_` and `-`.

/// The line an upload tool announces a port on.
const UPLOAD_PORT_MARKER: &str = "New upload port:";

/// The `/dev` names the device scan lists.
pub fn is_unix_serial_device_name(name: &str) -> bool {
    [
        "cu.usbmodem",
        "tty.usbmodem",
        "cu.usbserial",
        "tty.usbserial",
        "cu.wchusbserial",
        "tty.wchusbserial",
        "cu.slab_usbtouart",
        "tty.slab_usbtouart",
        "ttyacm",
        "ttyusb",
    ]
    .iter()
    .any(|prefix| {
        name.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    })
}

/// Whether `path` is a serial port path of the platform.
pub fn is_serial_port_path(path: &str, windows: bool) -> bool {
    if windows {
        let name = path.strip_prefix(r"\\.\").unwrap_or(path);
        let (head, number) = match (name.get(..3), name.get(3..)) {
            (Some(head), Some(number)) => (head, number),
            _ => return false,
        };
        return head.eq_ignore_ascii_case("com")
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit());
    }
    let plain = |name: &str| {
        !name.is_empty()
            && name != "."
            && name != ".."
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    if let Some(entry) = path.strip_prefix("/dev/serial/by-id/") {
        return plain(entry);
    }
    path.strip_prefix("/dev/")
        .is_some_and(|name| plain(name) && is_unix_serial_device_name(name))
}

/// The port an upload tool's output says to open next.
///
/// The last `New upload port:` line decides.  `None` if there is no such line,
/// or if what it names is neither a serial port path nor `user_port`: the
/// caller then keeps the port it already had.
pub fn uploaded_port<'a>(
    output: &'a str,
    user_port: Option<&str>,
    windows: bool,
) -> Option<&'a str> {
    let reported = output.lines().rev().find_map(|line| {
        let (_, rest) = line.split_once(UPLOAD_PORT_MARKER)?;
        let rest = rest.trim();
        let port = rest.split_once(" (").map_or(rest, |(port, _)| port.trim());
        (!port.is_empty()).then_some(port)
    })?;
    (user_port == Some(reported) || is_serial_port_path(reported, windows)).then_some(reported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_scannable_path_is_a_serial_port() {
        for path in [
            "/dev/cu.usbmodem2201",
            "/dev/tty.usbserial-CP2102",
            "/dev/ttyACM0",
            "/dev/ttyUSB1",
            "/dev/serial/by-id/usb-Arduino_UNO_R4-if00",
        ] {
            assert!(is_serial_port_path(path, false), "{path}");
            assert!(!is_serial_port_path(path, true), "{path}");
        }
        for path in ["COM3", "com12", r"\\.\COM10"] {
            assert!(is_serial_port_path(path, true), "{path}");
            assert!(!is_serial_port_path(path, false), "{path}");
        }
        for path in [
            "",
            "/dev/",
            "/dev/null",
            "/dev/arduino",
            "/tmp/cu.usbmodem1",
            "cu.usbmodem1",
            "/dev/ttyACM0/../sda",
            "/dev/ttyACM0;x",
            "/dev/ttyACM0$(x)",
            "/dev/cu.usbmodem 1",
            "/dev/cu.usbmodem\u{202e}1",
            "/dev/serial/by-id/..",
            "/dev/serial/by-id/a/b",
            "/dev/serial/by-id/a:b",
            "COM",
            "COM3x",
            "company",
            "é",
        ] {
            assert!(!is_serial_port_path(path, false), "{path}");
            assert!(!is_serial_port_path(path, true), "{path}");
        }
    }

    #[test]
    fn a_tools_port_is_taken_only_if_it_is_a_port_or_the_users_own() {
        fn take<'a>(line: &'a str, user: Option<&str>) -> Option<&'a str> {
            uploaded_port(line, user, false)
        }
        assert_eq!(
            take("New upload port: /dev/ttyACM0 (serial)\n", None),
            Some("/dev/ttyACM0")
        );
        assert_eq!(take("New upload port: /dev/null (serial)\n", None), None);
        assert_eq!(
            take(
                "New upload port: /dev/arduino (serial)\n",
                Some("/dev/arduino")
            ),
            Some("/dev/arduino")
        );
        assert_eq!(
            take("New upload port: /dev/arduino2\n", Some("/dev/arduino")),
            None
        );
        // The last report decides, even when an earlier one would pass.
        assert_eq!(
            take(
                "New upload port: /dev/ttyACM0\nNew upload port: /tmp/x\n",
                None
            ),
            None
        );
        assert_eq!(
            take("No new serial port found.", Some("/dev/ttyACM0")),
            None
        );
        assert_eq!(
            uploaded_port("New upload port: COM8 (serial)", None, true),
            Some("COM8")
        );
    }
}
