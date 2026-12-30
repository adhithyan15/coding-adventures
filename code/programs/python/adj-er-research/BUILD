# build-tool: deps=python/multi-directed-graph,python/neural-network,python/neural-graph-vm
# needs-toolchain: python
uv venv --quiet --clear --python 3.12
uv pip install --python .venv/bin/python pytest pytest-cov ruff numpy==2.2.6 --quiet
PYTHONPATH="src:../../../packages/python/multi-directed-graph/src:../../../packages/python/neural-network/src:../../../packages/python/neural-graph-vm/src" .venv/bin/python -m adj_er_research.vm_head
PYTHONPATH="src:../../../packages/python/multi-directed-graph/src:../../../packages/python/neural-network/src:../../../packages/python/neural-graph-vm/src" .venv/bin/python -m pytest tests/ -v --cov=adj_er_research --cov-report=term-missing
.venv/bin/python -m ruff check src/ tests/
