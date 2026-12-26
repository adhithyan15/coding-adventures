//! BR10 exploit tests for the toy-gallery program.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use gallery_corpus::{ByteStore, StoreError};
use image_oracle::{Decoded, Refusal};
use image_oracle_process::{ProcessRequest, ProcessRunner, RunError, Tool};
use support::{gif, picture, scratch, At, FakeHost, Fixed, Shelf};
use toy_gallery::app::{ingest, thumbnail, GalleryLimits, GalleryStore, IngestError, Upload};
use toy_gallery::cli::{run, ToolPaths};
use toy_gallery::codecs::{Gif, Jpeg};
use toy_gallery::host::{DirStore, SystemRunner};
use toy_gallery::probe::declared_pixels;

const GIF: Gif = Gif {
    max_pixels: 1 << 24,
};
const JPEG: Jpeg = Jpeg {
    max_pixels: 1 << 24,
};

fn post(
    shelf: &mut Shelf,
    limits: &GalleryLimits,
    name: &str,
    caption: &str,
    bytes: &[u8],
) -> Result<toy_gallery::app::Post, IngestError> {
    let upload = Upload {
        name,
        caption,
        bytes,
    };
    ingest(shelf, &At(0), &[&JPEG, &GIF], limits, &upload)
}

fn default() -> GalleryLimits {
    GalleryLimits::default()
}

/// A GIF whose only frame claims `width` x `height`.
fn claims(width: u16, height: u16) -> Vec<u8> {
    let mut file = gif(1, 1, 1);
    let at = file.iter().position(|&b| b == 0x2C).unwrap() + 5;
    file[at..at + 2].copy_from_slice(&width.to_le_bytes());
    file[at + 2..at + 4].copy_from_slice(&height.to_le_bytes());
    file
}

/// A JPEG that is nothing but a frame header of 65535 x 65535.
const HUGE_JPEG: &[u8] =
    b"\xff\xd8\xff\xc0\0\x11\x08\xff\xff\xff\xff\x03\x01\x11\0\x02\x11\x01\x03\x11\x01\xff\xda\0\x02";

#[test]
fn cwe_248_every_prefix_of_an_upload_returns() {
    for file in [gif(9, 9, 3), HUGE_JPEG.to_vec()] {
        for end in 0..=file.len() {
            let _ = post(&mut Shelf::default(), &default(), "f", "", &file[..end]);
        }
    }
}

#[test]
fn cwe_190_the_largest_declared_size_does_not_wrap_to_a_small_one() {
    assert_eq!(65535u32.wrapping_mul(65535), 4_294_836_225);
    assert_eq!(65535u16.wrapping_mul(65535), 1);
    assert_eq!(
        declared_pixels(gallery_corpus::Format::Jpeg, HUGE_JPEG),
        65535 * 65535
    );
}

#[test]
fn cwe_197_a_thumbnail_of_an_extreme_shape_keeps_one_pixel() {
    // 1 x 100000 scaled to 64 would truncate the short side to zero.
    assert_eq!(64 / 100_000, 0);
    let small = thumbnail(&picture(1, 100_000), 64);
    assert_eq!((small.width, small.height), (1, 64));
}

#[test]
fn cwe_1335_a_gif_table_size_field_shifts_within_range() {
    for packed in 0..=255u8 {
        let mut file = gif(1, 1, 1);
        file[10] = packed;
        let _ = declared_pixels(gallery_corpus::Format::Gif, &file);
    }
}

#[test]
fn cwe_369_zero_sizes_are_not_divided_by() {
    assert_eq!(thumbnail(&picture(0, 0), 64), picture(0, 0));
    // A zero side still yields a one-pixel picture, not a division.
    assert_eq!(thumbnail(&picture(0, 100), 1).data.len(), 4);
    let _ = post(&mut Shelf::default(), &default(), "f", "", &claims(0, 0));
}

#[test]
fn cwe_129_headers_pointing_past_the_end_are_not_followed() {
    let mut file = gif(1, 1, 1);
    file[10] = 0xF7; // a 768-byte table that is not there
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &file), 1);
    assert!(post(&mut Shelf::default(), &default(), "f", "", &file).is_err());
}

#[test]
fn cwe_20_control_characters_in_name_and_caption_are_refused() {
    // Unguarded, a newline in a caption forges a second record line.
    let forged = format!("v1\t1\t1\t0\tn\t{}\n", "x\nv1\t9\t9\t0\tn\ty");
    assert_eq!(forged.lines().count(), 2);
    let file = gif(1, 1, 1);
    assert_eq!(
        post(&mut Shelf::default(), &default(), "n", "x\nv1\t9", &file),
        Err(IngestError::BadCaption)
    );
    assert_eq!(
        post(&mut Shelf::default(), &default(), "n\0", "", &file),
        Err(IngestError::BadName)
    );
}

