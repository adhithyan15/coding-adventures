package siteinputs

import (
	"bytes"
	"encoding/hex"
	"errors"
	"strings"
	"testing"
)

const blogJSON = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[]}`
const landingJSON = `{"version":1,"graphKey":"unknown/landing-page","packageRoot":"code/sites/landing-page","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":["landing.css"]}`

const blogFrameHex = "636f64696e672d616476656e74757265732f736974652d696e707574732f6465636c61726174696f6e2f7631000000000000000001000000000000000c756e6b6e6f776e2f626c6f67000000000000000f636f64652f73697465732f626c6f67000000000000000a7479706573637269707400000000000000010000000000000004646174610000000000000000"
const landingFrameHex = "636f64696e672d616476656e74757265732f736974652d696e707574732f6465636c61726174696f6e2f76310000000000000000010000000000000014756e6b6e6f776e2f6c616e64696e672d706167650000000000000017636f64652f73697465732f6c616e64696e672d70616765000000000000000a7479706573637269707400000000000000010000000000000004646174610000000000000001000000000000000b6c616e64696e672e637373"
const blogDigest = "1ba37d624895b94161d8280cc80982d5ceec9c8c0267404ab7915d8ef799b0b9"
const landingDigest = "927162b76b3837761e4a653697b4b72b1a9582b48d49582825add25206749b4b"

func requireCode(t *testing.T, raw []byte, root ExpectedSiteRoot, want string) {
	t.Helper()
	got, err := ParseSiteInputsDeclaration(raw, root)
	if err == nil {
		t.Fatalf("expected %s", want)
	}
	var siteErr *SiteInputError
	if !errors.As(err, &siteErr) || siteErr.Code() != want {
		t.Fatalf("error = %#v, want SiteInputError(%s)", err, want)
	}
	if err.Error() != want {
		t.Fatalf("error text = %q, want stable code %q", err.Error(), want)
	}
	if got != (Declaration{}) {
		t.Fatalf("error returned nonzero declaration: %#v", got)
	}
}

func TestParseSiteInputsDeclarationSupportedRoots(t *testing.T) {
	cases := []struct {
		name, raw        string
		root             ExpectedSiteRoot
		graph, pkg, file string
	}{
		{"blog", blogJSON, BlogSiteRoot(), "unknown/blog", "code/sites/blog", ""},
		{"landing", landingJSON, LandingPageSiteRoot(), "unknown/landing-page", "code/sites/landing-page", "landing.css"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			d, err := ParseSiteInputsDeclaration([]byte(tc.raw), tc.root)
			if err != nil {
				t.Fatal(err)
			}
			if d.Version() != 1 || d.GraphKey() != tc.graph || d.PackageRoot() != tc.pkg || d.SourceProfile() != "typescript" {
				t.Fatalf("unexpected scalar values: %#v", d)
			}
			if !bytes.Equal([]byte(strings.Join(d.AuthoredTrees(), "\x00")), []byte("data")) {
				t.Fatalf("trees: %#v", d.AuthoredTrees())
			}
			files := d.AuthoredFiles()
			if tc.file == "" {
				if files == nil || len(files) != 0 {
					t.Fatalf("empty files must be nonnil: %#v", files)
				}
			} else if len(files) != 1 || files[0] != tc.file {
				t.Fatalf("files: %#v", files)
			}
		})
	}
}

func TestParseSiteInputsDeclarationExpectedRootAndZeroErrors(t *testing.T) {
	for _, raw := range [][]byte{nil, []byte("{"), bytes.Repeat([]byte{'x'}, 4097)} {
		got, err := ParseSiteInputsDeclaration(raw, ExpectedSiteRoot{})
		if got != (Declaration{}) {
			t.Fatalf("invalid root returned data: %#v", got)
		}
		var rootErr *InvalidExpectedSiteRootError
		if !errors.As(err, &rootErr) {
			t.Fatalf("error=%T, want InvalidExpectedSiteRootError", err)
		}
		if err.Error() != "invalid expected site root" {
			t.Fatalf("invalid-root error text = %q", err.Error())
		}
	}
	requireCode(t, []byte("{}"), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
}

func TestParseSiteInputsDeclarationJSONAndUnicodeErrors(t *testing.T) {
	bad := []struct{ name, raw, code string }{
		{"utf8", string([]byte{0xff}), "SITE_INPUT_JSON_INVALID"}, {"bom", "\xef\xbb\xbf{}", "SITE_INPUT_JSON_INVALID"},
		{"escape", `{"version":1,"x":"\q"}`, "SITE_INPUT_JSON_INVALID"}, {"surrogate", `{"version":1,"x":"\uD800"}`, "SITE_INPUT_JSON_INVALID"},
		{"nul", `{"version":1,"x":"\u0000"}`, "SITE_INPUT_JSON_INVALID"}, {"trailing", blogJSON + " false", "SITE_INPUT_JSON_INVALID"},
		{"duplicate", `{"version":1,"\u0076ersion":1}`, "SITE_INPUT_JSON_DUPLICATE_KEY"},
		{"backslash-eof", `{"version":1,"extra":"abc\`, "SITE_INPUT_JSON_INVALID"},
		{"short-unicode-eof", `{"version":1,"extra":"\u12`, "SITE_INPUT_JSON_INVALID"},
	}
	for _, tc := range bad {
		t.Run(tc.name, func(t *testing.T) { requireCode(t, []byte(tc.raw), BlogSiteRoot(), tc.code) })
	}
	for _, tc := range []struct{ name, raw, code string }{
		{"low-surrogate", `{"x":"\uDC00"}`, "SITE_INPUT_JSON_INVALID"},
		{"reversed-pair", `{"x":"\uDC00\uD800"}`, "SITE_INPUT_JSON_INVALID"},
		{"high-plus-nonlow", `{"x":"\uD800\u0041"}`, "SITE_INPUT_JSON_INVALID"},
		{"bad-hex", `{"x":"\u12Q4"}`, "SITE_INPUT_JSON_INVALID"},
		{"short-escape", `{"x":"\u123"}`, "SITE_INPUT_JSON_INVALID"},
		{"nested-duplicate", `{"extra":{"a":1,"\u0061":2}}`, "SITE_INPUT_JSON_DUPLICATE_KEY"},
		{"array-object-duplicate", `{"extra":[{"x":1,"x":2}]}`, "SITE_INPUT_JSON_DUPLICATE_KEY"},
		{"root-trailing-comma", `{"version":1,}`, "SITE_INPUT_JSON_INVALID"},
		{"nested-trailing-comma", `{"extra":{"x":1,}}`, "SITE_INPUT_JSON_INVALID"},
		{"missing-colon", `{"version" 1}`, "SITE_INPUT_JSON_INVALID"},
		{"missing-comma", `{"version":1 "x":2}`, "SITE_INPUT_JSON_INVALID"},
		{"unterminated-string", `{"x":"abc}`, "SITE_INPUT_JSON_INVALID"},
		{"false-prefix", `{"x":falsehood}`, "SITE_INPUT_JSON_INVALID"},
		{"incomplete", `{"x":`, "SITE_INPUT_JSON_INVALID"},
		{"nonobject", `[]`, "SITE_INPUT_JSON_INVALID"},
		{"generic-minus", `{"extra":-}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-double-minus", `{"extra":--1}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-leadingzero", `{"extra":-01}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-dot", `{"extra":1.}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-exponent", `{"extra":1e}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-exponent-sign", `{"extra":1e+}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-plus", `{"extra":+1}`, "SITE_INPUT_JSON_INVALID"},
		{"generic-leading-zero", `{"extra":01}`, "SITE_INPUT_JSON_INVALID"},
	} {
		t.Run(tc.name, func(t *testing.T) { requireCode(t, []byte(tc.raw), BlogSiteRoot(), tc.code) })
	}
	unknown := strings.TrimSuffix(blogJSON, "}") + `,"extra":{"emoji":"\ud83d\ude00"}}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"extra":"\ud83d\ude00"}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"extra":"a\/b\u0063"}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"Version":1}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"extra":"é","other":"e\u0301"}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"é":1,"e\u0301":2}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"a":1,"A":2}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	unknown = `{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"extra":[0,-0,1.5,1e2,1E+2,-1E-2,true,false,null]}`
	requireCode(t, []byte(unknown), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	requireCode(t, []byte(`{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[],"extra":"raw`+string([]byte{1})+`control"}`), BlogSiteRoot(), "SITE_INPUT_JSON_INVALID")
	priority01 := strings.TrimSuffix(strings.Replace(blogJSON, `"version":1`, `"version":01`, 1), "}") + `,"extra":"\u0000"}`
	requireCode(t, []byte(priority01), BlogSiteRoot(), "SITE_INPUT_JSON_INVALID")
	escapedSlash := strings.Replace(strings.Replace(blogJSON, "unknown/blog", "unknown\\/blog", 1), "code/sites/blog", "code\\/sites/blog", 1)
	c, err := ParseSiteInputsDeclaration([]byte(escapedSlash), BlogSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	canonicalBlog, err := ParseSiteInputsDeclaration([]byte(blogJSON), BlogSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	if c != canonicalBlog {
		t.Fatal("escaped slash changed parsed declaration")
	}
	validEscapes := strings.TrimSuffix(blogJSON, "}") + `,"extra":"quote:\" slash:\/ backslash:\\ controls:\b\f\n\r\t"}`
	requireCode(t, []byte(validEscapes), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	depth64 := strings.TrimSuffix(blogJSON, "}") + `,"extra":` + strings.Repeat("[", 63) + `0` + strings.Repeat("]", 63) + `}`
	requireCode(t, []byte(depth64), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	depth65 := strings.TrimSuffix(blogJSON, "}") + `,"extra":` + strings.Repeat("[", 64) + `0` + strings.Repeat("]", 64) + `}`
	requireCode(t, []byte(depth65), BlogSiteRoot(), "SITE_INPUT_JSON_DEPTH")
	priority := strings.TrimSuffix(strings.Replace(blogJSON, `"version":1`, `"version":+1`, 1), "}") + `,"extra":{"x":1,"x":2}}`
	requireCode(t, []byte(priority), BlogSiteRoot(), "SITE_INPUT_JSON_DUPLICATE_KEY")
	depth := `{"x":` + strings.Repeat("[", 64) + `0` + strings.Repeat("]", 64) + `}`
	requireCode(t, []byte(depth), BlogSiteRoot(), "SITE_INPUT_JSON_DEPTH")
	escaped := `{"authoredFiles":[],"sourceProfile":"type\u0073cript","packageRoot":"code/sites/blog","graphKey":"unknown/blog","version":1,"authoredTrees":["data"]}`
	a, err := ParseSiteInputsDeclaration([]byte(blogJSON), BlogSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	b, err := ParseSiteInputsDeclaration([]byte(escaped), BlogSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	if a.Digest() != b.Digest() {
		t.Fatal("reordered escaped spelling changed digest")
	}
}

func TestParseSiteInputsDeclarationVersionTokensAndPriority(t *testing.T) {
	for _, token := range []string{"-1", "+1", "1.0", "1e0", "1E0", "01", "1234567890", `"1"`} {
		raw := `{"version":` + token + `,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[]}`
		t.Run(token, func(t *testing.T) { requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED") })
	}
	for _, token := range []string{"0", "2", "10", "999999999"} {
		raw := strings.Replace(blogJSON, `"version":1`, `"version":`+token, 1)
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED")
	}
	raw := strings.Replace(blogJSON, `"version":1`, `"version":2`, 1)
	raw = strings.TrimSuffix(raw, "}") + `,"other":true}`
	requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED")
	raw = strings.TrimSuffix(blogJSON, "}") + `,"other":true}`
	requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_UNKNOWN_MEMBER")
	for _, token := range []string{"+1", "01"} {
		raw = `{"version":1,"other":` + token + `}`
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_JSON_INVALID")
	}
}

func TestParseSiteInputsDeclarationSizeAndBinding(t *testing.T) {
	for _, tc := range []struct {
		raw  string
		root ExpectedSiteRoot
	}{{blogJSON, LandingPageSiteRoot()}, {landingJSON, BlogSiteRoot()}} {
		requireCode(t, []byte(tc.raw), tc.root, "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	}
	big := []byte(blogJSON)
	big = append(big[:len(big)-1], bytes.Repeat([]byte{' '}, 4096-len(big))...)
	big = append(big, '}')
	if _, err := ParseSiteInputsDeclaration(big, BlogSiteRoot()); err != nil {
		t.Fatalf("4096 bytes: %v", err)
	}
	oversized := append([]byte(nil), big...)
	oversized[len(oversized)-1] = 'x'
	oversized = append(oversized[:len(oversized)-1], 'x', '}')
	requireCode(t, oversized, BlogSiteRoot(), "SITE_INPUT_BYTES_TOO_LARGE")
	requireCode(t, nil, BlogSiteRoot(), "SITE_INPUT_JSON_INVALID")
	changed := strings.Replace(blogJSON, "unknown/blog", "unknown/other", 1)
	requireCode(t, []byte(changed), BlogSiteRoot(), "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	multi := strings.Replace(blogJSON, `["data"]`, `["data","z"]`, 1)
	requireCode(t, []byte(multi), BlogSiteRoot(), "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	unsorted := strings.Replace(blogJSON, `["data"]`, `["z","data"]`, 1)
	requireCode(t, []byte(unsorted), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
	for _, key := range []string{"graphKey", "packageRoot", "sourceProfile"} {
		for _, value := range []string{"null", "true", "1", "{}", "[]"} {
			raw := strings.Replace(blogJSON, `"`+key+`":"`+map[string]string{"graphKey": "unknown/blog", "packageRoot": "code/sites/blog", "sourceProfile": "typescript"}[key]+`"`, `"`+key+`":`+value, 1)
			requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
		}
	}
	for _, key := range []string{"authoredTrees", "authoredFiles"} {
		for _, value := range []string{"null", "true", "1", "{}", "[1]", "[null]"} {
			raw := strings.Replace(blogJSON, `"`+key+`":`+map[string]string{"authoredTrees": `["data"]`, "authoredFiles": "[]"}[key], `"`+key+`":`+value, 1)
			requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
		}
	}
	for _, key := range []string{"graphKey", "packageRoot", "sourceProfile"} {
		raw := strings.Replace(blogJSON, map[string]string{"graphKey": "unknown/blog", "packageRoot": "code/sites/blog", "sourceProfile": "typescript"}[key], "wrong", 1)
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	}
	for _, tc := range []struct{ key, from, to string }{{"authoredTrees", `["data"]`, `["other"]`}, {"authoredFiles", "[]", `["other.css"]`}} {
		raw := strings.Replace(blogJSON, tc.from, tc.to, 1)
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	}
	for _, arr := range []string{`["data","data"]`, `["data","\u0064ata"]`} {
		raw := strings.Replace(blogJSON, `["data"]`, arr, 1)
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
	}
	three := strings.Replace(blogJSON, `["data"]`, `["a","b","c"]`, 1)
	requireCode(t, []byte(three), BlogSiteRoot(), "SITE_INPUT_DECLARATION_BINDING_MISMATCH")
	for _, field := range []string{"version", "graphKey", "packageRoot", "sourceProfile", "authoredTrees", "authoredFiles"} {
		raw := strings.Replace(blogJSON, `"`+field+`":`, `"extra_`+field+`":`, 1)
		requireCode(t, []byte(raw), BlogSiteRoot(), "SITE_INPUT_DECLARATION_MALFORMED")
	}
}

func TestDeclarationAccessorsCopyOutAndZero(t *testing.T) {
	raw := []byte(blogJSON)
	d, err := ParseSiteInputsDeclaration(raw, BlogSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	for i := range raw {
		raw[i] = '!'
	}
	digest := d.Digest()
	if d.Version() != 1 || d.GraphKey() != "unknown/blog" || d.PackageRoot() != "code/sites/blog" || d.SourceProfile() != "typescript" || len(d.AuthoredTrees()) != 1 || d.AuthoredTrees()[0] != "data" || len(d.AuthoredFiles()) != 0 || hex.EncodeToString(digest[:]) != blogDigest {
		t.Fatal("mutating complete input changed parsed fields")
	}
	a := d.AuthoredTrees()
	a[0] = "changed"
	if d.AuthoredTrees()[0] != "data" {
		t.Fatal("tree accessor aliases value")
	}
	landing, err := ParseSiteInputsDeclaration([]byte(landingJSON), LandingPageSiteRoot())
	if err != nil {
		t.Fatal(err)
	}
	lf := landing.AuthoredFiles()
	lf[0] = "changed"
	if landing.AuthoredFiles()[0] != "landing.css" {
		t.Fatal("file accessor aliases value")
	}
	files := d.AuthoredFiles()
	if files == nil {
		t.Fatal("empty accessor must be nonnil")
	}
	files = append(files, "x")
	if len(d.AuthoredFiles()) != 0 {
		t.Fatal("file accessor aliases value")
	}
	z := Declaration{}
	if z.Version() != 0 || z.GraphKey() != "" || z.PackageRoot() != "" || z.SourceProfile() != "" || z.Digest() != ([32]byte{}) || z.AuthoredTrees() == nil || z.AuthoredFiles() == nil || len(z.AuthoredTrees()) != 0 || len(z.AuthoredFiles()) != 0 {
		t.Fatal("zero accessors not zero/fresh empty")
	}
}

func TestDeclarationLiteralFramesAndDigests(t *testing.T) {
	cases := []struct {
		raw           string
		root          ExpectedSiteRoot
		frame, digest string
	}{{blogJSON, BlogSiteRoot(), blogFrameHex, blogDigest}, {landingJSON, LandingPageSiteRoot(), landingFrameHex, landingDigest}}
	for _, tc := range cases {
		d, err := ParseSiteInputsDeclaration([]byte(tc.raw), tc.root)
		if err != nil {
			t.Fatal(err)
		}
		got := frameForDeclaration(d)
		want, err := hex.DecodeString(tc.frame)
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(got, want) {
			t.Fatalf("frame mismatch: %x", got)
		}
		digest := d.Digest()
		if hex.EncodeToString(digest[:]) != tc.digest {
			t.Fatal("digest mismatch")
		}
	}
}
