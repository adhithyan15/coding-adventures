package plan

import "testing"

func TestAdjPackagesShardAsRust(t *testing.T) {
	if got := ToolchainForLanguage("adj"); got != "rust" {
		t.Fatalf("ToolchainForLanguage(adj) = %q, want rust", got)
	}
}
