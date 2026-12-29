uv venv --quiet --clear
uv pip install --no-deps -e . --quiet
.venv/bin/python -c "import medical_paired_bootstrap"
PYTHONPATH=src .venv/bin/python -S -m unittest discover -s tests -v
