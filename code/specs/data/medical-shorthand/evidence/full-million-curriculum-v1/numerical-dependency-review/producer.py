"""Capture a concrete numerical dependency proposal without installing anything.

Read the running experiment's existing distribution metadata, resolve its actual
default/required-extra closure, and download matching published Linux wheels.
Hash checks bind downloaded bytes to public PyPI metadata, not to authorship or
clinical approval. License text is retained for owner review. No allowlist or
central constraint is changed and no downloaded package is imported/executed.
"""

import hashlib
import importlib.metadata as metadata
import json
import platform
import struct
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path, PurePosixPath
from email.parser import BytesParser

from packaging.markers import default_environment
from packaging.requirements import Requirement
from packaging.tags import sys_tags
from packaging.utils import canonicalize_name, parse_wheel_filename
from packaging.version import Version

WORK = Path("/workspace/medical-extractor-design")
ROOT = WORK / "medical-numeric-dependency-review-v2"
SELF = Path(__file__).read_bytes()
ROOTS = {"numpy": "2.2.6", "jax": "0.4.38", "jaxlib": "0.4.38", "optax": "0.2.4", "chex": "0.1.90"}
configuration_raw = (WORK / "full-million-reader-v1/config.json").read_bytes()
configuration = json.loads(configuration_raw)
if configuration["runtime"]["packages"] != ROOTS:
    raise RuntimeError("proposal roots differ from the frozen experiment runtime")
qualified = configuration["runtime"]
if (platform.python_version() != qualified["python"] or platform.system() != qualified["system"]
        or platform.machine() != qualified["machine"] or sys.implementation.name != "cpython"
        or qualified["system"] != "Linux" or platform.python_version().split(".")[:2] != ["3", "12"]):
    raise RuntimeError("proposal interpreter/platform differs from the qualified Linux CPython3.12 runtime")
marker_environment = default_environment()
ROOT.mkdir(mode=0o700)
(ROOT / "wheels").mkdir(mode=0o700)
(ROOT / "licenses").mkdir(mode=0o700)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def publish(name, data):
    p = PurePosixPath(name)
    if p.is_absolute() or ".." in p.parts or "\\" in name:
        raise RuntimeError("unsafe owned proposal path")
    path = ROOT / name
    path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
    if any(p.is_symlink() for p in path.parents):
        raise RuntimeError("proposal output parent link rejected")
    with path.open("xb") as stream:
        stream.write(data)


def public_json(url):
    selected = urllib.parse.urlsplit(url)
    if selected.scheme != "https" or selected.netloc != "pypi.org":
        raise RuntimeError("unexpected public metadata authority")
    with urllib.request.urlopen(url, timeout=30) as response:
        data = response.read(8 * 1024 * 1024 + 1)
        final = urllib.parse.urlsplit(response.url)
    if len(data) > 8 * 1024 * 1024 or final.scheme != "https" or final.netloc != "pypi.org":
        raise RuntimeError("public metadata budget/redirect differs")
    return data, json.loads(data)


def preflight_wheel(path):
    """Admit a bounded ordinary ZIP directory before ZipFile builds objects."""
    size = path.stat().st_size
    with path.open("rb") as stream:
        stream.seek(max(0, size - 65557))
        tail = stream.read(65557)
        at = tail.rfind(b"PK\x05\x06")
        if at < 0 or len(tail) - at < 22:
            raise RuntimeError("ordinary wheel directory terminator missing")
        _, disk, directory_disk, on_disk, count, length, offset, comment = struct.unpack_from("<4s4H2IH", tail, at)
        end = size - len(tail) + at
        if (disk or directory_disk or on_disk != count or not 1 <= count <= 16000
                or not 46 <= length <= 8 * 1024 * 1024 or offset + length != end
                or at + 22 + comment != len(tail)):
            raise RuntimeError("wheel central directory count/allocation/layout exceeds profile")
        stream.seek(offset)
        directory = stream.read(length)
    position, observed = 0, 0
    while position < len(directory):
        if len(directory) - position < 46 or directory[position:position + 4] != b"PK\x01\x02":
            raise RuntimeError("wheel central directory record differs")
        names, extra, note = struct.unpack_from("<3H", directory, position + 28)
        position += 46 + names + extra + note
        observed += 1
        if not 1 <= names <= 4096 or position > len(directory) or observed > 16000:
            raise RuntimeError("wheel central directory record budget exceeded")
    if observed != count:
        raise RuntimeError("wheel directory observed count differs")
    return count


installed_snapshots = {}
installed_bytes = 0


