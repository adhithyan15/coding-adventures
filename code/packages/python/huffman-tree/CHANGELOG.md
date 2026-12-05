# Changelog — huffman-tree (Python)

## Unreleased

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_huffman_tree.py`).
- Pin the canonical and Windows BUILD environments to Python 3.13 so the
  standalone recipe can install the Python >=3.12 heap prerequisite.

## 0.1.0 — 2026-04-11

### Added
- `HuffmanTree.build(weights)` — greedy min-heap construction from (symbol, frequency) pairs
- `code_table()` — returns {symbol: bit_string} map
- `code_for(symbol)` — returns bit string for a single symbol or None
- `canonical_code_table()` — DEFLATE-style canonical codes from lengths
- `decode_all(bits, count)` — decode exactly N symbols from a bit string
- `weight()`, `depth()`, `symbol_count()`, `leaves()`, `is_valid()` inspection methods
- Deterministic tie-breaking: weight → leaf-before-internal → symbol value → insertion order
- Full unit test suite with >90% coverage
