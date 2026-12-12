//! Capture Venture's visual fixtures as PNG files.
//!
//! Usage: `capture [OUTDIR] [FIXTURE]`
//!
//! `FIXTURE` picks which fixture page is rendered (default `default`):
//!
//! | name                    | page                                              |
//! |-------------------------|---------------------------------------------------|
//! | `default`               | the main fixture: block, inline, image, `<pre>`   |
//! | `subresource-lifecycle` | the same page after imported CSS and images load  |
//! | `grid`, `flex`, `table`, `float`, `positioned` | one layout mode each       |
//!
//! Every fixture uses the crate's synthetic `DeterministicFont`, so the glyphs
//! are placeholder boxes: these are layout checks, not legible pages.  The
//! web-site screenshots (`code/sites/products/data/screenshots/venture/`) are
//! produced by running this example, and each records the command used.

use std::path::PathBuf;

use venture_browser_visual_fixtures as fixtures;

const ORIGIN: &str = "http://venture.test";

fn main() {
    let mut args = std::env::args_os().skip(1);
    let output = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/venture-visuals"));
    let fixture = args
        .next()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "default".to_string());

    let capture = match fixture.as_str() {
        "default" => fixtures::capture(ORIGIN),
        "subresource-lifecycle" => {
            fixtures::capture_subresource_lifecycle(ORIGIN).map(|run| run.completed)
        }
        "grid" => fixtures::load_grid_page(ORIGIN).and_then(fixtures::capture_page),
        "flex" => fixtures::load_flex_page(ORIGIN).and_then(fixtures::capture_page),
        "table" => fixtures::load_table_page(ORIGIN).and_then(fixtures::capture_page),
        "float" => fixtures::load_float_page(ORIGIN).and_then(fixtures::capture_page),
        "positioned" => fixtures::load_positioned_page(ORIGIN).and_then(fixtures::capture_page),
        other => {
            eprintln!(
                "unknown fixture {other:?}; expected default, subresource-lifecycle, grid, flex, table, float or positioned"
            );
            std::process::exit(2);
        }
    }
    .expect("capture Venture visual fixture");

    // The default fixture has a fixed geometry contract; the others are
    // layout-only pages, so only the default is asserted.
    if fixture == "default" {
        capture.assert_valid();
    }
    capture.write_pngs(&output).expect("write fixture PNGs");
    println!("{}", capture.describe());
    println!("wrote screenshots to {}", output.display());
}
