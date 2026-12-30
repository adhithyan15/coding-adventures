//! The header walker and the archive readers.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::string_slice,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use
)]

mod support;

use gallery_corpus::archive::{
    for_each_window_member, for_each_zip_member, ArchiveError, ArchiveLimits, LeftOut, Member,
};
use gallery_corpus::structure::{inspect, Structure};
use gallery_corpus::Format;
use support::Rng;
use zip::{crc32, ZipWriter};

// ─── Builders ───────────────────────────────────────────────────────────────

fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, marker];
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
    out
}

fn frame(marker: u8, precision: u8, factors: &[u8]) -> Vec<u8> {
    let mut body = vec![precision, 0, 3, 0, 5, factors.len() as u8];
    for (i, &f) in factors.iter().enumerate() {
        body.extend([i as u8 + 1, f, 0]);
    }
    segment(marker, &body)
}

fn jpeg(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    for part in parts {
        out.extend(part);
    }
    out.extend([0xFF, 0xD9]);
    out
}

fn scan(data: &[u8]) -> Vec<u8> {
    let mut out = segment(0xDA, &[0; 4]);
    out.extend(data);
    out
}

fn exif(little: bool, value: u16) -> Vec<u8> {
    let short = |v: u16| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let long = |v: u32| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let mut body = b"Exif\0\0".to_vec();
    body.extend(if little { b"II" } else { b"MM" });
    body.extend(short(42));
    body.extend(long(8));
    body.extend(short(2));
    for (tag, v) in [(0x010F, 0), (0x0112, value)] {
        body.extend(short(tag));
        body.extend(short(3));
        body.extend(long(1));
        body.extend(short(v));
        body.extend([0, 0]);
    }
    segment(0xE1, &body)
}

fn keys(found: &Structure) -> Vec<&str> {
    found.keys.iter().map(String::as_str).collect()
}

fn has(bytes: &[u8], key: &str) -> bool {
    inspect(bytes).unwrap().keys.contains(key)
}

// ─── JPEG ───────────────────────────────────────────────────────────────────

#[test]
fn a_plain_baseline_jpeg() {
    let file = jpeg(&[frame(0xC0, 8, &[0x22, 0x11, 0x11]), scan(&[1, 0xFF, 0, 2])]);
    let found = inspect(&file).unwrap();
    assert_eq!(
        (found.format, found.width, found.height),
        (Format::Jpeg, 5, 3)
    );
    assert!(found.supported);
    assert_eq!(
        keys(&found),
        ["jpeg.baseline", "jpeg.precision=8", "jpeg.sampling=4:2:0"]
    );
}

#[test]
fn every_sampling_and_process_has_its_key() {
    for (factors, name) in [
        (&[0x11][..], "grey"),
        (&[0x11, 0x11, 0x11], "4:4:4"),
        (&[0x21, 0x11, 0x11], "4:2:2"),
        (&[0x12, 0x11, 0x11], "4:4:0"),
        (&[0x41, 0x11, 0x11], "4:1:1"),
        (&[0x44, 0x11, 0x11], "other"),
    ] {
        let file = jpeg(&[frame(0xC0, 8, factors)]);
        assert!(has(&file, &format!("jpeg.sampling={name}")), "{name}");
    }
    for (marker, name, supported) in [
        (0xC0, "baseline", true),
        (0xC1, "extended", true),
        (0xC2, "progressive", false),
        (0xC3, "lossless", false),
        (0xC9, "arith-ext", false),
        (0xCA, "arith-prog", false),
        (0xC5, "other-process", false),
    ] {
        let found = inspect(&jpeg(&[frame(marker, 8, &[0x11])])).unwrap();
        assert!(found.keys.contains(&format!("jpeg.{name}")), "{name}");
        assert_eq!(found.supported, supported, "{name}");
    }
    let twelve = inspect(&jpeg(&[frame(0xC1, 12, &[0x11])])).unwrap();
    assert!(!twelve.supported && twelve.keys.contains("jpeg.precision=12"));
    let cmyk = inspect(&jpeg(&[frame(0xC0, 8, &[0x11; 4])])).unwrap();
    assert!(!cmyk.supported && cmyk.keys.contains("jpeg.components=4(CMYK/YCCK)"));
}

