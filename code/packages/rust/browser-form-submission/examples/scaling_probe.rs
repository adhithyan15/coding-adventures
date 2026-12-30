//! How does the cost of a page grow with its size?
//!
//! Every page here is untrusted input, so every step from bytes to a planned
//! submission has to stay linear (or n log n) in it. This tool builds each
//! page shape that has stressed a step before at sizes n, 2n, 4n and 8n, times
//! each step, and prints how much longer each doubling took:
//!
//! ```text
//!   ratio about 2    linear
//!   ratio about 2.2  n log n
//!   ratio about 4    quadratic: something scans once per record
//!   ratio about 8    cubic
//! ```
//!
//! It is a tool for reviewers, not a test: wall-clock times belong to a
//! machine, so nothing here passes or fails a build. Run it optimised, on a
//! quiet machine:
//!
//! ```text
//!   cargo run --release -p browser-form-submission --example scaling_probe
//!   cargo run --release -p browser-form-submission --example scaling_probe -- radios
//! ```
//!
//! A first argument keeps only the shapes whose name contains it (`''` keeps
//! all), and a second multiplies every size, to tell a real growth rate from
//! the noise of a short step or a cache filling up. It lives in this
//! crate because planning is the last step and depends on all the others.

use browser_form_controls::BrowserControlModel;
use browser_form_submission::{check_form_validity, dispatch_request_submit};
use coding_adventures_html_parser::{
    parse_html, BrowserContentTree, BrowserDocument, BrowserRenderTree,
};
use std::hint::black_box;
use std::time::Instant;

const URL: &str = "http://example.test/page";

/// The steps a page goes through, in order.
const STEPS: [&str; 6] = ["parse", "document", "content", "render", "model", "plan"];

/// A page of size `n`: the builder and the smallest `n` measured.
struct Shape {
    name: &'static str,
    base: usize,
    build: fn(usize) -> String,
}

/// `count` copies of `piece(index)`.
fn each(count: usize, piece: impl Fn(usize) -> String) -> String {
    (0..count).map(piece).collect()
}

/// `n` handler attributes, the names all different.
fn handlers(n: usize) -> String {
    each(n, |i| format!(" onx{i}=f"))
}

const SHAPES: &[Shape] = &[
    // Items that all name the same childless elements.
    Shape {
        name: "childless-itemref-targets",
        base: 1000,
        build: |n| {
            "<p id=t itemprop=x></p><meta id=u itemprop=y content=z>".to_string()
                + &each(n, |_| "<div itemscope itemref='t u'></div>".into())
        },
    },
    Shape {
        name: "spanning-cells",
        base: 1000,
        build: |n| {
            "<table>".to_string() + &each(n, |_| "<tr><td rowspan=65534>a<td colspan=1000>b".into())
        },
    },
    // Columns taken and left free alternately, so the ranges stay apart.
    Shape {
        name: "fragmented-column-ranges",
        base: 500,
        build: |n| {
            "<table><tr>".to_string()
                + &each(n, |_| "<td rowspan=65534>a<td>b".into())
                + &each(n, |_| "<tr><td>c".into())
        },
    },
    // One element with many handlers lends them to every record sharing its id.
    Shape {
        name: "shared-id-many-handlers",
        base: 500,
        build: |n| {
            let first = handlers(n);
            format!("<form><div id=x{first}></div><input id=x{first}>")
                + &each(n, |_| {
                    "<input id=x name=a><div id=x contenteditable>e</div>\
                     <div id=x role=scrollbar tabindex=0>s</div>\
                     <iframe name=x allowfullscreen></iframe>"
                        .into()
                })
        },
    },
    Shape {
        name: "aria-owns-many-items",
        base: 1000,
        build: |n| {
            format!(
                "<div role=listbox aria-owns='{}'>",
                each(n, |_| "a ".into())
            ) + &each(n, |i| format!("<div role=option id=o{i}>o</div>"))
        },
    },
    Shape {
        name: "long-caption-many-cells",
        base: 1000,
        build: |n| {
            format!("<table><caption>{}</caption><tr>", "caption ".repeat(n))
                + &each(n, |_| "<td>c".into())
        },
    },
    Shape {
        name: "many-itemprop-names",
        base: 1000,
        build: |n| {
            format!(
                "<div itemscope><a href=x itemprop='{}'>v</a></div>",
                each(n, |i| format!("p{i} "))
            )
        },
    },
    Shape {
        name: "shared-id-inputs",
        base: 1000,
        build: |n| {
            "<form>".to_string()
                + &each(n, |_| {
                    "<label for=x>l</label><input id=x name=x>\
                     <output for=x name=x></output>"
                        .into()
                })
        },
    },
    Shape {
        name: "nested-details",
        base: 1000,
        build: |n| "<details><summary>s</summary>".repeat(n),
    },
    Shape {
        name: "select-via-object",
        base: 500,
        build: |n| "<form>".to_string() + &"<select name=s><option><object>".repeat(n),
    },
    Shape {
        name: "nested-labels",
        base: 1000,
        build: |n| "<form>".to_string() + &"<label>word <input name=a>".repeat(n),
    },
    Shape {
        name: "many-inputs-one-form",
        base: 1000,
        build: |n| {
            "<form action=/s>".to_string()
                + &each(n, |i| {
                    format!(
                        "<input name=n{i} dirname=d{i} value=v><input name=same required value=v>\
                         <select name=s{i}><option>a</select>\
                         <input type=radio name=r{i} required checked>\
                         <textarea name=t pattern=.*>x</textarea>"
                    )
                })
        },
    },
    Shape {
        name: "hidden-and-rendered-radios",
        base: 1000,
        build: |n| {
            "<form novalidate>".to_string()
                + &each(n, |i| {
                    format!("<input hidden type=radio name=h{i} checked>")
                })
                + &each(n, |i| format!("<input type=radio name=g{i} required>"))
        },
    },
    Shape {
        name: "many-handler-elements",
        base: 1000,
        build: |n| {
            "<body onload=f>".to_string()
                + &each(n, |i| {
                    format!("<div id=d{i} onclick=f ondrag=f onscroll=f oncopy=f>d</div>")
                })
        },
    },
    // Forms the lookups must not scan one at a time.
    Shape {
        name: "many-forms",
        base: 1000,
        build: |n| {
            each(n, |i| {
                format!("<form id=f{i} autocomplete=off><input name=a></form>")
            })
        },
    },
    Shape {
        name: "shared-popover-and-commands",
        base: 1000,
        build: |n| {
            each(n, |_| {
                "<div id=p popover>p</div><button popovertarget=p>b</button>".into()
            })
        },
    },
    Shape {
        name: "many-options-selected",
        base: 2000,
        build: |n| {
            "<form><select multiple name=m>".to_string() + &each(n, |_| "<option selected>o".into())
        },
    },
    Shape {
        name: "many-datalist-controls",
        base: 1000,
        build: |n| {
            "<form><datalist id=d>".to_string()
                + &each(n, |_| "<input name=a list=d>".into())
                + "</datalist>"
                + &each(n, |_| "<input name=a list=d>".into())
        },
    },
];

