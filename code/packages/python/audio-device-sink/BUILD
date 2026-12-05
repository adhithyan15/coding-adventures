# build-tool: deps=python/test-bootstrap
uv venv .venv --quiet --no-project --clear
uv pip install --python .venv ruff --quiet
cargo build --release
.venv/bin/python scripts/check_staged_extension.py