#[test]
fn restarts_scans_and_markers() {
    let base = frame(0xC0, 8, &[0x11]);
    let restarts = jpeg(&[base.clone(), scan(&[1, 0xFF, 0xD0, 2, 0xFF, 0xFF, 0xD1])]);
    assert!(has(&restarts, "jpeg.restart-markers"));
    let multi = inspect(&jpeg(&[base.clone(), scan(&[1]), scan(&[2])])).unwrap();
    assert!(multi.keys.contains("jpeg.sequential-multi-scan") && !multi.supported);
    let progressive = jpeg(&[frame(0xC2, 8, &[0x11]), scan(&[1]), scan(&[2])]);
    assert!(!has(&progressive, "jpeg.sequential-multi-scan"));
    // Fill bytes, TEM and table markers are stepped over.
    let odd = jpeg(&[
        vec![0xFF],
        vec![0xFF, 0x01],
        segment(0xC4, &[0; 3]),
        base.clone(),
    ]);
    assert!(has(&odd, "jpeg.baseline"));
    // Stray bytes before the frame do not hide it.
    let junk = jpeg(&[vec![1, 2, 0xFF, 0x00, 3], base.clone()]);
    let found = inspect(&junk).unwrap();
    assert_eq!((found.width, found.height), (5, 3));
    assert!(found.keys.contains("jpeg.junk-between-markers"));
    assert!(!found.keys.contains("jpeg.truncated"));
    let mut trailing = jpeg(&[base]);
    trailing.push(0);
    assert!(has(&trailing, "jpeg.trailing-data"));
}

#[test]
fn application_segments() {
    for (marker, body, key) in [
        (0xE2, &b"ICC_PROFILE\0x"[..], "jpeg.icc"),
        (0xE2, b"MPF\0x", "jpeg.mpf(multi-picture)"),
        (0xEE, b"Adobe", "jpeg.adobe"),
    ] {
        assert!(has(&jpeg(&[segment(marker, body)]), key), "{key}");
    }
    for little in [true, false] {
        for value in 1..=8 {
            let file = jpeg(&[exif(little, value)]);
            assert!(has(&file, &format!("exif.orientation={value}")));
            assert!(has(&file, "jpeg.exif"));
        }
        let nine = inspect(&jpeg(&[exif(little, 9)])).unwrap();
        assert_eq!(keys(&nine), ["jpeg.exif"]);
    }
    // EXIF with nonsense inside still counts as EXIF, with no orientation.
    for body in [
        &b"Exif\0\0XX"[..],
        b"Exif\0\0MM\0*\xff\xff\xff\xff",
        b"Exif\0\0",
    ] {
        assert_eq!(
            keys(&inspect(&jpeg(&[segment(0xE1, body)])).unwrap()),
            ["jpeg.exif"]
        );
    }
    assert!(inspect(&jpeg(&[segment(0xE1, b"http://ns.adobe.com/")]))
        .unwrap()
        .keys
        .is_empty());
}

// ─── GIF ────────────────────────────────────────────────────────────────────

fn image(left: u16, width: u16, flags: u8) -> Vec<u8> {
    let mut out = vec![0x2C];
    for v in [left, 0, width, 2] {
        out.extend(v.to_le_bytes());
    }
    out.push(flags);
    if flags & 0x80 != 0 {
        out.extend([0; 6]);
    }
    out.extend([2, 2, 0x4C, 0x01, 0]);
    out
}

fn gif(version: u8, parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"GIF8?a\x02\0\x02\0\x80\0\0".to_vec();
    out[4] = version;
    out.extend([0; 6]);
    for part in parts {
        out.extend(part);
    }
    out.push(0x3B);
    out
}

