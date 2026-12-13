package actionkey_test

import (
	actionkey "github.com/adhithyan15/coding-adventures/code/packages/go/action-key"
	"testing"
)

// This caller can only use the exported standalone API. The expected key is
// the existing KILN02 minimal vector; the corpus remains owned by Kiln.
func TestPublicConsumerKnownKey(t *testing.T) {
	a := actionkey.Action{OS: "linux", Arch: "x64", Target: "t", Phase: actionkey.PhaseBuild, Recipe: []byte("r")}
	k, err := actionkey.Key(a)
	if err != nil {
		t.Fatal(err)
	}
	if got := actionkey.Hex(k); got != "2f68669eec24af063d9fed01898b10e650840c30e7ed2b3d4a715c1591b848a2" {
		t.Fatalf("known key changed: %s", got)
	}
	if _, err := actionkey.Key(actionkey.Action{OS: "unknown"}); err == nil {
		t.Fatal("malformed action accepted")
	}
}
