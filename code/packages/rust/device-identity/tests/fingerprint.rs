//! DV-P7: a fingerprint is keyed by what the caller injects, tells units
//! apart, and is never formatted. Identifiers and keys here are made up.

use device_identity::*;

/// A stand-in MAC, not a secure one: two FNV-1a lanes over key then message.
/// It records nothing and can be made to fail.
struct FakeMac {
    key: u64,
    works: bool,
}

impl KeyedHash for FakeMac {
    fn keyed_hash(&self, message: &[u8]) -> Option<[u8; 32]> {
        let mut out = [0; 32];
        for (lane, chunk) in out.chunks_mut(8).enumerate() {
            let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ self.key ^ lane as u64;
            for &b in message {
                h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            }
            chunk.copy_from_slice(&h.to_be_bytes());
        }
        self.works.then_some(out)
    }
}

const KEY: FakeMac = FakeMac {
    key: 1,
    works: true,
};

fn unit(serial: &str) -> DeviceIdentity {
    let mut identity = DeviceIdentity::new(DeviceAddress::Serial {
        port: BoundedText::cut("port"),
    });
    identity.usb = Some(UsbIds {
        vendor: 0x0001,
        product: 0x0002,
    });
    identity.serial = Some(Redacted::new(BoundedText::cut(serial)));
    identity
}

/// The property over a fingerprint function.
fn dv_p7(print: fn(&DeviceIdentity, &dyn KeyedHash) -> Option<[u8; 32]>) -> bool {
    let a = unit("TEST0001");
    let mut moved = a.clone();
    moved.address = DeviceAddress::Net {
        host: BoundedText::cut("host"),
        port: 1,
    };
    moved.usb = Some(UsbIds {
        vendor: 0x0001,
        product: 0x0003,
    });
    moved.model = Some(BoundedText::cut("Label"));
    let mut other_vendor = a.clone();
    other_vendor.usb = Some(UsbIds {
        vendor: 0x0002,
        product: 0x0002,
    });
    let other_key = FakeMac { key: 2, ..KEY };
    let of = |d: &DeviceIdentity| print(d, &KEY);
    of(&a).is_some()
        // The same unit in another mode or found another way.
        && of(&a) == of(&moved)
        && of(&a) != of(&unit("TEST0002"))
        && of(&a) != of(&other_vendor)
        && of(&a) != print(&a, &other_key)
}

fn real(identity: &DeviceIdentity, key: &dyn KeyedHash) -> Option<[u8; 32]> {
    identity.fingerprint(key).map(|f| f.bytes())
}

#[test]
fn dv_p7_keyed_and_tells_units_apart() {
    assert!(dv_p7(real));
    // Mutant: ignores the injected key.
    assert!(!dv_p7(|identity, _| real(identity, &KEY)));
    // Mutant: hashes the kind of device only.
    assert!(!dv_p7(|identity, key| {
        key.keyed_hash(format!("{:?}", identity.usb).as_bytes())
    }));
}

#[test]
fn nothing_unit_specific_gives_no_fingerprint() {
    for serial in [
        String::new(),
        "--".into(),
        "000000000000".into(),
        "A".into(),
        "TEST\u{fffd}001".into(),
        "AB".repeat(100),
    ] {
        assert_eq!(unit(&serial).fingerprint(&KEY), None, "{serial:?}");
    }
    let mut none = unit("");
    none.serial = None;
    none.uuid = Some([0; 16]);
    assert_eq!(none.fingerprint(&KEY), None);
    none.address = DeviceAddress::Ble {
        id: BoundedText::cut(""),
    };
    assert_eq!(none.fingerprint(&KEY), None);
}

#[test]
fn a_uuid_or_a_ble_id_serves_without_a_serial() {
    let mut a = unit("");
    a.uuid = Some([7; 16]);
    let by_uuid = a.fingerprint(&KEY).unwrap();
    a.usb = None;
    assert_eq!(a.fingerprint(&KEY), Some(by_uuid));
    a.uuid = None;
    a.address = DeviceAddress::Ble {
        id: BoundedText::cut("TEST0001"),
    };
    let by_ble = a.fingerprint(&KEY).unwrap();
    // The same text as a serial is a different kind of identifier.
    let mut b = unit("TEST0001");
    b.usb = None;
    assert_ne!(b.fingerprint(&KEY), Some(by_ble));
}

#[test]
fn a_failing_key_gives_none_and_recovers() {
    let mut mac = FakeMac {
        works: false,
        ..KEY
    };
    let a = unit("TEST0001");
    assert_eq!(a.fingerprint(&mac), None);
    mac.works = true;
    assert!(a.fingerprint(&mac).is_some());
}

#[test]
fn a_fingerprint_is_not_formatted() {
    let shown = format!("{:?}", unit("TEST0001").fingerprint(&KEY));
    assert_eq!(shown, "Some(<redacted>)");
}