#[test]
fn cwe_400_an_oversized_upload_is_refused_before_it_is_hashed_or_decoded() {
    let codec = Fixed::new(|| Err(Refusal::new("reached")));
    let limits = GalleryLimits {
        max_input_bytes: 10,
        ..default()
    };
    let mut shelf = Shelf::default();
    let upload = Upload {
        name: "",
        caption: "",
        bytes: &gif(1, 1, 1),
    };
    let result = ingest(&mut shelf, &At(0), &[&codec], &limits, &upload);
    assert_eq!(result, Err(IngestError::TooLarge));
    assert_eq!((codec.calls.get(), shelf.calls.borrow().len()), (0, 0));
}

#[test]
fn cwe_789_a_header_claiming_gigabytes_never_reaches_the_decoder() {
    // The decoder on main would try to allocate about 50 GB and abort.
    assert!(65535u64 * 65535 > default().max_pixels);
    assert_eq!(
        post(&mut Shelf::default(), &default(), "f", "", HUGE_JPEG),
        Err(IngestError::TooManyPixels)
    );
    for codec in [&JPEG as &dyn image_oracle::CodecUnderTest, &GIF] {
        let file = if codec.format() == gallery_corpus::Format::Jpeg {
            HUGE_JPEG.to_vec()
        } else {
            claims(65535, 65535)
        };
        assert_eq!(
            codec.decode(&file).unwrap_err().message(),
            "declared size over the gallery limit"
        );
    }
}

#[test]
fn cwe_834_a_walk_over_empty_segments_ends() {
    let mut jpeg = b"\xff\xd8".to_vec();
    jpeg.extend(b"\xff\xe0\0\x02".repeat(10_000));
    assert_eq!(declared_pixels(gallery_corpus::Format::Jpeg, &jpeg), 0);
    let mut gif_file = b"GIF89a\x01\0\x01\0\0\0\0".to_vec();
    gif_file.extend(b"\x21\x01\0".repeat(10_000));
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &gif_file), 1);
}

#[test]
fn cwe_674_nothing_recurses_over_many_segments() {
    let mut jpeg = b"\xff\xd8".to_vec();
    jpeg.extend(b"\xff\xfe\0\x02".repeat(100_000));
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || declared_pixels(gallery_corpus::Format::Jpeg, &jpeg))
        .unwrap();
    assert_eq!(worker.join().unwrap(), 0);
}

#[test]
fn cwe_22_a_traversing_upload_name_is_only_data() {
    let mut shelf = Shelf::default();
    post(&mut shelf, &default(), "../../x", "", &gif(1, 1, 1)).unwrap();
    for key in shelf.items.borrow().keys() {
        let digest = key.split('.').next().unwrap();
        assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

#[test]
fn cwe_23_relative_traversal_is_refused_by_the_directory_store() {
    let dir = scratch("cwe23");
    std::fs::write(dir.join("secret"), b"s").unwrap();
    std::fs::create_dir(dir.join("root")).unwrap();
    // Unguarded, the join reaches the file.
    assert!(dir.join("root").join("../secret").exists());
    let mut store = DirStore::new(dir.join("root"));
    assert_eq!(
        ByteStore::read(&store, "../secret", 9),
        Err(StoreError::BadName)
    );
    assert_eq!(store.write("../secret", b"x"), Err(StoreError::BadName));
    assert_eq!(std::fs::read(dir.join("secret")).unwrap(), b"s");
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn cwe_59_links_out_of_the_gallery_are_not_followed() {
        let dir = scratch("cwe59");
        let root = dir.join("root");
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(dir.join("outside/secret"), b"s").unwrap();
        symlink(dir.join("outside/secret"), root.join("leaf")).unwrap();
        symlink(dir.join("outside"), root.join("sub")).unwrap();
        symlink(dir.join("outside/secret"), root.join("item.tmp")).unwrap();
        // Unguarded, a plain read follows the link.
        assert_eq!(std::fs::read(root.join("leaf")).unwrap(), b"s");
        let mut store = DirStore::new(&root);
        assert_eq!(ByteStore::read(&store, "leaf", 9), Err(StoreError::BadName));
        assert_eq!(
            ByteStore::read(&store, "sub/secret", 9),
            Err(StoreError::BadName)
        );
        store.write("item", b"new").unwrap();
        store.write("leaf", b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("outside/secret")).unwrap(), b"s");
    }

    #[test]
    fn cwe_367_the_temporary_file_is_created_exclusively() {
        // A link planted at the temporary name before the write is removed, and
        // the new file is opened with create_new, which fails on any link that
        // appears in between.
        let dir = scratch("cwe367");
        std::fs::write(dir.join("victim"), b"v").unwrap();
        symlink(dir.join("victim"), dir.join("a.tmp")).unwrap();
        DirStore::new(&dir).write("a", b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("victim")).unwrap(), b"v");
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"new");
    }
}

fn request() -> ProcessRequest<'static> {
    ProcessRequest {
        tool: Tool::Djpeg,
        args: Tool::Djpeg.args(),
        stdin: b"",
        max_stdout: 64,
        deadline_ms: 30_000,
    }
}

