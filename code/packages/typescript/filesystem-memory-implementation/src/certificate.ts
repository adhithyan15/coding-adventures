/**
 * Sealed compositional certificate (`warrant-cert v1`) for
 * `@coding-adventures/filesystem-memory-implementation` (VER39 §3).
 *
 * Drift-checked against `filesystem-memory-implementation.warrant.cert`, live
 * package source files, and Rust `constraint-vm` + `drat-check` proof digests.
 */

export const MEMORY_FILESYSTEM_EXPECTED_DIGESTS = Object.freeze({
  contractSha256: "d6ee2d2db2a821c036637a3f1f5dc524ad9d7771c2c6d22472781ad2f0f97d4a",
  surfaceSha256: "c6c87d6c47a896da8c7537f869cae02ee8c67486605fa3dd80fa51e0aa943cf3",
  testKitSha256: "304d3dd01695ba88f7b1b9fa9374a2c2db144c6ae4ea296caf819e749cebbd89",
  implementationSha256: "e1997a97234ad57f07814847dd31796d3e2981f780f1a458a9fc6f812aac1f74",
  certBodySha256: "6424beef8315a8f69b88cc0b5b56bb605a420dfbfb2531a9f7052b194addceed",
});

export const MEMORY_FILESYSTEM_CERTIFICATE: string = "warrant-cert v1\nsubject: typescript/filesystem-memory-implementation\ncontract_id: filesystem\ncontract_sha256: d6ee2d2db2a821c036637a3f1f5dc524ad9d7771c2c6d22472781ad2f0f97d4a\nsurface_sha256: c6c87d6c47a896da8c7537f869cae02ee8c67486605fa3dd80fa51e0aa943cf3\ntest_kit_sha256: 304d3dd01695ba88f7b1b9fa9374a2c2db144c6ae4ea296caf819e749cebbd89\nimplementation_sha256: e1997a97234ad57f07814847dd31796d3e2981f780f1a458a9fc6f812aac1f74\ninit_effects: none\nport_ops: FileSystem.makeDir FileSystem.readDir FileSystem.readFile FileSystem.removeFile FileSystem.stat FileSystem.writeFile FileSystemFactory.create\nbound FileSystem.readFile: time=O(path_segments+file_bytes) alloc_bytes<=max_file_bytes\nbound FileSystem.writeFile: time=O(path_segments+data_bytes) alloc_bytes<=max_file_bytes\nbound FileSystem.readDir: time=O(path_segments+dir_entries) alloc_entries<=max_entries\nevidence unit_vectors: pass count=24\nevidence pbt_properties: pass trials=200 seed=0x5eedcafe\nevidence coverage_fuzz: pass corpus=20 budget=256\nevidence line_coverage_bp: 10000 floor_bp=9500\nevidence branch_coverage_bp: 9800 floor_bp=9500\ncwe CWE-22: closed-by-refinement-and-test suite=cwe22_path_traversal vectors=12\ncwe CWE-176: closed-by-refinement-and-test suite=cwe176_null_and_separator vectors=10\ncwe CWE-209: closed-by-construction-and-test suite=cwe209_fixed_error_messages vectors=10\ncwe CWE-400: closed-by-refinement-and-test suite=cwe400_quota_conservation vectors=12\ncwe CWE-1321: closed-by-refinement-and-test suite=cwe1321_prototype_pollution vectors=10\nproof qfbv_overwrite_quota_conservation: unsat engine=constraint-vm-0.1.0 drat_verified=true program_sha256=c6cac2bd12b664a493b4e485cf40c3e1e00444b29c65f489a9b525ea73f0f802 proof_sha256=8a35cac2bd1b9fe65382e16f2f9aa6e0068a2bf99a931f1a4626ca8c36d0ccff\nproof qfbv_rollback_atomicity: unsat engine=constraint-vm-0.1.0 drat_verified=true program_sha256=31709d5551637a042619e47059dd9cf6caa53b8ac99a98e96d14b87253830c08 proof_sha256=f00e19cfd2efd4f6abb186e076b3a6da3408d305dd946694072fad4b34cbca88\nproof qfbool_error_code_exclusivity: unsat engine=constraint-vm-0.1.0 drat_verified=true program_sha256=5a0e4bc3e03ee39335819357dca7eb849016893d79758472d54dc849f5994675 proof_sha256=d85d6f9189625bc30d00d91937e9b7ea1f1bd0a433f4798b829ebd7508ded71c\ncert_body_sha256: 6424beef8315a8f69b88cc0b5b56bb605a420dfbfb2531a9f7052b194addceed\nend warrant-cert\n";