#[test]
fn gif_structures() {
    let one = inspect(&gif(b'7', &[image(0, 2, 0)])).unwrap();
    assert_eq!((one.width, one.height, one.supported), (2, 2, true));
    assert_eq!(keys(&one), ["gif.frames=1", "gif.version=87a"]);

    let control = vec![0x21, 0xF9, 4, 0b0000_1001, 0, 0, 0, 0];
    let mut netscape = vec![0x21, 0xFF, 11];
    netscape.extend(b"NETSCAPE2.0");
    netscape.extend([3, 1, 0, 0, 0]);
    let many = inspect(&gif(
        b'9',
        &[netscape, control, image(1, 2, 0xC0), image(0, 1, 0)],
    ))
    .unwrap();
    assert!(!many.supported);
    assert_eq!(
        keys(&many),
        [
            "gif.disposal=2",
            "gif.frame-outside-screen",
            "gif.frames=many",
            "gif.interlaced",
            "gif.local-table",
            "gif.loop",
            "gif.partial-or-offset-frame",
            "gif.transparency",
            "gif.version=89a",
        ]
    );
    assert!(has(&gif(b'9', &[]), "gif.frames=0"));
    assert!(has(&gif(b'9', &[vec![0x21, 0xFE, 0]]), "gif.empty-comment"));
    assert!(!has(
        &gif(b'9', &[vec![0x21, 0xFE, 1, 7, 0]]),
        "gif.empty-comment"
    ));
    for broken in [vec![0x99], vec![0x21, 0xFE, 200], vec![0x2C, 0]] {
        let mut file = gif(b'9', &[broken]);
        file.pop();
        assert!(has(&file, "gif.truncated"), "{file:?}");
    }
}

// ─── PNG ────────────────────────────────────────────────────────────────────

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(body);
    out.extend([0; 4]);
    out
}

fn png(depth: u8, colour: u8, interlace: u8, extra: &[&[u8; 4]]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [0, 0, 0, 7, 0, 0, 0, 9, depth, colour, 0, 0, interlace].to_vec();
    out.extend(chunk(b"IHDR", &header));
    header.clear();
    for kind in extra {
        out.extend(chunk(kind, &header));
    }
    out.extend(chunk(b"IEND", &[]));
    out
}

#[test]
fn png_structures() {
    let found = inspect(&png(8, 6, 0, &[b"tEXt"])).unwrap();
    assert_eq!((found.width, found.height, found.supported), (7, 9, true));
    assert_eq!(keys(&found), ["png.type=6,depth=8"]);
    let other = inspect(&png(16, 3, 1, &[b"tRNS", b"acTL", b"iCCP"])).unwrap();
    assert!(!other.supported);
    assert_eq!(
        keys(&other),
        [
            "png.acTL",
            "png.iCCP",
            "png.tRNS",
            "png.type=3,depth=16,adam7"
        ]
    );
}

#[test]
fn a_cut_png_says_so() {
    let whole = png(8, 2, 0, &[]);
    assert!(has(&whole[..whole.len() - 5], "png.truncated"));
    assert!(!has(&whole, "png.truncated"));
}

#[test]
fn other_files_are_not_pictures() {
    for bytes in [&b""[..], b"BM", b"GIF88a", b"\x89PNG", b"\xff"] {
        assert_eq!(inspect(bytes), None);
    }
}

