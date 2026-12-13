//! Capture the preserved early CERN World Wide Web project page through
//! Venture's production navigation, page, layout, text, and Cairo paint path.
//!
//! Usage: `cargo run -p venture-browser-cairo --example capture_historical_cern -- <output-dir>`

#[cfg(target_os = "linux")]
fn main() {
    use std::{fs, path::PathBuf};

    use venture_browser_cairo::CairoBrowserHost;
    use venture_browser_core::BrowserFetchResponse;

    const URL: &str = "http://info.cern.ch/hypertext/WWW/TheProject.html";
    const SOURCE: &[u8] = include_bytes!("../tests/fixtures/cern-theproject-2013.txt");

    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/venture-cern-capture"));
    fs::create_dir_all(&output).expect("create capture output directory");

    let fetcher = |requested_url: &str| {
        if requested_url != URL {
            return Err(format!("capture fixture does not contain {requested_url}"));
        }
        Ok(BrowserFetchResponse::new(
            URL,
            200,
            Some("text/html; charset=us-ascii".to_string()),
            SOURCE.to_vec(),
        ))
    };
    // This is the actual Venture host. Only its transport boundary is replaced
    // with the immutable archived document so capture does not depend on CERN
    // uptime or on redirects that may now serve a different page.
    let host = CairoBrowserHost::new_with_fetcher(URL, 800.0, 600.0, Box::new(fetcher))
        .expect("load pinned historical document through Venture");
    let props = host.props();
    assert_eq!(props.address, URL, "address bar should show requested URL");
    assert_eq!(props.page_title, "The World Wide Web project");

    let (width, height, rgba) = host.render_rgba().expect("render Venture Cairo frame");
    assert_eq!(width, 800);
    assert_eq!(height, 600);
    let png = png::encode_png_rgba(width, height, &rgba);
    let path = output.join("historical-cern-project.png");
    fs::write(&path, png).expect("write Venture PNG");
    println!(
        "captured url={URL} status=200 title={:?} viewport={width}x{height} output={}",
        props.page_title,
        path.display()
    );
    if let Some(metrics) = host.scroll_metrics() {
        println!(
            "page viewport_height={} content_height={} max_scroll_y={}",
            metrics.viewport_height, metrics.content_height, metrics.max_offset_y
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("this capture is the Linux Cairo ASCII baseline; run it on Linux");
    std::process::exit(2);
}
