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
//! | Unix | `/dev/<name>`, `/dev/serial/by-id/<entry>` |
//! | Windows | `COM<n>`, `\\.\COM<n>` |
//!
//! `<name>` is one the device scan lists (see [`is_unix_serial_device_name`]),
//! made of letters, digits, `.`, `_` and `-`.
//!
//! `<entry>` is a name udev made.  It keeps letters, digits and
//! `# + - . : = @ _`, and writes any other byte as `\xNN`; an ESP32 with
//! native USB has its MAC address, colons and all, in the name.  `.`, `..`
//! and anything with a `/` are not entries.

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
        return is_udev_name(entry);
    }
    path.strip_prefix("/dev/")
        .is_some_and(|name| plain(name) && is_unix_serial_device_name(name))
}

/// A directory entry as udev writes one.
fn is_udev_name(name: &str) -> bool {
    let mut rest = name.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        rest = match (first, tail) {
            (b'\\', [b'x', high, low, tail @ ..])
                if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() =>
            {
                tail
            }
            _ if first.is_ascii_alphanumeric() || b"#+-.:=@_".contains(&first) => tail,
            _ => return false,
        };
    }
    !matches!(name, "" | "." | "..")
}

/// What an upload tool's output says about the port to open next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadReport<'a> {
    /// No `New upload port:` line: keep the port there was.
    Silent,
    /// Open this one.
    Port(&'a str),
    /// The tool named something that is neither a serial port path nor the
    /// user's port: keep the port there was, and say so ([`Refused`]).
    Refused(&'a str),
}

/// Read an upload tool's output.  The last `New upload port:` line decides.
pub fn upload_report<'a>(
    output: &'a str,
    user_port: Option<&str>,
    windows: bool,
) -> UploadReport<'a> {
    let reported = output.lines().rev().find_map(|line| {
        let (_, rest) = line.split_once(UPLOAD_PORT_MARKER)?;
        let rest = rest.trim();
        let port = rest.split_once(" (").map_or(rest, |(port, _)| port.trim());
        (!port.is_empty()).then_some(port)
    });
    match reported {
        None => UploadReport::Silent,
        Some(port) if user_port == Some(port) || is_serial_port_path(port, windows) => {
            UploadReport::Port(port)
        }
        Some(port) => UploadReport::Refused(port),
    }
}

/// The line that tells a person a report was refused.  Both names are quoted
/// and escaped: the first is a tool's text, and must not steer a terminal.
pub struct Refused<'a> {
    pub reported: &'a str,
    pub kept: Option<&'a str>,
}

impl core::fmt::Display for Refused<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            out,
            "the uploader named {:?}, which is not a serial port; keeping ",
            self.reported
        )?;
        match self.kept {
            Some(kept) => write!(out, "{kept:?}"),
            None => out.write_str("no port"),
        }
    }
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
            // An ESP32-S3's native USB, and udev's escape for a space.
            "/dev/serial/by-id/usb-Espressif_USB_JTAG_serial_debug_unit_00:00:5E:00:53:01-if00",
            "/dev/serial/by-id/usb-Maker\\x20Board_#1+a=b@c-if00",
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
            "/dev/serial/by-id/.",
            "/dev/serial/by-id/",
            "/dev/serial/by-id/a b",
            "/dev/serial/by-id/a\\",
            "/dev/serial/by-id/a\\x2",
            "/dev/serial/by-id/a\\xzz",
            "/dev/serial/by-id/a\\n",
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
        use UploadReport::{Port, Refused as No, Silent};
        fn read<'a>(output: &'a str, user: Option<&str>) -> UploadReport<'a> {
            upload_report(output, user, false)
        }
        assert_eq!(
            read("New upload port: /dev/ttyACM0 (serial)\n", None),
            Port("/dev/ttyACM0")
        );
        assert_eq!(
            read("New upload port: /dev/null (serial)\n", None),
            No("/dev/null")
        );
        assert_eq!(
            read(
                "New upload port: /dev/arduino (serial)\n",
                Some("/dev/arduino")
            ),
            Port("/dev/arduino")
        );
        assert_eq!(
            read("New upload port: /dev/arduino2\n", Some("/dev/arduino")),
            No("/dev/arduino2")
        );
        // The last report decides, even when an earlier one would pass.
        assert_eq!(
            read(
                "New upload port: /dev/ttyACM0\nNew upload port: /tmp/x\n",
                None
            ),
            No("/tmp/x")
        );
        assert_eq!(
            read("No new serial port found.", Some("/dev/ttyACM0")),
            Silent
        );
        assert_eq!(
            upload_report("New upload port: COM8 (serial)", None, true),
            Port("COM8")
        );
    }

    #[test]
    fn the_refusal_is_one_escaped_line() {
        extern crate std;
        use std::string::ToString;
        let line = Refused {
            reported: "/tmp/\u{1b}[2J\r\u{202e}x",
            kept: Some("/dev/ttyACM0"),
        }
        .to_string();
        assert_eq!(
            line,
            "the uploader named \"/tmp/\\u{1b}[2J\\r\\u{202e}x\", which is not a serial port; \
             keeping \"/dev/ttyACM0\""
        );
        let none = Refused {
            reported: "x",
            kept: None,
        };
        assert!(none.to_string().ends_with("keeping no port"));
    }
}
