// subprocess_test.go — the preview, check, degradation and fixture paths that
// run mosaic-compile, against the fake in fake_compiler_test.go.

package main

import (
	"context"
	"encoding/json"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func write(t *testing.T, path, text string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

const labelDescription = `{"component":"Button","slots":[{"name":"label","type":"text"}]}`

const labelStories = `{"stories":[{"name":"Primary","fixtures":{"label":"Send"}}]}`

// packageWith lays out a one-component package whose interface file holds mil.
func packageWith(t *testing.T, mil, stories string) (root string) {
	t.Helper()
	root = t.TempDir()
	write(t, filepath.Join(root, "pkg", "mosaic-package.toml"), "")
	write(t, filepath.Join(root, "pkg", "src", "Button.mil"), mil)
	write(t, filepath.Join(root, "pkg", "src", "Button.mll"), "")
	write(t, filepath.Join(root, "pkg", "src", "Button.stories.json"), stories)
	return root
}

func TestPreviewWrapsEachBackendAndPassesTheStorysFixtures(t *testing.T) {
	s := newServer(packageWith(t, labelDescription, labelStories), fakeCompiler(t))
	for backend, want := range map[string]string{
		"html":         "<body></script>compiled Send</body>",
		"webcomponent": "<\\/script>compiled Send\n</script>\n<button></button>",
		"react":        "<\\/script>compiled Send\nconst root",
		"paint":        "\x89PNG",
	} {
		w := get(t, s, "/preview/"+backend+"/pkg/src/Button/Primary")
		if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), want) {
			t.Errorf("%s: %d %q", backend, w.Code, w.Body.String())
		}
		if got := w.Header().Get("Content-Security-Policy"); (got == "script-src 'none'") != (backend == "html") {
			t.Errorf("%s: CSP %q", backend, got)
		}
	}
	// An unknown story falls back to the first.
	if body := get(t, s, "/preview/html/pkg/src/Button/Renamed").Body.String(); !strings.Contains(body, "compiled Send") {
		t.Errorf("fallback: %q", body)
	}
	if w := get(t, s, "/preview/html/Button"); w.Code != http.StatusBadRequest {
		t.Errorf("short path: %d", w.Code)
	}
}

func TestPreviewShowsCompileFailuresEscaped(t *testing.T) {
	for mil, want := range map[string]string{
		"fail":      "mosaic-compile failed: boom &lt;b&gt;",
		"silent":    "mosaic-compile exited with error",
		"no-output": "cannot read compiler output",
	} {
		s := newServer(packageWith(t, mil, `{"stories":[{"name":"Primary","fixtures":{}}]}`), fakeCompiler(t))
		for _, backend := range []string{"html", "paint"} {
			w := get(t, s, "/preview/"+backend+"/pkg/src/Button/Primary")
			if !strings.Contains(w.Body.String(), want) {
				t.Errorf("%s %s: %q", mil, backend, w.Body.String())
			}
		}
	}
}

func checkServer(t *testing.T, mil, stories string) *Server {
	t.Helper()
	return &Server{
		root:         packageWith(t, mil, stories),
		compilerPath: fakeCompiler(t),
		kernelFS:     kernelFixture(goodRoster, goodDump),
	}
}

func TestCheckCompilesEveryBackendAndCountsTheKernel(t *testing.T) {
	summary, err := checkServer(t, labelDescription, labelStories).checkStories(context.Background(), 2, "")
	if err != nil {
		t.Fatal(err)
	}
	want := storyCheckSummary{Components: 1, Stories: 1, Compilations: 4, KernelPrimitives: 1, KernelStories: 1}
	if summary != want {
		t.Fatalf("summary %+v, want %+v", summary, want)
	}
}

func TestCheckFailsOnAPaintOutputThatIsNotAPNGUnlessRecorded(t *testing.T) {
	// The description is valid JSON, so fixtures pass; the leading directive
	// is what the compile step reads.
	s := checkServer(t, "not-png", `{"stories":[{"name":"Primary","fixtures":{}}]}`)
	_, err := s.checkStories(context.Background(), 1, "")
	if err == nil || !strings.Contains(err.Error(), "paint output is not a PNG") {
		t.Fatalf("got %v", err)
	}
	recorded := filepath.Join(t.TempDir(), "degradations.json")
	write(t, recorded, `{"degradations":[{"component":"pkg/src/Button","story":"Primary","backend":"paint","errorContains":"not a PNG","issue":1}]}`)
	summary, err := s.checkStories(context.Background(), 1, recorded)
	if err != nil || summary.RecordedDegradations != 1 {
		t.Fatalf("recorded: %+v, %v", summary, err)
	}

	s = checkServer(t, "fail", `{"stories":[{"name":"Primary","fixtures":{}}]}`)
	if _, err := s.checkStories(context.Background(), 1, ""); err == nil || !strings.Contains(err.Error(), "boom") {
		t.Fatalf("compile failure: %v", err)
	}
	s.root = filepath.Join(s.root, "absent")
	if _, err := s.checkStories(context.Background(), 1, ""); err == nil || !strings.Contains(err.Error(), "no renderable Mosaic components") {
		t.Fatalf("an absent root: %v", err)
	}
}

