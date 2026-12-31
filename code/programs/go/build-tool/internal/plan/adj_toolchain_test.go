package plan

import "testing"

func TestAdjPackagesShardAsRust(t *testing.T) {
	if got := toolchainForLanguage("adj"); got != "rust" {
		t.Fatalf("toolchainForLanguage(adj) = %q, want rust", got)
	}
}
