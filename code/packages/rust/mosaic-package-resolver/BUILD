cargo test -p mosaic-package-resolver -- --nocapture
# The child-name timing in read_cost.rs is ignored in debug: unoptimised, it
# cannot tell the fixed code from the old under load (#22434). Run it optimised.
cargo test -p mosaic-package-resolver --release --test read_cost -- --nocapture
