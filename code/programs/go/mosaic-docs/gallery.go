// gallery.go — "One component, nine hosts".
//
// The pitch of Mosaic is that one component description lowers to every host
// UI toolkit. A claim like that is cheap to write and easy to let rot, so this
// page does not make it by hand: it shows the Mosaic source of one real
// component next to the source the REAL emitters generate for it, on every
// build. Nothing on the page is typed in by a person.
//
// How it is produced
// ------------------
// One call per backend to `mosaic-compile pkg <package> --backend <b>`, the
// same entry point a host application uses to consume a package. Every file
// the builder writes is read back and shown verbatim. `pkg` mode (rather than
// the single-component mode the previews use) is what covers all nine
// backends: `electron` exists only there.
//
// Why Card
// --------
// Card is the smallest component in the catalog that is still a real package:
// three text slots, a Column, three Boxes. Its generated output is a few KB
// per host, so a reader can actually compare nine of them.
//
// Safety
// ------
// The emitted source is arbitrary program text: it contains angle brackets,
// ampersands, and for html/webcomponent literal markup. It is rendered only
// through html/template inside <pre><code>, which escapes it. Never
// concatenate it into a page by hand.

package main

import (
	"fmt"
	"html/template"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"unicode/utf8"
)

// The component the gallery is built from.
const (
	galleryPackage   = "mosaic-pkg-card"
	galleryComponent = "Card"
)

// galleryBackend is one host in the gallery.
type galleryBackend struct {
	Name  string // the --backend value, also the section id suffix
	Label string // what a reader calls it
	// Preview says the output can run in a browser, so the page also shows a
	// live frame. Only html and webcomponent qualify; the other seven target
	// native toolkits (or a React/Electron toolchain) that a static docs site
	// cannot run, and showing a fake preview for them would be a lie.
	Preview bool
}

// galleryBackends is the full list, in the order the page presents them. The
// test pins its length at nine so adding or dropping a backend is deliberate.
var galleryBackends = []galleryBackend{
	{"react", "React (TSX)", false},
	{"electron", "Electron (TSX)", false},
	{"swiftui", "SwiftUI", false},
	{"qt", "Qt Quick (QML)", false},
	{"webcomponent", "Web Component", true},
	{"html", "HTML", true},
	{"xaml", "XAML (WinUI)", false},
	{"flutter", "Flutter (Dart)", false},
	{"compose", "Jetpack Compose (Kotlin)", false},
}

// maxGalleryFileBytes bounds one displayed file. The emitters write a few KB;
// a runaway generator should not turn the page into a multi-megabyte download.
const maxGalleryFileBytes = 64 * 1024

// GalleryFile is one file, path relative to its backend's output directory.
type GalleryFile struct {
	Path   string
	Source string
}

// GalleryPane is everything one backend produced.
type GalleryPane struct {
	Backend string
	Label   string
	Files   []GalleryFile
	// Preview is the live frame's path relative to gallery.html, or "".
	Preview string
	// Err is set when the emitter failed. It is shown on the page and also
	// fails the build (see Gallery.Failed): a gallery that claims nine hosts
	// and silently shows eight is exactly the drift it exists to prevent.
	Err string
}

// Gallery is the whole page's data.
type Gallery struct {
	Component string
	Package   string
	Source    []GalleryFile // the Mosaic source: .mil, .mll, .msl
	Panes     []GalleryPane
}

// Failed lists backends that did not produce any source.
func (g Gallery) Failed() []string {
	var bad []string
	for _, p := range g.Panes {
		if p.Err != "" || len(p.Files) == 0 {
			bad = append(bad, p.Backend)
		}
	}
	return bad
}

// Snapshot renders one backend's files as a single deterministic text, the
// form the golden files store. Each file is introduced by a marker line so a
// diff names the file that changed.
func (p GalleryPane) Snapshot() string {
	var b strings.Builder
	for _, f := range p.Files {
		fmt.Fprintf(&b, "=== %s ===\n%s", f.Path, f.Source)
		if !strings.HasSuffix(f.Source, "\n") {
			b.WriteString("\n")
		}
	}
	return b.String()
}

