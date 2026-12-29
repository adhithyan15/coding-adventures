# build-tool: deps=python/pixel_container,python/lzss,python/zip,python/image_point_ops,python/image_geometric_transforms,python/matrix,python/image_codec_png
# needs-toolchain: python
uv venv --quiet --clear --python 3.12
uv pip install --python .venv/bin/python pytest pytest-cov ruff --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/pixel_container --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/lzss --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/zip --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/image_point_ops --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/image_geometric_transforms --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/matrix --quiet
uv pip install --python .venv/bin/python -e ../../../packages/python/image_codec_png --quiet
uv pip install --python .venv/bin/python -e . --quiet
PYTHONPATH="src" .venv/bin/python -m pytest tests/ -v --cov=digit_png --cov-branch --cov-fail-under=95 --cov-report=term-missing
PYTHONPATH="src" .venv/bin/python -m ruff check src/ tests/
PYTHONPATH="src" .venv/bin/python -m ruff format --check src/ tests/
