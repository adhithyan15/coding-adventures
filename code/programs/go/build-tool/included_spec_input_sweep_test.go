package main

// Rust crates read files from code/specs/ in two ways that Cargo cannot see:
// include_str!/include_bytes!, and a test (or build command) that opens the file
// at run time. Neither is a dependency edge, so an edit to only that file selects
// the crate only through a repositoryInputConsumers row (issue #24162).

import (
	"strings"
	"testing"
)

func TestSweptSpecInputEditSelectsItsRustReader(t *testing.T) {
	const data = "code/specs/data/"
	const fixtures = "code/specs/fixtures/"
	golden := []string{data + "ingot4/golden/G1.expect.json", data + "ingot4/golden/G1.hex"}
	musicMachine := []string{fixtures + "music-machine/canonical_score.json", fixtures + "music-machine/canonical_score.txt"}

	cases := []struct {
		consumer string
		files    []string
	}{
		// include_str! and include_bytes!
		{"rust/adj-lang", []string{data + "adj-formula-stdlib/clinical/bmi.adj"}},
		{"rust/arc2d", []string{fixtures + "geometry2d-v1/cases.json"}},
		{"rust/canonical-cbor", []string{fixtures + "canonical-cbor-v1/canonical_cbor_vectors.h"}},
		{"rust/capability-cage", []string{fixtures + "capability-security-v1/taxonomy.json"}},
		{"rust/matrix-cpu", []string{
			fixtures + "backend-parity-v1/matrix-ir/00-dense-batch.graph.json",
			fixtures + "backend-parity-v1/payloads/00-expected-output.f32le.hex",
			fixtures + "backend-parity-v1/payloads/00-input-x.f32le.hex",
		}},
		{"rust/mosaic-compile", []string{"code/specs/mosaic-compile.json"}},
		{"rust/mosaic-package-manifest", []string{"code/specs/UI29-primitive-kernel.md"}},
		{"rust/neural-framework", []string{
			fixtures + "neural-framework-v1/checkpoints.json",
			fixtures + "neural-framework-v1/dense.json",
		}},
		{"rust/programs/neural-fixture-consumer", []string{fixtures + "neural-learning-v1/labs/00-weighted-neuron.json"}},
		{"rust/oauth", []string{fixtures + "oauth-provider-metadata-v1/cases.json"}},
		{"rust/regex-engine", []string{
			"code/specs/SAFEX00-checked-pattern-language.md",
			fixtures + "safex-v0/source_tokens.json",
		}},
		{"rust/smart-home-onvif-integration", []string{fixtures + "smart-home-onvif-origin-v1/cases.json"}},
		{"rust/vault-pm-format", []string{fixtures + "vault-pm-format-v1.hex"}},
		{"rust/vault-pm-storage", []string{fixtures + "vault-pm-storage-v1.json"}},
		{"rust/websocket-core", []string{fixtures + "websocket-core-v1/cases.json"}},

		// read at run time
		{"rust/adj-lang", []string{data + "adj-formula-stdlib/physics/density.adj"}},
		{"rust/adj-lang-cli", []string{
			data + "adj-argument-ir/rebuttal/README.md",
			data + "adj-constraints-decompose-run/results/README.md",
			data + "adj-facts-stdlib/anatomy/tooth-types.adj",
			data + "adj-formula-stdlib/clinical/bmi.adj",
			data + "adj-language-expansion/examples/README.md",
			data + "adj-stdlib-provenance/cas/lock",
			data + "adj-stdlib-provenance/manifest.json",
			data + "context-precedence/README.md",
			data + "mycin-2026/recall/anemia-edges.adj",
			data + "mycin-2026/recall/anemia-recall.query.adj",
			data + "mycin-2026/recall/coag-edges.adj",
			data + "mycin-2026/recall/coag-recall.query.adj",
			data + "mycin-2026/recall/endocrine-edges.adj",
			data + "mycin-2026/recall/endocrine-recall.query.adj",
			data + "mycin-2026/recall/iem-edges.adj",
			data + "mycin-2026/recall/iem-recall.query.adj",
			data + "mycin-2026/recall/vitamin-edges.adj",
			data + "mycin-2026/recall/vitamin-recall.query.adj",
			data + "papers/README.md",
		}},
		{"rust/barcode-layout-1d", []string{fixtures + "barcode-layout-1d-v1/cases.json"}},
		{"rust/capability-runtime-conformance", []string{"code/specs/VER08b-runtime-capability-conformance.md"}},
		{"rust/chacha20-poly1305", []string{fixtures + "se04-xchacha20-poly1305-v1/cases.json"}},
		{"rust/content_addressable_storage", []string{fixtures + "cas-addresses-v1/vectors.json"}},
		{"rust/der-asn1", []string{fixtures + "der-asn1-v1/cases.json", fixtures + "der-tlv-v1/cases.json"}},
		{"rust/der-tlv", []string{fixtures + "der-tlv-v1/cases.json"}},
		{"rust/hw-proof", []string{"code/specs/VER18-hardware-proofs.md"}},
		{"rust/ingot4-netlist", golden},
		{"rust/itf", []string{fixtures + "barcode-symbologies-v1/cases.json"}},
		{"rust/music-machine-core", musicMachine},
		{"rust/music-machine-ffi", musicMachine},
		{"rust/nib-compiler", golden},
		{"rust/programs/ingot4-golden", append([]string{"code/specs/PF46-ingot-4-cpu.md"}, golden...)},
		{"rust/programs/ingot4-tt-package", golden},
		{"rust/programs/vos-link", []string{
			"code/specs/VOS04-component-catalogue.md",
			"code/specs/VOS31-host-model-sat.md",
			"code/specs/vos-sched-fp-bitmap.warrant",
			"code/specs/vos-sched-rr.warrant",
		}},
		{"rust/programs/vos-model-sat", []string{"code/specs/VOS30-proof-route-and-capacity.md"}},
		{"rust/required-capabilities-compiler", []string{"code/specs/required-capabilities-compiler.json"}},
		{"rust/sha512", []string{fixtures + "sha512-v1/cases.txt"}},
		{"rust/vos-shape-check", []string{"code/specs/VOS03-component-shape-checker.md"}},
		{"rust/warrant-grammar", []string{"code/specs/VER04w-warrant-bits.md"}},
		{"rust/x509-extension", []string{fixtures + "x509-extension-v1/cases.json", fixtures + "der-asn1-v1/cases.json"}},
		{"rust/zip", []string{fixtures + "zip-raw-rfc1951-v1/cases.json"}},
	}
	for _, tc := range cases {
		for _, file := range tc.files {
			if got := selectedForSpecEdit(t, file, "all"); !got[tc.consumer] {
				t.Errorf("%s: %s not selected (got %v)", file, tc.consumer, got)
			}
			if got := selectedForSpecEdit(t, file, "python"); got[tc.consumer] {
				t.Errorf("%s: a python-only run selected %s", file, tc.consumer)
			}
			lookalike := strings.Replace(file, "code/specs/", "code/specs2/", 1)
			if got := selectedForSpecEdit(t, lookalike, "all"); got[tc.consumer] {
				t.Errorf("%s selected %s", lookalike, tc.consumer)
			}
		}
	}
}
