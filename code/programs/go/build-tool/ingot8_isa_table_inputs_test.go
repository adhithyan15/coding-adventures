package main

import "testing"

// A TSV-only edit lives outside the crate directory, so the selector must name
// the crate for it (rust/ingot8-isa-table-check embeds the file with include_str!).
func TestIngot8IsaTableInputsAreExactPaths(t *testing.T) {
	for _, p := range ingot8IsaTableInputPaths {
		if !isIngot8IsaTableInput(p) {
			t.Fatalf("%s must select the isa-table check crate", p)
		}
	}
	for _, p := range []string{
		"code/specs/data/ingot8/isa-table.tsv.bak",
		"code/specs/data/ingot8/other.tsv",
		"code/specs/data/ingot4/isa-table.tsv",
		"code/specs/ISA-ingot8-step-model.md.orig",
		"docs/code/specs/data/ingot8/isa-table.tsv",
	} {
		if isIngot8IsaTableInput(p) {
			t.Fatalf("%s must not select the crate", p)
		}
	}
	found := false
	for _, c := range repositoryInputConsumers {
		if c.name == "rust/ingot8-isa-table-check" {
			found = c.language == "rust" && len(c.paths) == 2
		}
	}
	if !found {
		t.Fatal("the consumer row is missing")
	}
}
