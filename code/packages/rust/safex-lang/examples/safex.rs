//! `cargo run -p safex-lang --example safex -- 'SOURCE' ['INPUT']`: explain a
//! pattern, and run it on an input.

use safex_lang::{compile, explain, Options, Parameters};

fn main() {
    let mut args = std::env::args().skip(1);
    let source = args.next().unwrap_or_default();
    let options = Options::default();
    match explain(&source, &Parameters::new(), &options) {
        Ok(text) => print!("{text}"),
        Err(e) => println!("{e:?}"),
    }
    if let Some(input) = args.next() {
        match compile(&source, None, &Parameters::new(), &options) {
            Ok(p) => println!("{:?}", p.find(&input)),
            Err(e) => println!("{e}"),
        }
    }
}
