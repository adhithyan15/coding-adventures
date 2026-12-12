# Hash Mermaid test fixtures read by TypeScript and Rust consumers

The canonical language source-input registry now includes `.mmd` files below
TypeScript and Rust package `tests/` trees. The Mermaid image tests read the
source fixtures, and the Rust bridge embeds its golden inputs. Same-length
fixture mutations change the owning package hash, exact restores restore the
hash, and fixture-only paths select the package that reads them. Same-suffix
files outside the `tests/` subtree remain excluded.
