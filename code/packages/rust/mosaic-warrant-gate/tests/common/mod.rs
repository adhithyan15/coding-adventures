//! The three pilots, compiled into the tests (no file system at run time).

#![allow(dead_code)] // each test binary uses its own part of this

use std::collections::BTreeMap;

use mosaic_warrant_gate::sources::Sources;
use mosaic_warrant_gate::{ComponentFiles, Diagnostic};

macro_rules! toolkit {
    ($file:expr) => {
        include_str!(concat!("../../../../mosaic/mosaic-pkg-toolkit/src/", $file))
    };
}

macro_rules! pilot {
    ($export:literal, $dir:literal) => {
        component(
            $export,
            concat!("code/specs/contracts/", $dir, "/", $dir, ".warrant"),
            include_str!(concat!(
                "../../../../../specs/contracts/",
                $dir,
                "/",
                $dir,
                ".warrant"
            )),
            [
                toolkit!(concat!($export, ".mil")),
                toolkit!(concat!($export, ".mll")),
                toolkit!(concat!($export, ".light.msl")),
                toolkit!(concat!($export, ".dark.msl")),
                toolkit!(concat!($export, ".stories.json")),
            ],
        )
    };
}

fn component(export: &str, contract_path: &str, contract: &str, src: [&str; 5]) -> ComponentFiles {
    let [mil, mll, light, dark, stories] = src;
    let file = |suffix: &str, text: &str| (format!("src/{export}.{suffix}"), text.to_string());
    ComponentFiles {
        package: "mosaic-pkg-toolkit".to_string(),
        export: export.to_string(),
        contract_path: contract_path.to_string(),
        contract: contract.as_bytes().to_vec(),
        sources: Sources {
            mil: file("mil", mil),
            mll: file("mll", mll),
            themes: BTreeMap::from([
                ("light".to_string(), file("light.msl", light)),
                ("dark".to_string(), file("dark.msl", dark)),
            ]),
        },
        stories: Some(file("stories.json", stories)),
    }
}

pub fn button() -> ComponentFiles {
    pilot!("Button", "mosaic-pilot-button")
}
pub fn segmented() -> ComponentFiles {
    pilot!("SegmentedControl", "mosaic-pilot-segmented-control")
}
pub fn accordion() -> ComponentFiles {
    pilot!("Accordion", "mosaic-pilot-accordion")
}
pub fn pilots() -> [ComponentFiles; 3] {
    [button(), segmented(), accordion()]
}

pub fn contract_text(files: &ComponentFiles) -> String {
    String::from_utf8(files.contract.clone()).expect("pilot is UTF-8")
}

/// Replace the first `old` that is not in a comment line. `comment` is the
/// line-comment opener of the file; `keep` rescues lines that start with it
/// but are data (`--|`).
pub fn edit(text: &str, comment: &str, keep: &str, old: &str, new: &str) -> String {
    let mut done = false;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim_start();
            let plain_comment =
                trimmed.starts_with(comment) && (keep.is_empty() || !trimmed.starts_with(keep));
            if !done && !plain_comment && line.contains(old) {
                done = true;
                line.replacen(old, new, 1)
            } else {
                line.to_string()
            }
        })
        .collect();
    let out = lines.join("\n");
    if done {
        out
    } else {
        // An edit that spans a line break.
        assert!(text.contains(old), "nothing to edit: {old}");
        text.replacen(old, new, 1)
    }
}

pub fn report(diagnostics: &[Diagnostic]) -> String {
    diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}
