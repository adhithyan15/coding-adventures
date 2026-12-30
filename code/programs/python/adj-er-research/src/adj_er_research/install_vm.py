"""Fetch and verify the four Python sources required for NN58 training."""

import argparse
import hashlib
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

REVISION = "cd25f1c959038d253d99e8a5962073ce7cfae4cd"
BASE = f"https://raw.githubusercontent.com/adhithyan15/coding-adventures/{REVISION}/code/packages/python"
DEFAULT_DIR = Path(".vm-source").resolve()
SHA256 = {
    "multi_directed_graph/__init__.py": "2831aae360fa231bbdf42516c641d76abf2ecc9afb82fb76a7972d6c3934ab7b",
    "multi_directed_graph/multi_directed_graph.py": "f7897fcadd4383a794ee94cb5009b103761cd15407b1616336d90680724c75ff",
    "neural_network/__init__.py": "ea3f7c277d04d38b70fdd015b2a432342b82831ae2e0fc90cd56a5bf4d0df4e3",
    "neural_graph_vm/__init__.py": "c2e1873c68aa352c430ea844e8155d411a7b60e71acc5ec13193c22cca7e7be6",
}


def verify(name, data):
    if hashlib.sha256(data).hexdigest() != SHA256[name]:
        raise RuntimeError(f"SHA-256 mismatch for {name} at pinned revision {REVISION}")


def install(directory):
    """Reuse verified files offline. Publish downloads only after all hashes match."""
    directory.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=directory) as temp:
        pending = []
        for name in SHA256:
            target = directory / name
            if target.exists():
                verify(name, target.read_bytes())
                continue
            package = name.split("/")[0].replace("_", "-")
            with urlopen(f"{BASE}/{package}/src/{name}", timeout=30) as response:
                data = response.read()
            verify(name, data)
            staged = Path(temp) / name
            staged.parent.mkdir(exist_ok=True)
            staged.write_bytes(data)
            pending.append((staged, target))
        for staged, target in pending:
            target.parent.mkdir(exist_ok=True)
            staged.replace(target)


def prepare_imports():
    """Prefer installed wheels. Verify every source before importing any NN58 code."""
    for name in SHA256:
        package, filename = name.split("/")
        spec = find_spec(package)
        if not spec or not spec.origin:
            raise ImportError(
                f"Missing {package}. Run python -m adj_er_research.install_vm and add the printed directory to PYTHONPATH"
            )
        verify(name, Path(spec.origin).with_name(filename).read_bytes())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--directory",
        type=Path,
        default=DEFAULT_DIR,
        help="Add this directory to PYTHONPATH before training",
    )
    destination = parser.parse_args().directory.resolve()
    install(destination)
    print(destination)