// buildGallery runs the real compiler once per backend. `fixtures` is the same
// sample-slot JSON the component page uses for its preview.
func buildGallery(compiler, root, outDir, fixtures string) Gallery {
	pkgRoot := filepath.Join(root, "code", "packages", "mosaic", galleryPackage)
	g := Gallery{Component: galleryComponent, Package: galleryPackage}

	srcDir := filepath.Join(pkgRoot, "src")
	for _, name := range []string{
		galleryComponent + ".mil",
		galleryComponent + ".mll",
		galleryComponent + ".light.msl",
	} {
		body, err := os.ReadFile(filepath.Join(srcDir, name))
		if err != nil {
			// Shown, not hidden: a missing source file is a real defect.
			body = []byte("(unreadable: " + err.Error() + ")")
		}
		g.Source = append(g.Source, GalleryFile{Path: name, Source: string(body)})
	}

	work, err := os.MkdirTemp("", "mosaic-docs-gallery-*")
	if err != nil {
		for _, be := range galleryBackends {
			g.Panes = append(g.Panes, GalleryPane{Backend: be.Name, Label: be.Label, Err: err.Error()})
		}
		return g
	}
	defer os.RemoveAll(work)

	for _, be := range galleryBackends {
		pane := GalleryPane{Backend: be.Name, Label: be.Label}
		dir := filepath.Join(work, be.Name)
		cmd := exec.Command(compiler, "pkg", pkgRoot, "--backend", be.Name, "--output", dir)
		if out, err := cmd.CombinedOutput(); err != nil {
			pane.Err = strings.TrimSpace(string(out))
			if pane.Err == "" {
				pane.Err = err.Error()
			}
		} else {
			pane.Files, pane.Err = readGalleryFiles(dir)
		}
		if be.Preview && pane.Err == "" {
			pane.Preview = emitGalleryPreview(compiler, root, pkgRoot, outDir, be.Name, fixtures)
		}
		g.Panes = append(g.Panes, pane)
	}
	return g
}

// readGalleryFiles collects every text file under dir, sorted by path so the
// page and the golden files do not depend on directory order.
func readGalleryFiles(dir string) ([]GalleryFile, string) {
	var files []GalleryFile
	err := filepath.WalkDir(dir, func(path string, d os.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, err := filepath.Rel(dir, path)
		if err != nil {
			return err
		}
		body, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		src := string(body)
		switch {
		case len(body) > maxGalleryFileBytes:
			src = fmt.Sprintf("(%d bytes: too large to show)", len(body))
		case !utf8.Valid(body):
			src = "(binary file)"
		}
		files = append(files, GalleryFile{Path: filepath.ToSlash(rel), Source: src})
		return nil
	})
	if err != nil {
		return nil, err.Error()
	}
	sort.Slice(files, func(i, j int) bool { return files[i].Path < files[j].Path })
	return files, ""
}

// emitGalleryPreview writes a runnable project for the browser-hostable
// backends and returns its index.html relative to gallery.html ("" on failure;
// the pane still shows the source).
func emitGalleryPreview(compiler, root, pkgRoot, outDir, backend, fixtures string) string {
	srcDir := filepath.Join(pkgRoot, "src")
	rel := filepath.Join("gallery", "preview-"+backend)
	dir := filepath.Join(outDir, rel)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return ""
	}
	args := []string{
		"--interface", filepath.Join(srcDir, galleryComponent+".mil"),
		"--layout", filepath.Join(srcDir, galleryComponent+".mll"),
		"--style", filepath.Join(srcDir, galleryComponent+".light.msl"),
		"--package-manifest", filepath.Join(pkgRoot, "mosaic-package.toml"),
		"--package-search-path", filepath.Join(root, "code", "packages", "mosaic"),
		"--backend", backend, "--emit-project",
		"--output", filepath.Join(dir, galleryComponent+"."+backendExt[backend]),
	}
	if fixtures != "" {
		if fx, err := os.CreateTemp("", "mosaic-docs-gallery-fixtures-*.json"); err == nil {
			_, _ = fx.WriteString(fixtures)
			fx.Close()
			defer os.Remove(fx.Name())
			args = append(args, "--fixtures", fx.Name())
		}
	}
	if err := exec.Command(compiler, args...).Run(); err != nil {
		_ = os.RemoveAll(dir)
		return ""
	}
	return filepath.ToSlash(filepath.Join(rel, "index.html"))
}