def installed(name):
    global installed_bytes
    if name not in installed_snapshots:
        if len(installed_snapshots) >= 64:
            raise RuntimeError("installed metadata package budget exceeded")
        text = metadata.distribution(name).read_text("METADATA")
        if text is None:
            raise RuntimeError("installed metadata missing")
        data = text.encode()
        installed_bytes += len(data)
        if len(data) > 2 * 1024 * 1024 or installed_bytes > 16 * 1024 * 1024:
            raise RuntimeError("installed metadata byte budget exceeded")
        message = BytesParser().parsebytes(data)
        if (len(message.get_all("Name", [])) != 1 or len(message.get_all("Version", [])) != 1
                or canonicalize_name(message["Name"]) != name):
            raise RuntimeError("installed metadata identity differs")
        installed_snapshots[name] = data
    return BytesParser().parsebytes(installed_snapshots[name])


requested = {name: set() for name in ROOTS}
pending = list(ROOTS)
packages = {}
while pending:
    name = canonicalize_name(pending.pop())
    extras = requested[name]
    previous = packages.get(name)
    if previous is not None and set(previous["requested_extras"]) == extras:
        continue
    if len(packages) >= 64 and previous is None:
        raise RuntimeError("numerical dependency closure budget exceeded")
    document = installed(name)
    version = document["Version"]
    if name in ROOTS and version != ROOTS[name]:
        raise RuntimeError("installed numerical root differs from qualified version")
    dependencies = []
    for value in document.get_all("Requires-Dist", []):
        requirement = Requirement(value)
        if requirement.marker is not None and not any(requirement.marker.evaluate({**marker_environment, "extra": e}) for e in ("", *sorted(extras))):
            continue
        child = canonicalize_name(requirement.name)
        child_version = installed(child)["Version"]
        if requirement.specifier and Version(child_version) not in requirement.specifier:
            raise RuntimeError("installed closure violates a declared requirement")
        dependencies.append({"requirement": value, "name": child, "installed_version": child_version})
        before = set(requested.get(child, set()))
        requested.setdefault(child, set()).update(requirement.extras)
        if child not in packages or before != requested[child]:
            pending.append(child)
    packages[name] = {"name": name, "version": version, "direct": name in ROOTS,
                      "requested_extras": sorted(extras), "dependencies": dependencies,
                      "installed_metadata_sha256": digest(installed_snapshots[name]),
                      "license": document.get("License"), "license_expression": document.get("License-Expression"),
                      "license_classifiers": [v for v in document.get_all("Classifier", []) if v.startswith("License ::")]}

for name, data in installed_snapshots.items():
    publish("installed-metadata/" + name + ".txt", data)