/// Every prefix, and seeded byte changes, of one file of each format: the
/// walk returns and never claims a key from another format.
#[test]
fn cwe_248_any_cut_or_changed_file_is_walked_safely() {
    let files = [
        jpeg(&[
            exif(true, 6),
            frame(0xC0, 8, &[0x22, 0x11, 0x11]),
            scan(&[0xFF, 0xD0]),
        ]),
        gif(
            b'9',
            &[vec![0x21, 0xF9, 4, 1, 0, 0, 0, 0], image(0, 2, 0x80)],
        ),
        png(8, 2, 0, &[b"tRNS"]),
    ];
    let mut rng = Rng::new(7);
    for file in &files {
        let format = inspect(file).unwrap().format.name();
        let mut variants: Vec<Vec<u8>> = (0..file.len()).map(|n| file[..n].to_vec()).collect();
        for _ in 0..4000 {
            let mut changed = file.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(changed.len());
                changed[at] = rng.next() as u8;
            }
            variants.push(changed);
        }
        for variant in variants {
            if let Some(found) = inspect(&variant) {
                if found.format.name() == format {
                    let own = |k: &String| k.starts_with(format) || k.starts_with("exif.");
                    assert!(found.keys.iter().all(own));
                }
            }
        }
    }
}

// ─── Archives ───────────────────────────────────────────────────────────────

fn zip_of(files: &[(&str, &[u8])], compress: bool) -> Vec<u8> {
    let mut writer = ZipWriter::new();
    writer.add_directory("d/");
    for (name, data) in files {
        writer.add_file(name, data, compress);
    }
    writer.finish()
}

type Walk = fn(&[u8], &ArchiveLimits, &mut dyn FnMut(Member)) -> Result<LeftOut, ArchiveError>;

const WALKS: [Walk; 2] = [for_each_zip_member, for_each_window_member];

fn walk(
    walk: Walk,
    data: &[u8],
    limits: &ArchiveLimits,
) -> (Result<LeftOut, ArchiveError>, Vec<Member>) {
    let mut members = Vec::new();
    let result = walk(data, limits, &mut |m| members.push(m));
    (result, members)
}

#[test]
fn members_come_out_as_they_went_in() {
    let text = [b'a'; 500];
    for compress in [false, true] {
        let zip = zip_of(&[("d/a", &text), ("b", b"xyz")], compress);
        for one in WALKS {
            let (result, members) = walk(one, &zip, &ArchiveLimits::default());
            assert_eq!(result, Ok(LeftOut::default()));
            let names: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(names, ["d/a", "b"]);
            assert_eq!(members[0].bytes, text);
        }
    }
}

#[test]
fn a_window_cut_anywhere_gives_the_whole_members_before_the_cut() {
    let zip = zip_of(&[("a", &[1; 40]), ("b", &[2; 40])], false);
    for end in 0..zip.len() {
        let (result, members) = walk(
            for_each_window_member,
            &zip[..end],
            &ArchiveLimits::default(),
        );
        assert!(members.len() <= 2);
        for member in &members {
            assert_eq!(member.bytes.len(), 40);
        }
        // Not even the first header: not a window at all.
        assert_eq!(result.is_err(), end < 32, "{end}");
    }
}

/// A member that claims, or really expands to, more than allowed is left out
/// or refused before the memory is used.
#[test]
fn cwe_409_a_small_archive_cannot_expand_without_limit() {
    let zeros = vec![0u8; 1 << 16];
    let zip = zip_of(&[("z", &zeros), ("y", &zeros)], true);
    assert!(zip.len() < zeros.len() / 16, "{}", zip.len());
    for one in WALKS {
        let small = ArchiveLimits {
            max_member_bytes: 1000,
            ..ArchiveLimits::default()
        };
        let left = LeftOut {
            others: 0,
            oversized: vec!["z".to_string(), "y".to_string()],
        };
        assert_eq!(walk(one, &zip, &small), (Ok(left), Vec::new()));
        let total = ArchiveLimits {
            max_total_bytes: 3 << 15,
            ..ArchiveLimits::default()
        };
        assert_eq!(walk(one, &zip, &total).0, Err(ArchiveError::TooLarge));
        let count = ArchiveLimits {
            max_members: 1,
            ..ArchiveLimits::default()
        };
        assert_eq!(walk(one, &zip, &count).0, Err(ArchiveError::TooLarge));
        // With room, the same archive is fine: the limits did the refusing.
        assert_eq!(walk(one, &zip, &ArchiveLimits::default()).1.len(), 2);
    }
    // A header that understates the size does not get more out.
    let mut lying = zip_of(&[("z", &zeros)], true);
    let at = lying.windows(4).rposition(|w| w == b"PK\x03\x04").unwrap();
    lying[at + 22..at + 26].copy_from_slice(&10u32.to_le_bytes());
    assert_eq!(
        walk(for_each_window_member, &lying, &ArchiveLimits::default()).0,
        Err(ArchiveError::Member)
    );
}

