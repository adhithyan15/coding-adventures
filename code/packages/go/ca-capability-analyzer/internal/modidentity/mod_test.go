package modidentity

import "testing"

func TestParseAcceptsCanonicalDirectiveFormsAndComments(t *testing.T) {
	for _, input := range []string{
		"module example.com/code/packages/go/demo // module comment\n\ngo 1.23 // language comment\n",
		"module example.com/code/packages/go/demo//module comment\ngo 1.23\n",
		"module \"example.com/code/packages/go/demo\"\n\ngo 1.23.1\n",
		"// module example.com/not-a-module\nmodule example.com/code/packages/go/demo\nrequire (\n\texample.com/dep v1.2.3\n)\ngo 1.23\n",
		"module example.com/code/packages/go/demo\ntool (\n\texample.com/tool\n)\nignore (\n\texample.com/ignored\n)\ngo 1.23\n",
	} {
		module, version, err := Parse([]byte(input))
		if err != nil || module != "example.com/code/packages/go/demo" {
			t.Fatalf("Parse(%q) module = %q, err = %v", input, module, err)
		}
		if version != "go1.23" && version != "go1.23.1" {
			t.Fatalf("Parse(%q) version = %q", input, version)
		}
	}
}

func TestParseRejectsMalformedOrDuplicateIdentityDirectives(t *testing.T) {
	for _, input := range []string{
		"module example.com/code/packages/go/demo extra\ngo 1.23\n",
		"module \"example.com/code/packages/go/demo\ngo 1.23\n",
		"\"module\" example.com/code/packages/go/demo\ngo 1.23\n",
		"module `example.com/code/packages/go/demo`\ngo 1.23\n",
		"module\u00a0example.com/code/packages/go/demo\ngo 1.23\n",
		"module example.com/code/packages/go/demo\nmodule broken extra\ngo 1.23\n",
		"module example.com/code/packages/go/demo\nmodule example.com/other\ngo 1.23\n",
		"require (\nmodule example.com/code/packages/go/demo\n)\ngo 1.23\n",
		"module example.com/code/packages/go/demo\ngo 1.23 extra\n",
		"module example.com/code/packages/go/demo\ngo 1.x\n",
		"module example.com/code/packages/go/demo\ngo 1.23\ngo 1.24\n",
		"module example.com/code/packages/go/demo\nrequire (\ngo 1.23\n",
	} {
		if module, version, err := Parse([]byte(input)); err == nil {
			t.Errorf("Parse(%q) = %q, %q, nil; want refusal", input, module, version)
		}
	}
}

func TestParseRejectsInvalidUTF8(t *testing.T) {
	data := append([]byte("module example.com/code/packages/go/demo\ngo 1.23\n"), 0xff)
	if _, _, err := Parse(data); err == nil {
		t.Fatal("invalid UTF-8 go.mod accepted")
	}
}

func TestGoDirectiveVersionGrammarMatchesGoModfile(t *testing.T) {
	for _, version := range []string{"1.26rc1", "1.26.0", "1.26.0rc1", "2.0", "1.26rc01"} {
		_, got, err := Parse([]byte("module example.com/code/packages/go/demo\ngo " + version + "\n"))
		if err != nil || got != "go"+version {
			t.Errorf("valid Go version %q parsed as %q: %v", version, got, err)
		}
	}
	if err := ValidateToolchainVersion("go1.26rc1", "go1.26.1"); err != nil {
		t.Fatalf("release candidate earlier than the pinned compiler refused: %v", err)
	}
	for _, version := range []string{"go2.0", "go1.27"} {
		if err := ValidateToolchainVersion(version, "go1.26.1"); err == nil {
			t.Errorf("unsupported language version %q accepted by pinned compiler", version)
		}
	}
	for _, version := range []string{"1.026", "1.26.00", "01.26", "1.26.00rc1", "1.26rc", "1.26RC1", "\"1.26\""} {
		if _, _, err := Parse([]byte("module example.com/code/packages/go/demo\ngo " + version + "\n")); err == nil {
			t.Errorf("invalid Go version %q was accepted", version)
		}
	}
}