func TestRecordedDegradationFilesAreValidated(t *testing.T) {
	const entry = `{"component":"C","story":"S","backend":"html","errorContains":"e","issue":1}`
	for text, want := range map[string]string{
		"{":                                    "parse recorded degradations",
		`{"degradations":[{"component":"C"}]}`: "require component, story",
		`{"degradations":[` + entry + `,` + entry + `]}`:                   "duplicate recorded degradation",
		`{"degradations":[` + strings.Replace(entry, "1}", "0}", 1) + `]}`: "positive issue",
	} {
		path := filepath.Join(t.TempDir(), "d.json")
		write(t, path, text)
		if _, err := loadRecordedDegradations(path); err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("%s: %v", text, err)
		}
		s := checkServer(t, labelDescription, labelStories)
		if _, err := s.checkStories(context.Background(), 1, path); err == nil {
			t.Errorf("%s passed --check", text)
		}
	}
	if _, err := loadRecordedDegradations(filepath.Join(t.TempDir(), "absent")); err == nil {
		t.Error("an absent file loaded")
	}
}

func TestDegradationsAreFilteredToTheSelectedComponent(t *testing.T) {
	root := packageWith(t, labelDescription, labelStories)
	write(t, filepath.Join(root, "pkg", "fake-report"), `{"schemaVersion":1,"profile":"permissive","package":"p","backend":"qt",
		"degradations":[{"code":"mine","component":"Button"},{"code":"theirs","component":"Other"},{"code":"all","component":"*"}]}`)
	s := newServer(root, fakeCompiler(t))
	w := get(t, s, "/api/degradations/qt/pkg/src/Button")
	var got DegradationsResponse
	if err := json.Unmarshal(w.Body.Bytes(), &got); err != nil {
		t.Fatal(err)
	}
	if !got.Available || got.NativeComplete || len(got.Degradations) != 2 ||
		got.Degradations[0].Code != "mine" || got.Degradations[1].Code != "all" {
		t.Fatalf("unexpected: %+v", got)
	}
}

func TestDegradationFailuresAreErrors(t *testing.T) {
	for report, want := range map[string]string{
		"fail":   "mosaic-compile pkg failed: boom",
		"silent": "exited with error",
		"":       "did not write",
		"{":      "cannot parse",
		"{" + strings.Repeat(" ", maxDegradationReportBytes): "exceeds",
	} {
		root := packageWith(t, labelDescription, labelStories)
		write(t, filepath.Join(root, "pkg", "fake-report"), report)
		s := &Server{compilerPath: fakeCompiler(t)}
		_, err := s.analyzeDegradations(Component{ID: "Button", ManifestPath: filepath.Join(root, "pkg", "mosaic-package.toml")}, "qt")
		if err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("%.10q: %v", report, err)
		}
	}
}

func TestStoryFixturesAreCheckedAgainstTheDescribedInterface(t *testing.T) {
	for name, tc := range map[string]struct{ mil, want string }{
		"accepted":        {labelDescription, ""},
		"other component": {`{"component":"Other"}`, `describes component "Other"`},
		"undeclared slot": {`{"component":"Button","slots":[]}`, "undeclared slot"},
		"not JSON":        {"{", "invalid mosaic-compile --describe JSON"},
		"compiler fails":  {"fail", "--describe failed: boom"},
		"silent failure":  {"silent", "--describe exited with error"},
	} {
		s := &Server{root: packageWith(t, tc.mil, labelStories), compilerPath: fakeCompiler(t)}
		components, err := s.discoverValidatedComponents()
		if err != nil || len(components) != 1 {
			t.Fatalf("%s: %d components, %v", name, len(components), err)
		}
		got := components[0].StoriesError
		if (tc.want == "") != (got == "") || !strings.Contains(got, tc.want) {
			t.Errorf("%s: %q", name, got)
		}
	}
}
