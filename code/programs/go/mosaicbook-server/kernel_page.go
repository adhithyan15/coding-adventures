// kernel_page.go — the Kernel section's API and pages
//
//	GET /api/kernel                      the sidebar's list: primitives and stories
//	GET /kernel/{primitive}/{story}      one story: outline, transcript, findings
//
// The page is rendered by html/template, which escapes every value for the
// place it lands in (CWE-79). Nothing from a dump is used as markup, a URL, a
// style or a script, and the page's Content-Security-Policy allows no script.
//
// A name can hold characters that are invisible or that reorder the text around
// them. visibly shows those as \u{hex}, so what a reader sees is what is there,
// and each name sits in <bdi> so right-to-left letters stay in their own box.

package main

import (
	"bytes"
	"fmt"
	"html/template"
	"io"
	"io/fs"
	"log"
	"net/http"
	"strings"
	"unicode"
)

// loadKernel reads the dumps once. main passes the embedded files; a test
// passes its own.
func (s *Server) loadKernel(fsys fs.FS) {
	s.kernelBook, s.kernelErr = loadKernelBook(fsys)
	if s.kernelErr != nil {
		log.Printf("Kernel section: %v", s.kernelErr)
	}
	log.Printf("loaded %d kernel primitive(s)", len(s.kernelBook.Primitives))
}

// visibly replaces every control, format, private-use and line or paragraph
// separator character with its \u{hex} spelling.
func visibly(text string) string {
	var out strings.Builder
	for _, r := range text {
		if unicode.In(r, unicode.Cc, unicode.Cf, unicode.Co, unicode.Zl, unicode.Zp) {
			fmt.Fprintf(&out, `\u{%x}`, r)
			continue
		}
		out.WriteRune(r)
	}
	return out.String()
}

func (s *Server) handleAPIKernel(w http.ResponseWriter, r *http.Request) {
	type story struct {
		ID    string `json:"id"`
		Title string `json:"title"`
	}
	type primitive struct {
		ID      string  `json:"id"`
		Title   string  `json:"title"`
		Stories []story `json:"stories"`
	}
	response := struct {
		Primitives []primitive `json:"primitives"`
		Error      string      `json:"error,omitempty"`
	}{Primitives: []primitive{}}
	for _, p := range s.kernelBook.Primitives {
		entry := primitive{ID: p.Tag, Title: visibly(p.Title)}
		for _, st := range p.Stories {
			entry.Stories = append(entry.Stories, story{ID: st.ID, Title: visibly(st.Title)})
		}
		response.Primitives = append(response.Primitives, entry)
	}
	if s.kernelErr != nil {
		// One problem a line: keep the newlines, make everything else visible.
		problems := strings.Split(s.kernelErr.Error(), "\n")
		for i := range problems {
			problems[i] = visibly(problems[i])
		}
		response.Error = strings.Join(problems, "\n")
	}
	writeJSON(w, response)
}

func (s *Server) handleKernelStory(w http.ResponseWriter, r *http.Request) {
	primitive, story, ok := s.kernelBook.find(r.PathValue("primitive"), r.PathValue("story"))
	if !ok {
		// The request is not echoed back.
		http.Error(w, "no such kernel story", http.StatusNotFound)
		return
	}
	writeKernelPage(w, kernelPageTemplate, kernelPageData{primitive, story})
}

type kernelPageData struct {
	Primitive kernelPrimitive
	Story     kernelStory
}

// pageRenderer is the one thing writeKernelPage needs of a template.
type pageRenderer interface {
	Execute(io.Writer, any) error
}

// writeKernelPage renders into a buffer first, so a template that fails part
// way sends an error and not half a page.
func writeKernelPage(w http.ResponseWriter, renderer pageRenderer, data kernelPageData) {
	var page bytes.Buffer
	if err := renderer.Execute(&page, data); err != nil {
		log.Printf("kernel page: %v", err)
		http.Error(w, "cannot render the page", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.Header().Set("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Write(page.Bytes()) //nolint:errcheck
}

// The page is one column of wrapping text with no fixed width, so it reads at
// 320 CSS pixels and at any zoom without scrolling sideways (PF02).
var kernelPageTemplate = template.Must(template.New("kernel").Funcs(template.FuncMap{
	"visibly": visibly,
}).Parse(`<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Kernel / {{visibly .Primitive.Title}} / {{visibly .Story.Title}}</title>
<style>
:root { color-scheme: light dark; --line: #d0d0d0; --soft: #f3f3f3; }
@media (prefers-color-scheme: dark) { :root { --line: #444; --soft: #222; } }
* { box-sizing: border-box; }
body { font-family: system-ui, sans-serif; margin: 0; padding: 12px; line-height: 1.45; overflow-wrap: anywhere; }
h1 { font-size: 1.25rem; margin: 0 0 4px; }
h2 { font-size: 1.05rem; margin: 0 0 8px; }
h3 { font-size: 0.9rem; margin: 12px 0 4px; }
section { border: 1px solid var(--line); border-radius: 6px; padding: 10px; margin: 12px 0; min-width: 0; }
code { font-family: ui-monospace, monospace; background: var(--soft); white-space: pre-wrap; }
ul, ol { margin: 4px 0; padding-left: 20px; }
</style>
</head>
<body>
<h1>Kernel / {{visibly .Primitive.Title}} / {{visibly .Story.Title}}</h1>
<p><code>{{.Primitive.Tag}}</code> from the recording kit. No platform draws it here.</p>
{{range .Story.Cases}}<section>
<h2>{{visibly .Title}}</h2>
<p>Input, {{.InputBytes}} bytes, first characters: <code><bdi>{{visibly .Input}}</bdi></code></p>
{{if .Refused}}<p><strong>Refused by the kit:</strong> {{visibly .Refused}}</p>
{{else}}<h3>Outline</h3>
<ul>{{range .Nodes}}
<li>depth {{.Depth}}: <strong>{{.Role}}</strong>{{if .Level}} level {{.Level}}{{end}}{{if ne .Provenance "-"}} named <q><bdi>{{visibly .Name}}</bdi></q> ({{.Provenance}}){{end}}; states: {{.States}}; actions: {{.Actions}}</li>{{end}}
</ul>
<h3>Reader transcript</h3>
<ol>{{range .Said}}
<li><bdi>{{visibly .}}</bdi></li>{{end}}
</ol>
<h3>Checker findings</h3>
{{if .Findings}}<ul>{{range .Findings}}
<li><strong>{{.Problem}}</strong> at outline line {{.Node}}</li>{{end}}
</ul>{{else}}<p>None. Checker version 0 found nothing; that is not a claim that this is accessible.</p>{{end}}
{{end}}</section>
{{end}}</body>
</html>
`))