rank = {tag: index for index, tag in enumerate(sys_tags())}
total, license_total, public_metadata_total = 0, 0, 0
for name, record in sorted(packages.items()):
    url = "https://pypi.org/pypi/" + urllib.parse.quote(name) + "/" + urllib.parse.quote(record["version"]) + "/json"
    public_raw, description = public_json(url)
    public_metadata_total += len(public_raw)
    if public_metadata_total > 32 * 1024 * 1024:
        raise RuntimeError("aggregate public metadata budget exceeded")
    publish("pypi-metadata/" + name + ".json", public_raw)
    if canonicalize_name(description["info"]["name"]) != name or Version(description["info"]["version"]) != Version(record["version"]):
        raise RuntimeError("public package identity differs from installed metadata")
    candidates = []
    for entry in description["urls"]:
        if entry["packagetype"] != "bdist_wheel" or entry.get("yanked"):
            continue
        wheel_name, version, _, tags = parse_wheel_filename(entry["filename"])
        matches = [rank[tag] for tag in tags if tag in rank]
        if canonicalize_name(wheel_name) == name and version == Version(record["version"]) and matches:
            candidates.append((min(matches), entry["filename"], entry))
    if not candidates:
        raise RuntimeError("no published wheel matches the qualified local platform")
    entry = min(candidates, key=lambda e: (e[0], e[1]))[2]
    selected_url = urllib.parse.urlsplit(entry["url"])
    if (selected_url.scheme != "https" or selected_url.netloc != "files.pythonhosted.org"
            or PurePosixPath(entry["filename"]).name != entry["filename"]
            or not 1 <= entry["size"] <= 256 * 1024 * 1024):
        raise RuntimeError("wheel origin/name/allocation differs")
    total += entry["size"]
    if total > 512 * 1024 * 1024:
        raise RuntimeError("aggregate proposal download budget exceeded")
    destination = ROOT / "wheels" / entry["filename"]
    h, count = hashlib.sha256(), 0
    with urllib.request.urlopen(entry["url"], timeout=30) as response, destination.open("xb") as stream:
        final = urllib.parse.urlsplit(response.url)
        if final.scheme != "https" or final.netloc != "files.pythonhosted.org":
            raise RuntimeError("wheel redirect left selected public host")
        while block := response.read(1024 * 1024):
            count += len(block)
            if count > entry["size"]:
                raise RuntimeError("wheel exceeded declared byte allocation")
            stream.write(block)
            h.update(block)
    if count != entry["size"] or h.hexdigest() != entry["digests"]["sha256"]:
        raise RuntimeError("downloaded wheel differs from public metadata")
    expected_count = preflight_wheel(destination)
    license_files, wheel_license_total, wheel_metadata_count = {}, 0, 0
    with zipfile.ZipFile(destination) as z:
        if len(z.infolist()) != expected_count or len(z.namelist()) != len(set(z.namelist())):
            raise RuntimeError("duplicate wheel member")
        for info in z.infolist():
            path = PurePosixPath(info.filename)
            if path.is_absolute() or ".." in path.parts or "\\" in info.filename:
                raise RuntimeError("unsafe wheel member name")
            if info.is_dir():
                continue
            # Setuptools also contains vendored libraries' nested dist-info.
            # Only the wheel-root distribution supplies this package identity;
            # retain licence candidates from both root and vendored components.
            if len(path.parts) == 2 and path.parts[0].endswith(".dist-info") and path.name == "METADATA":
                if info.file_size > 2 * 1024 * 1024:
                    raise RuntimeError("wheel metadata byte budget exceeded")
                with z.open(info) as stream:
                    data = stream.read(2 * 1024 * 1024 + 1)
                if len(data) != info.file_size or len(data) > 2 * 1024 * 1024:
                    raise RuntimeError("wheel metadata actual size differs")
                message = BytesParser().parsebytes(data)
                if canonicalize_name(message["Name"]) != name or message["Version"] != record["version"]:
                    raise RuntimeError("wheel metadata identity differs")
                wheel_metadata_count += 1
                publish("wheel-metadata/" + name + ".txt", data)
                record["wheel_metadata_sha256"] = digest(data)
                continue
            if ("LICENSE" not in path.name.upper() and "NOTICE" not in path.name.upper()
                    and "COPYING" not in path.name.upper() and "licenses" not in path.parts):
                continue
            if info.file_size > 2 * 1024 * 1024:
                raise RuntimeError("wheel license byte budget exceeded")
            wheel_license_total += info.file_size
            license_total += info.file_size
            if wheel_license_total > 8 * 1024 * 1024 or license_total > 32 * 1024 * 1024:
                raise RuntimeError("wheel/proposal aggregate license budget exceeded")
            with z.open(info) as stream:
                data = stream.read(2 * 1024 * 1024 + 1)
            if len(data) != info.file_size or len(data) > 2 * 1024 * 1024:
                raise RuntimeError("wheel license actual size differs")
            filename = "licenses/" + name + "/" + digest(info.filename.encode())[:16] + "-" + path.name
            publish(filename, data)
            license_files[filename] = {"wheel_member": info.filename, "sha256": digest(data), "bytes": len(data)}
    if not license_files or wheel_metadata_count != 1:
        raise RuntimeError("published wheel has no captured license; manual review needed")
    record.update(wheel={"filename": entry["filename"], "url": entry["url"], "sha256": h.hexdigest(), "bytes": count},
                  pypi_metadata_url=url, license_files=license_files,
                  wheel_tags=sorted(str(tag) for tag in parse_wheel_filename(entry["filename"])[3]))
    print(json.dumps({"captured_package": name, "version": record["version"], "wheel_bytes": count}), flush=True)

if Path(__file__).read_bytes() != SELF or (WORK / "full-million-reader-v1/config.json").read_bytes() != configuration_raw:
    raise RuntimeError("proposal producer or experiment config changed")
if any((metadata.distribution(n).read_text("METADATA") or "").encode() != data for n, data in installed_snapshots.items()):
    raise RuntimeError("installed numerical closure changed")
requirements = "\n".join(n + "==" + r["version"] + " --hash=sha256:" + r["wheel"]["sha256"] for n, r in sorted(packages.items())) + "\n"
publish("qualified-linux-cp312-requirements.txt", requirements.encode())
result = {"format": "medical_numerical_dependency_review_v1", "approval": "not_granted",
          "producer_sha256": digest(SELF), "experiment_config_sha256": digest(configuration_raw),
          "python_version": sys.version, "marker_environment": marker_environment,
          "numerical_roots": ROOTS, "packages": packages,
          "download_bytes": total, "downloaded_package_imports_or_installs": 0, "clinical_validation": False,
          "scope": "installed-version/default-extra closure and verified published wheels/licenses for this Linux CPython3.12 runtime; no security audit or approval, no other-platform qualification or installation-content equivalence claim"}
publish("proposal.json", json.dumps(result, sort_keys=True, indent=2).encode())
publish("producer.py", SELF)
print(json.dumps({"stage": "proposal_complete", "packages": len(packages), "download_bytes": total,
                  "proposal_sha256": digest((ROOT / "proposal.json").read_bytes()), "approval": "not_granted"}), flush=True)
