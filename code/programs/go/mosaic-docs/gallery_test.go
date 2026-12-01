package main

// Tests for the "One component, nine hosts" gallery.
//
// Two kinds live here, and the difference matters:
//
//   - Pure tests (escaping, page structure, snapshot format) need no compiler
//     and always run.
//   - Compiler tests (golden snapshots, nine panes in a real build) need
//     `mosaic-compile`. They find it through $MOSAIC_COMPILE or the cargo
//     release directory. When it is absent they skip LOUDLY locally, but the
//     deploy workflow sets MOSAIC_DOCS_REQUIRE_COMPILER=1 so a missing
//     compiler there is a failure: a gate that skips itself in the one place it
//     is meant to run guards nothing.
//
// Regenerate the goldens after an intended emitter change with:
//
//	go test -run Golden -update

import (
	"flag"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var update = flag.Bool("update", false, "rewrite the golden snapshots")

const repoRoot = "../../../.."

func compilerPath(t *testing.T) string {
	t.Helper()
	candidates := []string{os.Getenv("MOSAIC_COMPILE"),
		filepath.Join(repoRoot, "code", "packages", "rust", "target", "release", "mosaic-compile")}
	for _, c := range candidates {
		if c == "" {
			continue
		}
		if abs, err := filepath.Abs(c); err == nil {
			if st, err := os.Stat(abs); err == nil && !st.IsDir() {
				return abs
			}
		}
	}
	if os.Getenv("MOSAIC_DOCS_REQUIRE_COMPILER") == "1" {
		t.Fatal("mosaic-compile not found and MOSAIC_DOCS_REQUIRE_COMPILER=1")
	}
	t.Skip("mosaic-compile not built; set MOSAIC_COMPILE to run this test")
	return ""
}

func TestGalleryListsNineBackends(t *testing.T) {
	want := []string{"react", "electron", "swiftui", "qt", "webcomponent", "html", "xaml", "flutter", "compose"}
	if len(galleryBackends) != len(want) {
		t.Fatalf("got %d backends, want %d", len(galleryBackends), len(want))
	}
	for i, w := range want {
		if galleryBackends[i].Name != w {
			t.Errorf("backend %d = %q, want %q", i, galleryBackends[i].Name, w)
		}
	}
}

// Emitted source is program text. It must reach the page escaped, including
// the sequences that would break out of <pre><code>.
func TestGalleryEscapesEmittedSource(t *testing.T) {
	evil := `</code></pre><script>alert("x")</script> & <img src=x onerror=1>`
	g := Gallery{
		Component: "Card", Package: "p",
		Source: []GalleryFile{{Path: "Card.mil", Source: evil}},
		Panes: []GalleryPane{{Backend: "html", Label: "HTML",
			Files: []GalleryFile{{Path: evil, Source: evil}}, Err: evil}},
	}
	dir := t.TempDir()
	if err := renderGallery(g, dir); err != nil {
		t.Fatal(err)
	}
	body, _ := os.ReadFile(filepath.Join(dir, "gallery.html"))
	page := string(body)
	for _, raw := range []string{"<script>alert", "<img src=x", `</code></pre><script`} {
		if strings.Contains(page, raw) {
			t.Errorf("page contains unescaped %q", raw)
		}
	}
	if !strings.Contains(page, "&lt;script&gt;alert(&#34;x&#34;)&lt;/script&gt;") {
		t.Error("escaped form of the payload is missing")
	}
}

func TestGalleryFailedFlagsEmptyAndErroredPanes(t *testing.T) {
	g := Gallery{Panes: []GalleryPane{
		{Backend: "a", Files: []GalleryFile{{Path: "x", Source: "y"}}},
		{Backend: "b", Err: "boom"},
		{Backend: "c"},
	}}
	got := strings.Join(g.Failed(), ",")
	if got != "b,c" {
		t.Errorf("Failed() = %q, want b,c", got)
	}
}

// Every backend's output is pinned to a golden file, so an emitter change
// shows up as a reviewable diff instead of silently altering the published
// site.
func TestGalleryGoldenSnapshots(t *testing.T) {
	compiler := compilerPath(t)
	g := buildGallery(compiler, repoRoot, t.TempDir(), "")
	if bad := g.Failed(); len(bad) > 0 {
		t.Fatalf("backends produced no source: %v", bad)
	}
	for _, p := range g.Panes {
		path := filepath.Join("testdata", "gallery", p.Backend+".golden")
		got := p.Snapshot()
		if *update {
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte(got), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(path)
		if err != nil {
			t.Fatalf("%s: %v (run with -update to create it)", p.Backend, err)
		}
		if string(want) != got {
			t.Errorf("%s output drifted from %s; if intended, run `go test -run Golden -update` and review the diff", p.Backend, path)
		}
	}
}

// The built docs must contain all nine panes, each with real source, and the
// two browser-hostable ones must carry a live preview that exists on disk.
func TestGalleryBuiltSiteHasNinePanes(t *testing.T) {
	compiler := compilerPath(t)
	out := t.TempDir()
	g := buildGallery(compiler, repoRoot, out, "")
	if err := renderGallery(g, out); err != nil {
		t.Fatal(err)
	}
	body, err := os.ReadFile(filepath.Join(out, "gallery.html"))
	if err != nil {
		t.Fatal(err)
	}
	page := string(body)
	for _, be := range galleryBackends {
		id := `id="host-` + be.Name + `"`
		start := strings.Index(page, id)
		if start < 0 {
			t.Errorf("pane %s missing from gallery.html", be.Name)
			continue
		}
		end := strings.Index(page[start:], "</section>")
		section := page[start : start+end]
		if !strings.Contains(section, "<pre class=\"src\"><code>") {
			t.Errorf("pane %s has no source listing", be.Name)
		}
		if strings.Contains(section, "This backend failed") {
			t.Errorf("pane %s reports a failure", be.Name)
		}
		hasFrame := strings.Contains(section, "<iframe")
		if hasFrame != be.Preview {
			t.Errorf("pane %s: iframe present = %v, want %v", be.Name, hasFrame, be.Preview)
		}
	}
	for _, name := range []string{"html", "webcomponent"} {
		if _, err := os.Stat(filepath.Join(out, "gallery", "preview-"+name, "index.html")); err != nil {
			t.Errorf("preview for %s not written: %v", name, err)
		}
	}
}