#[test]
fn cwe_426_a_tool_is_never_looked_up_on_the_search_path() {
    for name in ["djpeg", "./djpeg", "bin/djpeg", ""] {
        let runner = SystemRunner::new(ToolPaths {
            djpeg: Some(name.to_string()),
            giftext: None,
            giftopnm: None,
        });
        assert_eq!(runner.run(&request()), Err(RunError::Spawn), "{name}");
    }
}

#[test]
fn cwe_78_shell_syntax_in_a_tool_path_is_not_interpreted() {
    let marker = scratch("cwe78").join("marker");
    let runner = SystemRunner::new(ToolPaths {
        djpeg: Some(format!("/bin/true; touch {}", marker.display())),
        giftext: None,
        giftopnm: None,
    });
    assert_eq!(runner.run(&request()), Err(RunError::Spawn));
    assert!(!marker.exists());
}

#[test]
fn cwe_88_a_value_that_looks_like_a_flag_is_not_one() {
    let mut host = FakeHost::default();
    host.files.insert("-rf".into(), gif(1, 1, 1));
    let args: Vec<String> = [
        "ingest",
        "--gallery",
        "g",
        "--caption",
        "--corpus",
        "--",
        "-rf",
    ]
    .map(String::from)
    .to_vec();
    let mut out = Vec::new();
    assert_eq!(run(&args, &host, &mut out), 0);
    let items = host.shelf.items.borrow();
    let record = items.iter().find(|(k, _)| k.ends_with(".post")).unwrap().1;
    assert!(record.ends_with(b"\t-rf\t--corpus\n"));
}

#[test]
fn cwe_209_errors_do_not_quote_names_captions_or_content() {
    let error = post(
        &mut Shelf::default(),
        &default(),
        "SECRET-NAME\n",
        "SECRET-CAPTION",
        b"SECRET",
    )
    .unwrap_err();
    assert!(!format!("{error} {error:?}").contains("SECRET"));
}

#[test]
fn cwe_770_posts_and_pixels_are_capped() {
    let limits = GalleryLimits {
        max_posts: 2,
        ..default()
    };
    let mut shelf = Shelf::default();
    for level in 0..2 {
        post(&mut shelf, &limits, "f", "", &gif(1, 1, level)).unwrap();
    }
    assert_eq!(
        post(&mut shelf, &limits, "f", "", &gif(1, 1, 2)),
        Err(IngestError::Full)
    );
    // The store itself is listed with a cap.
    let mut flood = Shelf::default();
    for i in 0..17 {
        flood.write(&format!("junk{i}"), b"").unwrap();
    }
    assert_eq!(
        post(&mut flood, &limits, "f", "", &gif(1, 1, 9)),
        Err(IngestError::Store(StoreError::TooLarge { limit: 16 }))
    );
}

#[test]
fn cwe_436_the_content_decides_the_format_not_the_name() {
    let posted = post(
        &mut Shelf::default(),
        &default(),
        "photo.jpg",
        "",
        &gif(3, 2, 1),
    )
    .unwrap();
    assert_eq!((posted.width, posted.height), (3, 2));
}

#[test]
fn cwe_252_a_damaged_decode_is_never_posted() {
    let damaged = Fixed::new(|| {
        Ok(Decoded {
            image: picture(1, 1),
            damaged: true,
        })
    });
    let upload = Upload {
        name: "",
        caption: "",
        bytes: &gif(1, 1, 1),
    };
    let mut shelf = Shelf::default();
    let result = ingest(&mut shelf, &At(0), &[&damaged], &default(), &upload);
    assert_eq!(result, Err(IngestError::Damaged));
    assert!(shelf.items.borrow().is_empty());
}

#[test]
fn cwe_409_a_small_file_declaring_a_huge_picture_is_never_expanded() {
    let file = claims(4096, 4096);
    assert!(file.len() < 1024);
    let limits = GalleryLimits {
        max_pixels: 4096 * 4096 - 1,
        ..default()
    };
    assert_eq!(
        post(&mut Shelf::default(), &limits, "f", "", &file),
        Err(IngestError::TooManyPixels)
    );
}

#[test]
fn cwe_130_a_block_length_past_the_end_is_refused() {
    let mut file = gif(4, 4, 1);
    let at = file.len() - 4;
    file.truncate(at);
    file.push(0xFF); // promises 255 bytes that are not there
    assert!(matches!(
        post(&mut Shelf::default(), &default(), "f", "", &file),
        Err(IngestError::Refused(_))
    ));
}

#[test]
fn cwe_1287_a_jpeg_tag_on_a_gif_body_is_refused() {
    let mut file = gif(2, 2, 1);
    file[..3].copy_from_slice(b"\xff\xd8\xff");
    assert!(matches!(
        post(&mut Shelf::default(), &default(), "f", "", &file),
        Err(IngestError::Refused(_))
    ));
}

#[test]
fn cwe_250_no_program_is_asked_for_unless_the_user_names_one() {
    let host = FakeHost::default();
    let args: Vec<String> = ["check", "--corpus", "c"].map(String::from).to_vec();
    run(&args, &host, &mut Vec::new());
    assert!(host.tools.borrow().is_empty());
    assert!(host.shelf.calls.borrow().is_empty(), "check writes nothing");
}
