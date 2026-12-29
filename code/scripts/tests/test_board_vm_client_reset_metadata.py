import copy
import hashlib
import importlib.util
import json
import tomllib
import unittest
from pathlib import Path

SCRIPT=Path(__file__).resolve().parents[1]/"board_vm_client_reset_controls.py"
FIXTURE=Path(__file__).resolve().parent/"fixtures/board-vm-client-reset-metadata-v1.json"
SPEC=importlib.util.spec_from_file_location("board_vm_client_reset_controls_metadata_test",SCRIPT)
CONTROLLER=importlib.util.module_from_spec(SPEC); assert SPEC.loader is not None; SPEC.loader.exec_module(CONTROLLER)
PACKAGE_DIRS={"board-vm-client":"board-vm-client","board-vm-device":"board-vm-device","board-vm-host":"board-vm-host","board-vm-ir":"board-vm-ir","board-vm-link-faults":"board-vm-link-faults","board-vm-loopback":"board-vm-loopback","board-vm-protocol":"board-vm-protocol","board-vm-runtime":"board-vm-runtime","coding_adventures_sha256":"sha256","coding_adventures_test_bootstrap":"test-bootstrap","coding_adventures_zeroize":"zeroize"}
WORKSPACE_PATH="code/packages/rust/Cargo.toml"; LOCK_PATH="code/packages/rust/Cargo.lock"; CONFIG_PATH="code/packages/rust/.cargo/config.toml"
# The live closure is the frozen historical one plus the test-only link fakes.
# The historical replay keeps its own ten packages.
ADDED_SINCE_FIXTURE=[("board-vm-link-faults","0.1.0")]
def live_packages(fixture): return sorted([tuple(row) for row in fixture["packages"]]+ADDED_SINCE_FIXTURE)
def sha(data): return hashlib.sha256(data).hexdigest()
def independent_live_projection(fixture):
    """Independently derive current workspace, selected manifests, lock edges, and config."""
    workspace_bytes=CONTROLLER.committed_file_bytes(WORKSPACE_PATH); lock_bytes=CONTROLLER.committed_file_bytes(LOCK_PATH); config_bytes=CONTROLLER.committed_file_bytes(CONFIG_PATH)
    workspace=tomllib.loads(workspace_bytes.decode()); root_path="code/packages/rust/board-vm-client/Cargo.toml"; root_bytes=CONTROLLER.committed_file_bytes(root_path); root=tomllib.loads(root_bytes.decode())
    identities=live_packages(fixture); packages=[]; hashes={}; edges=[]
    kinds=(("normal","dependencies"),("dev","dev-dependencies"),("build","build-dependencies"))
    for name,version in identities:
        path=f"code/packages/rust/{PACKAGE_DIRS[name]}/Cargo.toml"; raw=CONTROLLER.committed_file_bytes(path); doc=tomllib.loads(raw.decode()); pkg=doc["package"]
        if (pkg["name"],pkg["version"])!=(name,version): raise AssertionError(f"current selected identity changed: {(pkg['name'],pkg['version'])}")
        hashes[name]=sha(raw); packages.append({"name":name,"version":version,"manifest_sha256":hashes[name],"features":[]})
        tables=[(kind,None,doc.get(key,{})) for kind,key in kinds]
        for target,target_doc in doc.get("target",{}).items(): tables.extend((kind,target,target_doc.get(key,{})) for kind,key in kinds)
        for kind,target,table in tables:
            for alias,spec in table.items():
                if not isinstance(spec,dict): raise TypeError("selected dependency is not a TOML table")
                edges.append({"from":name,"to":spec.get("package",alias),"kind":kind,"target":target,"alias":alias,"version_requirement":spec.get("version","*"),"features":sorted(spec.get("features",[])),"default_features":spec.get("default-features",True),"optional":spec.get("optional",False)})
    packages.sort(key=lambda r:(r["name"],r["version"])); edges.sort(key=lambda e:(e["from"],e["to"],e["kind"],e["target"] or ""))
    lock=tomllib.loads(lock_bytes.decode())
    for name,version in identities:
        selected=[p for p in lock.get("package",[]) if p["name"]==name and p["version"]==version and p.get("source") is None]
        if len(selected)!=1: raise AssertionError(f"lock lacks unique local package {name}")
        manifest_targets=sorted(e["to"] for e in edges if e["from"]==name); locked_targets=sorted(dep.split()[0] for dep in selected[0].get("dependencies",[]))
        if manifest_targets!=locked_targets: raise AssertionError(f"lock/TOML edge mismatch for {name}")
    projection={"root_package":root["package"]["name"],"root_version":root["package"]["version"],"resolver":workspace["workspace"]["resolver"],"workspace_manifest_sha256":sha(workspace_bytes),"lockfile_sha256":sha(lock_bytes),"cargo_config_path":CONFIG_PATH,"cargo_config_sha256":sha(config_bytes),"packages":packages,"edges":edges}
    return projection,hashes
class ResetMetadataTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        CONTROLLER.SOURCE_COMMIT=CONTROLLER.git_command(["rev-parse","HEAD"]).decode("ascii").strip(); cls.helper=CONTROLLER.load_verified_metadata_module(); cls.fixture=json.loads(FIXTURE.read_text(encoding="utf-8"))
    def test_literal_utf8_file_identity_uses_byte_length_and_git_object_format(self):
        row=self.fixture["utf8_identity"]; content=row["text"].encode(); expected={k:row[k] for k in ("path","mode","git_blob_oid","sha256","bytes")}
        self.assertEqual(self.helper.file_identity(expected["path"],expected["mode"],content),expected); self.assertEqual(expected["bytes"],2)
        self.assertEqual(self.helper.validate_file_identity(expected,expected_path=expected["path"],expected_mode=expected["mode"],content=content),expected)
    def test_identity_rejects_wrong_utf8_byte_count(self):
        row=self.fixture["utf8_identity"]; content=row["text"].encode(); expected={k:row[k] for k in ("path","mode","git_blob_oid","sha256","bytes")}; expected["bytes"]=1
        with self.assertRaisesRegex(ValueError,"postimage"): self.helper.validate_file_identity(expected,expected_path=row["path"],expected_mode=row["mode"],content=content)
    def test_identity_rejects_stale_sha256_postimage(self):
        row=self.fixture["utf8_identity"]; content=row["text"].encode(); expected={k:row[k] for k in ("path","mode","git_blob_oid","sha256","bytes")}; expected["sha256"]="f"*64
        with self.assertRaisesRegex(ValueError,"postimage"): self.helper.validate_file_identity(expected,expected_path=row["path"],expected_mode=row["mode"],content=content)
    def test_identity_rejects_stale_git_blob_postimage(self):
        row=self.fixture["utf8_identity"]; content=row["text"].encode(); expected={k:row[k] for k in ("path","mode","git_blob_oid","sha256","bytes")}; expected["git_blob_oid"]="f"*40
        with self.assertRaisesRegex(ValueError,"postimage"): self.helper.validate_file_identity(expected,expected_path=row["path"],expected_mode=row["mode"],content=content)
    def test_identity_rejects_path_and_mode_substitution(self):
        row=self.fixture["utf8_identity"]; content=row["text"].encode(); expected={k:row[k] for k in ("path","mode","git_blob_oid","sha256","bytes")}
        wrong_path=dict(expected);wrong_path["path"]="fixture/other.txt";wrong_mode=dict(expected);wrong_mode["mode"]="100755"
        for record in (wrong_path,wrong_mode):
            with self.subTest(record=record), self.assertRaises(ValueError):
                self.helper.validate_file_identity(record,expected_path=row["path"],expected_mode=row["mode"],content=content)
    def test_helper_loader_rejects_valid_revision_with_changed_git_show_bytes(self):
        old=CONTROLLER.SOURCE_COMMIT; original=CONTROLLER.git_command; rev=original(["rev-parse","HEAD"]).decode().strip(); target=f"{rev}:{CONTROLLER.METADATA_MODULE_PATH}"
        def changed(args,timeout=30):
            data=original(args,timeout); return data+b"\n# simulated changed blob\n" if args==["show",target] else data
        try:
            CONTROLLER.SOURCE_COMMIT=rev;CONTROLLER.git_command=changed
            with self.assertRaisesRegex(RuntimeError,"differs from its committed Git blob"): CONTROLLER.load_verified_metadata_module()
        finally: CONTROLLER.git_command=original;CONTROLLER.SOURCE_COMMIT=old
    def test_historical_projection_replays_full_literal_and_digest(self):
        proj=self.fixture["projection"]; expected=[tuple(r) for r in self.fixture["packages"]]; hashes={r["name"]:r["manifest_sha256"] for r in proj["packages"]}
        self.helper.validate_projection(proj,expected_packages=expected,expected_manifest_sha256=hashes,expected_root_version=proj["root_version"],expected_cargo_config_path=proj["cargo_config_path"],closure_size=10)
        self.assertEqual(self.fixture["projection_sha256"],"b4ff22cc07b62488bdf71a7b06ae399ad6b37b62cd7ff6e29333dab6550f3d80")
        self.assertEqual(self.helper.projection_sha256(proj),self.fixture["projection_sha256"])
    def test_live_projection_matches_independent_current_authorities(self):
        expected,hashes=independent_live_projection(self.fixture); current=CONTROLLER.selected_manifest_projection()[-1]; self.assertEqual(current,expected)
        self.helper.validate_projection(current,expected_packages=live_packages(self.fixture),expected_manifest_sha256=hashes,expected_root_version=expected["root_version"],expected_cargo_config_path=CONFIG_PATH)
        digest=hashlib.sha256(json.dumps(expected,sort_keys=True).encode("utf-8")).hexdigest();self.assertEqual(self.helper.projection_sha256(current),digest)
    def test_controller_receipt_digest_matches_independent_canonical_json(self):
        expected,_=independent_live_projection(self.fixture); receipt={};CONTROLLER.record_selected_projection_receipt(receipt,expected)
        digest=hashlib.sha256(json.dumps(expected,sort_keys=True).encode("utf-8")).hexdigest()
        self.assertEqual(receipt["canonical_selected_projection"], expected)
        self.assertEqual(receipt["canonical_selected_projection_sha256"], digest, "controller receipt digest must use sorted-key JSON")
    def test_projection_rejects_closed_schema_type_order_and_wrong_crate(self):
        proj,hashes=independent_live_projection(self.fixture); kwargs={"expected_packages": live_packages(self.fixture), "expected_manifest_sha256": hashes, "expected_root_version": proj["root_version"], "expected_cargo_config_path": CONFIG_PATH}
        self.helper.validate_projection(proj,**kwargs);cases=[]
        def changed(fn): q=copy.deepcopy(proj);fn(q);cases.append(q)
        changed(lambda x:x.__setitem__("unreviewed",True));changed(lambda x:x.pop("edges"));changed(lambda x:x.__setitem__("root_package","board-vm-host"));changed(lambda x:x.__setitem__("resolver",2))
        changed(lambda x:x["packages"].reverse());changed(lambda x:x["packages"][0].__setitem__("unreviewed",True));changed(lambda x:x["packages"][0].pop("features"));changed(lambda x:x["packages"][0].__setitem__("version",1));changed(lambda x:x["packages"][0].__setitem__("name","board-vm-host"))
        changed(lambda x:x["edges"].reverse());changed(lambda x:x["edges"][0].__setitem__("unreviewed",True));changed(lambda x:x["edges"][0].pop("optional"));changed(lambda x:x["edges"][0].__setitem__("kind","runtime"));changed(lambda x:x["edges"][0].__setitem__("alias","other-crate"));changed(lambda x:x["edges"][0].__setitem__("target","x86_64-unknown-linux-gnu"));changed(lambda x:x["edges"][0].__setitem__("features",["std"]));changed(lambda x:x["edges"][0].__setitem__("default_features",False));changed(lambda x:x["edges"][0].__setitem__("optional",True))
        for candidate in cases:
            with self.subTest(candidate=candidate.get("root_package")), self.assertRaises(ValueError):
                self.helper.validate_projection(candidate,**kwargs)
    def test_stale_selected_manifest_digest_is_rejected(self):
        proj,hashes=independent_live_projection(self.fixture);wrong=copy.deepcopy(proj);wrong["packages"][0]["manifest_sha256"]=hashes[wrong["packages"][1]["name"]]
        kwargs={"expected_packages": live_packages(self.fixture), "expected_manifest_sha256": hashes, "expected_root_version": proj["root_version"], "expected_cargo_config_path": CONFIG_PATH}
        with self.assertRaisesRegex(ValueError,"manifest postimage"):self.helper.validate_projection(wrong,**kwargs)
    def test_adjacent_duplicate_edge_is_rejected(self):
        proj,hashes=independent_live_projection(self.fixture);dup=copy.deepcopy(proj);dup["edges"].insert(1,copy.deepcopy(dup["edges"][0]));self.assertEqual(dup["edges"][0],dup["edges"][1])
        kwargs={"expected_packages": live_packages(self.fixture), "expected_manifest_sha256": hashes, "expected_root_version": proj["root_version"], "expected_cargo_config_path": CONFIG_PATH}
        with self.assertRaisesRegex(ValueError,"uniqueness"):self.helper.validate_projection(dup,**kwargs)
    def test_one_extra_unlisted_crate_is_rejected(self):
        proj,hashes=independent_live_projection(self.fixture)
        listed=live_packages(self.fixture); extra=copy.deepcopy(proj)
        extra["packages"].append({"name":"zz-unlisted","version":"0.1.0","manifest_sha256":"0"*64,"features":[]})
        kwargs={"expected_manifest_sha256": hashes, "expected_root_version": proj["root_version"], "expected_cargo_config_path": CONFIG_PATH}
        # In the projection but not in the pins.
        with self.assertRaisesRegex(ValueError,"package count"): self.helper.validate_projection(extra,expected_packages=listed,**kwargs)
        # In the projection and the expected list: the pinned size still refuses it.
        with self.assertRaisesRegex(ValueError,"wrong number of packages"):
            self.helper.validate_projection(extra,expected_packages=listed+[("zz-unlisted","0.1.0")],**kwargs)
if __name__=="__main__": unittest.main()