/// Milliseconds each step takes on `source`.
fn measure(source: &str) -> [f64; STEPS.len()] {
    let mut times = [0.0; STEPS.len()];
    let mut clock = Instant::now();
    let mut lap = |step: usize| {
        times[step] = clock.elapsed().as_secs_f64() * 1000.0;
        clock = Instant::now();
    };
    let parsed = parse_html(source).expect("a probe page parses");
    lap(0);
    let document = BrowserDocument::from_document(&parsed);
    lap(1);
    black_box(BrowserContentTree::from_document(&parsed));
    lap(2);
    let render = BrowserRenderTree::from_document(&parsed);
    lap(3);
    let model = BrowserControlModel::from_render_tree(&render);
    lap(4);
    // The first form is the one every shape with controls fills.
    if !document.forms.is_empty() {
        black_box(check_form_validity(&document, &model, 0, |_| {}).ok());
        black_box(dispatch_request_submit(&document, &model, 0, None, URL, |_| {}).ok());
    }
    lap(5);
    black_box((document, model));
    times
}

/// The least of three runs, step by step: the run the machine disturbed least.
fn best(source: &str) -> [f64; STEPS.len()] {
    let mut best = [f64::INFINITY; STEPS.len()];
    for _ in 0..3 {
        for (kept, time) in best.iter_mut().zip(measure(source)) {
            *kept = kept.min(time);
        }
    }
    best
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let only = arguments.next().unwrap_or_default();
    let scale: usize = arguments
        .next()
        .map_or(1, |scale| scale.parse().expect("the scale is a number"));
    println!("shape / step: ms at n, then the ratio of each doubling (n, 2n, 4n, 8n)");
    for shape in SHAPES.iter().filter(|shape| shape.name.contains(&only)) {
        let runs: Vec<[f64; STEPS.len()]> = [1, 2, 4, 8]
            .iter()
            .map(|times| best(&(shape.build)(shape.base * scale * times)))
            .collect();
        println!("\n{} (n = {})", shape.name, shape.base * scale);
        for (step, name) in STEPS.iter().enumerate() {
            let ratios: Vec<String> = runs
                .windows(2)
                .map(|pair| format!("{:5.2}", pair[1][step] / pair[0][step].max(1e-6)))
                .collect();
            println!(
                "  {name:<9} {:9.3} -> {:9.3} ms   {}",
                runs[0][step],
                runs[3][step],
                ratios.join(" ")
            );
        }
    }
}
