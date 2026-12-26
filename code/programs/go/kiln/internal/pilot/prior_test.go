package pilot

import "testing"

// An action is handed an earlier copy only of a file it declares, keyed as it
// spells the path.
func TestAnActionGetsTheEarlierCopiesItDeclares(t *testing.T) {
	prior := map[string][]byte{"code/specs/contracts/x/x.warrant": []byte("a"), "code/other": []byte("b")}
	const dir = "code/packages/typescript/x"
	got := priorContracts(prior, dir, []string{"src/a.ts", "../../../specs/contracts/x/x.warrant", "../../../../.."})
	if len(got) != 1 || string(got["../../../specs/contracts/x/x.warrant"]) != "a" {
		t.Fatal(got)
	}
	if got := priorContracts(nil, dir, []string{"../../../specs/contracts/x/x.warrant"}); got != nil {
		t.Fatal(got)
	}
}