#[test]
fn damaged_archives_are_refused() {
    let limits = ArchiveLimits::default();
    for one in WALKS {
        assert_eq!(
            walk(one, b"not a zip", &limits).0,
            Err(ArchiveError::Malformed)
        );
    }
    let good = zip_of(&[("a", b"hello")], false);
    let mut changed = good.clone();
    let at = changed.windows(5).position(|w| w == b"hello").unwrap();
    changed[at] = b'j';
    for one in WALKS {
        assert_eq!(walk(one, &changed, &limits).0, Err(ArchiveError::Member));
    }
    // A method we do not read is left out of a window, not guessed at.
    let mut other = good;
    let at = other.windows(4).rposition(|w| w == b"PK\x03\x04").unwrap();
    other[at + 8] = 12;
    let left = LeftOut {
        others: 1,
        oversized: Vec::new(),
    };
    assert_eq!(walk(for_each_window_member, &other, &limits).0, Ok(left));
    assert_eq!(crc32(b"hello", 0), 0x3610_A686);
    for error in [
        ArchiveError::Malformed,
        ArchiveError::TooLarge,
        ArchiveError::Member,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn cwe_248_mutated_archives_return() {
    let good = zip_of(&[("d/a", &[9; 300]), ("b", b"xyz")], true);
    let mut rng = Rng::new(11);
    for _ in 0..3000 {
        let mut changed = good.clone();
        for _ in 0..=rng.below(4) {
            let at = rng.below(changed.len());
            changed[at] = rng.next() as u8;
        }
        changed.truncate(rng.below(changed.len()) + 1);
        for one in WALKS {
            let _ = walk(one, &changed, &ArchiveLimits::default());
        }
    }
}

/// Directory entries that all point at one member would inflate the same bytes
/// once each, so the compressed bytes read are bounded by the archive's size.
#[test]
fn cwe_407_overlapping_entries_cannot_multiply_the_work() {
    let base = zip_of(&[("a", &[5; 4000])], false);
    let signature = |bytes: &[u8], tag: &[u8]| bytes.windows(4).position(|w| w == tag).unwrap();
    let directory = signature(&base, b"PK\x01\x02");
    let end = signature(&base, b"PK\x05\x06");
    // The last directory record is the file's (the first is the folder's).
    let file = base.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    let repeated = |times: usize| {
        let records = base[file..end].repeat(times);
        let mut zip = [&base[..file], &records].concat();
        let mut tail = base[end..].to_vec();
        let count = u16::try_from(times + usize::from(file != directory)).unwrap();
        tail[8..10].copy_from_slice(&count.to_le_bytes());
        tail[10..12].copy_from_slice(&count.to_le_bytes());
        let size = u32::try_from(zip.len() - directory).unwrap();
        tail[12..16].copy_from_slice(&size.to_le_bytes());
        zip.extend(tail);
        zip
    };
    let limits = ArchiveLimits::default();
    let (result, members) = walk(for_each_zip_member, &repeated(1), &limits);
    assert_eq!((result.is_ok(), members.len()), (true, 1));
    let (result, members) = walk(for_each_zip_member, &repeated(100), &limits);
    assert_eq!(result, Err(ArchiveError::TooLarge));
    // Stopped once twice the archive had been read.
    assert!(
        members.len() <= 3 * repeated(100).len() / 4000,
        "{}",
        members.len()
    );
}
