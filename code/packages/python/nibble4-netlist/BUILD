uv venv --quiet --clear
uv pip install -e ../logic-gates -e ../arithmetic -e ../clock -e ../intel4004-gatelevel -e ../hdl-ir -e ../gate-netlist-format -e ../hardware-vm -e ".[dev]" --quiet
.venv/bin/python -m pytest tests/ -v