// galleryCSS is the little the gallery adds to baseCSS. No tabs, no script:
// every backend is a plain section, reachable from the contents list, so the
// page works with JavaScript off and reads linearly in a screen reader.
const galleryCSS = `
.toc { display:flex; flex-wrap:wrap; gap:6px; margin:0 0 8px; padding:0; list-style:none; }
.toc a { display:inline-block; background:var(--card); border:1px solid var(--line);
         border-radius:7px; padding:3px 9px; text-decoration:none; font-size:13px; }
section.host { border-top:1px solid var(--line); margin-top:26px; padding-top:4px; }
section.host h2 { font-size:19px; text-transform:none; letter-spacing:0; color:var(--fg);
                  margin:18px 0 4px; }
section.host h3 { font-size:13px; margin:16px 0 6px; font-weight:600; color:var(--muted); }
pre.src { background:var(--code); border:1px solid var(--line); border-radius:8px;
          padding:12px; overflow:auto; margin:0; max-height:420px; }
pre.src code { font-size:12.5px; line-height:1.45; white-space:pre; }
`

var galleryTmpl = template.Must(template.New("gallery").Parse(`<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>One component, nine hosts — Mosaic</title><style>` + baseCSS + galleryCSS + `</style>
<div class="wrap">
<p class="sub"><a href="index.html">← All components</a></p>
<h1>One component, nine hosts</h1>
<p class="sub">The same <code>{{.Component}}</code> component from <code>{{.Package}}</code>,
written once in Mosaic and lowered to nine host toolkits. Every listing below is the output of the
real <code>mosaic-compile</code> emitters, regenerated on every build of this site — none of it is
typed in by hand, so it cannot drift from what the compiler does.</p>

<nav aria-label="Hosts"><ul class="toc">
<li><a href="#mosaic-source">Mosaic source</a></li>
{{range .Panes}}<li><a href="#host-{{.Backend}}">{{.Label}}</a></li>{{end}}
</ul></nav>

<section class="host" id="mosaic-source" aria-labelledby="h-mosaic-source">
<h2 id="h-mosaic-source">Mosaic source</h2>
<p class="note">Three small files: the interface (slots and events), the layout (structure), and the
style (parts and tokens). This is everything an author writes.</p>
{{range .Source}}<h3>{{.Path}}</h3>
<pre class="src"><code>{{.Source}}</code></pre>
{{end}}</section>

{{range .Panes}}<section class="host" id="host-{{.Backend}}" aria-labelledby="h-{{.Backend}}">
<h2 id="h-{{.Backend}}">{{.Label}}</h2>
<p class="note"><code>mosaic-compile pkg {{$.Package}} --backend {{.Backend}}</code></p>
{{if .Err}}<div class="err">This backend failed.

{{.Err}}</div>{{end}}
{{if .Preview}}<h3>Live preview</h3>
{{/* Same sandbox reasoning as the component pages: the emitted project loads
    its runtime as a module script, which a scripts-only sandbox blocks. The
    content is this repository's own compiler output, produced in this build. */}}
<iframe class="preview" src="{{.Preview}}" title="{{.Label}} live preview" loading="lazy"
 sandbox="allow-scripts allow-same-origin"></iframe>
{{end}}
{{range .Files}}<h3>{{.Path}}</h3>
<pre class="src"><code>{{.Source}}</code></pre>
{{end}}</section>
{{end}}
</div>
`))

// renderGallery writes gallery.html.
func renderGallery(g Gallery, outDir string) error {
	f, err := os.Create(filepath.Join(outDir, "gallery.html"))
	if err != nil {
		return err
	}
	err = galleryTmpl.Execute(f, g)
	if cerr := f.Close(); err == nil {
		err = cerr
	}
	return err
}
