//! The bytes a real QL-800 accepted, written out as literals. Changing any of
//! them needs a new check on hardware.

mod common;

use brother_ql_raster::*;
use common::*;
use print_raster::Pixel;
use printer_model::JobTicket;

#[test]
fn the_hardware_verified_job_layout() {
    for n in [150u32, 300] {
        let mut p = page(696, n);
        p.set(0, 0, Pixel::Mono(true)).unwrap();
        p.set(695, 1, Pixel::Mono(true)).unwrap();
        let bytes = encode(&[p], &JobTicket::default(), 62, &[512]).unwrap();
        let count = n.to_le_bytes();
        let mut header = vec![0u8; 400];
        header.extend_from_slice(&[0x1B, 0x40]);
        header.extend_from_slice(&[0x1B, 0x69, 0x61, 0x01]);
        header.extend_from_slice(&[0x1B, 0x69, 0x7A, 0x86, 0x0A, 0x3E, 0x00]);
        header.extend_from_slice(&count);
        header.extend_from_slice(&[0x00, 0x00]);
        header.extend_from_slice(&[0x1B, 0x69, 0x4D, 0x40]);
        header.extend_from_slice(&[0x1B, 0x69, 0x41, 0x01]);
        header.extend_from_slice(&[0x1B, 0x69, 0x4B, 0x08]);
        header.extend_from_slice(&[0x1B, 0x69, 0x64, 0x23, 0x00]);
        assert_eq!(&bytes[..header.len()], header);
        assert_eq!(bytes.len(), header.len() + 93 * n as usize + 1);
        assert_eq!(bytes.last(), Some(&0x1A));
        let line = |y: usize| &bytes[header.len() + 93 * y..header.len() + 93 * (y + 1)];
        // Column 0 is stream bit 707; column 695 is stream bit 12.
        let mut first = [0u8; 93];
        first[..3].copy_from_slice(&[0x67, 0x00, 0x5A]);
        first[3 + 88] = 0x10;
        assert_eq!(line(0), first);
        let mut second = [0u8; 93];
        second[..3].copy_from_slice(&[0x67, 0x00, 0x5A]);
        second[3 + 1] = 0x08;
        assert_eq!(line(1), second);
    }
}

#[test]
fn the_observed_idle_reply_is_ready_on_62mm() {
    let observed: [u8; 32] = [
        0x80, 0x20, 0x42, 0x34, 0x38, 0x30, 0, 0, 0, 0, 0x3e, 0x0a, 0, 0, 0x15, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0x01, 0, 0, 0, 0, 0, 0,
    ];
    let status = parse_status(&observed).unwrap();
    assert_eq!(status, idle_status(62));
    assert_eq!(encode_status(&status), observed);
    let common = to_printer_status(&status, &ModelLimits::QL_800);
    assert!(common.is_ready());
    assert_eq!(
        common.loaded_media,
        media_continuous(62, &ModelLimits::QL_800)
    );
}

#[test]
fn usb_identities() {
    assert_eq!(identify(0x04F9, 0x209B), Some(UsbIdentity::Printer));
    assert_eq!(identify(0x04F9, 0x209E), Some(UsbIdentity::StorageMode));
    assert_eq!(identify(0x04F9, 1), None);
}
