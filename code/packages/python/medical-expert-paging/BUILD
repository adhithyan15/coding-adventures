# build-tool: deps=python/medical-artifact-transport
uv venv --quiet --clear
uv pip install --no-deps -e ../medical-artifact-transport --quiet
uv pip install --no-deps -e . --quiet
.venv/bin/python -c "import medical_expert_paging"
PYTHONPATH="src:../medical-artifact-transport/src" .venv/bin/python -S -m unittest discover -s tests -v
