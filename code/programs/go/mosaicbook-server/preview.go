// preview.go — /preview/{backend}/{component_id}/{story_name} handler
//
// The preview endpoint is the heart of MosaicBook: it compiles a component
// (three-file .mil/.mll/.msl, or a legacy .mosaic) to a given backend and returns either a self-contained HTML page or a Paint
// PNG suitable for display inside an <iframe> in the browser shell.
//
// # Backend wrapping strategies
//
// Each backend produces a different kind of output that requires a different
// HTML wrapper:
//
//   html backend:
//     The compiler emits an HTML fragment (e.g. <div class="card">…</div>).
//     We embed it directly in the <body> of a minimal full HTML page.
//
//   webcomponent backend:
//     The compiler emits a JavaScript file that defines a Custom Element via
//     customElements.define("component-name", class extends HTMLElement {…}).
//     We wrap it in a <script type="module"> and add a usage tag below.
//
//   react backend:
//     The compiler emits JSX/TSX.  We load React + ReactDOM + Babel from
//     unpkg CDN and use Babel's in-browser transform (type="text/babel") to
//     avoid a build step.  No Vite, no webpack — Phase 1 keeps it simple.
//
//   paint backend:
//     The compiler emits binary PNG data. We serve it directly as image/png;
//     the iframe renders the snapshot without a browser-side build step.
//
// # Error handling
//
// If compilation fails (compiler not on PATH, syntax error, etc.) we return
// an HTML error page with the error message displayed in a styled box instead
// of returning a 5xx JSON error.  This keeps the iframe useful as a
// debugging surface.

package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"html"
	"net/http"
	"regexp"
	"strings"
	"time"
)

// The interactive preview keeps its own budget so a slow compile does not
// occupy the same request indefinitely. The catalogue checker sets its own.
const previewCompileTimeout = 15 * time.Second

// A preview compiler finishes when its context is canceled. The server
// supplies the subprocess adapter at the route boundary.
type previewCompiler func(context.Context, Component, string, *Story) ([]byte, error)

// validBackends is the set of directly previewable backends.
var validBackends = map[string]bool{
	"html":         true,
	"webcomponent": true,
	"react":        true,
	"paint":        true,
}

// handlePreview handles GET /preview/{backend}/{component_id}/{story_name}.
//
// URL path segments after /preview/ are parsed manually so we don't need a
// third-party router — stdlib's ServeMux can route on /preview/ prefix and we
// split the rest here.
func (s *Server) handlePreview(w http.ResponseWriter, r *http.Request, compile previewCompiler, timeout time.Duration) {
	ctx, cancel := context.WithTimeout(r.Context(), timeout)
	defer cancel()

	// Strip the /preview/ prefix and split into parts.
	// Path looks like: /preview/html/src%2FButton/Default
	// After TrimPrefix: "html/src%2FButton/Default"
	//
	// Note: the Go HTTP server URL-decodes path segments, so a %2F in the
	// component_id becomes "/" before we see it.  We receive the component_id
	// as a plain path segment with slashes.  For this reason we join all parts
	// after index 0 (backend) except the last (story_name) as the component_id.
	suffix := strings.TrimPrefix(r.URL.Path, "/preview/")
	parts := strings.SplitN(suffix, "/", 3)
	if len(parts) < 3 {
		http.Error(w, "invalid preview path; expected /preview/{backend}/{component_id}/{story_name}", http.StatusBadRequest)
		return
	}

	backend := parts[0]
	// The component_id can contain slashes (e.g. "src/Button").
	// We split into at most 3 to get [backend, component_id_with_slashes, story].
	// But SplitN(3) already gave us [backend, rest_of_path_and_story].
	// Re-split the third segment to peel off the story name at the end.
	componentAndStory := strings.SplitN(parts[1]+"/"+parts[2], "/", -1)
	if len(componentAndStory) < 2 {
		http.Error(w, "invalid preview path; missing story_name", http.StatusBadRequest)
		return
	}
	storyName := componentAndStory[len(componentAndStory)-1]
	componentID := strings.Join(componentAndStory[:len(componentAndStory)-1], "/")

	// Validate the backend before doing any work.
	if !validBackends[backend] {
		http.Error(w, fmt.Sprintf("unknown backend %q; supported: html, webcomponent, react, paint", backend), http.StatusBadRequest)
		return
	}

	// Look up the component in our catalogue.
	found := s.findComponent(componentID)
	if found == nil {
		http.Error(w, fmt.Sprintf("component %q not found", componentID), http.StatusNotFound)
		return
	}

	// Resolve the requested story so its fixtures reach the compiler.
	//
	// The story name was parsed out of the URL and then discarded, so every
	// story of a component rendered identically -- a variant gallery of eight
	// identical buttons (#14459). An unknown name is not an error: falling
	// back to the first story keeps a stale bookmark or a renamed story
	// previewing rather than 404ing, and the story list in the UI is the
	// source of truth for what exists.
	var story *Story
	for i := range found.Stories {
		if found.Stories[i].Name == storyName {
			story = &found.Stories[i]
			break
		}
	}
	if story == nil && len(found.Stories) > 0 {
		story = &found.Stories[0]
	}

	if backend == "paint" {
		compiled, compileErr := compile(ctx, *found, backend, story)
		compileErr = previewDeadlineError(ctx, compileErr)
		if compileErr != nil {
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			fmt.Fprint(w, errorPage(previewDiagnostic(compileErr), backend, found.ID, storyName))
			return
		}
		w.Header().Set("Content-Type", "image/png")
		w.Header().Set("Content-Disposition", "inline")
		_, _ = w.Write(compiled)
		return
	}

	compiled, compileErr := compile(ctx, *found, backend, story)
	compileErr = previewDeadlineError(ctx, compileErr)

	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	// For the html backend the compiled output is a static HTML fragment with no
	// intended script execution.  The CSP blocks scripts so that even if the
	// compiler emits a <script> tag (e.g. for a dynamic component), it cannot run.
	// webcomponent/react backends intentionally need script execution and use
	// safeForScriptTag to prevent </script> injection instead.
	if backend == "html" {
		w.Header().Set("Content-Security-Policy", "script-src 'none'")
	}

	if compileErr != nil {
		// Show a styled error page inside the iframe rather than a 5xx response.
		// This makes it easy to see compiler errors without opening DevTools.
		fmt.Fprint(w, errorPage(previewDiagnostic(compileErr), backend, found.ID, storyName))
		return
	}

	// Wrap the compiled output in the appropriate HTML page for this backend.
	fmt.Fprint(w, wrapForBackend(string(compiled), backend, *found, story))
}

// previewDeadlineError discards output produced after the request or preview
// deadline, preserving the context error as the authoritative result.
func previewDeadlineError(ctx context.Context, compileErr error) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	return compileErr
}

func previewDiagnostic(err error) string {
	switch {
	case errors.Is(err, context.DeadlineExceeded):
		return "Preview compilation timed out."
	case errors.Is(err, context.Canceled):
		return "Preview compilation canceled."
	default:
		return err.Error()
	}
}

var scriptEndTag = regexp.MustCompile(`(?i)</script`)

// safeForScriptTag escapes a string so it cannot break out of a <script> block.
//
// If `compiled` contains the literal sequence `</script`, the browser would
// interpret it as the end of the script block and begin parsing HTML — a form
// of injection known as "script tag injection."  Replacing `</script` with
// `<\/script` (the backslash-escape is valid JavaScript) neutralises the
// sequence without altering the runtime value of any string literals in the
// script.
//
// This mitigation is applied to the webcomponent and react backends, where the
// compiled output is embedded inside <script> tags.  It is NOT applied to the
// html backend because the output is placed in <body>, not inside a script,
// and the html backend already adds a `script-src 'none'` CSP header.
func safeForScriptTag(s string) string {
	return scriptEndTag.ReplaceAllStringFunc(s, func(tag string) string {
		return `<\/` + tag[2:]
	})
}

// wrapForBackend wraps compiled output in a self-contained HTML page for iframe
// display. The catalogue component identifies the emitter's entry point, and
// the resolved story provides the fixture data for browser-native controls.
//
// # Security
//
// For the html backend a `Content-Security-Policy: script-src 'none'` response
// header is set by the caller (handlePreview) to prevent any script from running
// in the HTML preview page.  This is appropriate because the html backend emits
// HTML fragments — static layout — with no intended script execution.
//
// For the webcomponent and react backends, script execution is intentional.
// We apply safeForScriptTag to the compiled output to prevent `</script>` in
// the compiler's output from prematurely closing the enclosing <script> block.
func wrapForBackend(compiled string, backend string, component Component, story *Story) string {
	componentID := component.ID
	compName := componentNameFromID(componentID)

	// The name is interpolated into an *executing* script block below, so it
	// must be an inert identifier. Discovery already rejects anything else,
	// but that guard lives three call frames away and only covers the
	// discovery paths that exist today — the next one added would silently
	// reintroduce script injection here. Enforce the invariant at the sink,
	// where it actually matters, rather than trusting the caller.
	//
	// NOTE: this validates compName — the LAST segment of the ID — only. The
	// full componentID is NOT sanitised and must never be interpolated into
	// a wrapper arm (a `data-component` attribute for debugging is the
	// obvious way that mistake gets made). Today it reaches only errorPage,
	// which escapes it.
	if !validComponentBase.MatchString(compName) {
		return errorPage(
			fmt.Sprintf("component name %q is not a valid identifier", compName),
			backend, componentID, "")
	}

	switch backend {

	case "html":
		// The compiler emits an HTML fragment; embed it verbatim in a full page.
		// The body margin and font-family match typical browser defaults so
		// previews look consistent without the shell's CSS bleeding through.
		//
		// Security: the caller sets `Content-Security-Policy: script-src 'none'`
		// for this backend.  The HTML output is structural — no scripts expected.
		return fmt.Sprintf(`<!DOCTYPE html>
<html><head><meta charset="utf-8">
<style>body{margin:8px;font-family:sans-serif}</style>
</head>
<body>%s</body></html>`, compiled)

	case "webcomponent", "react":
		fixtures := map[string]interface{}{}
		if story != nil && story.Fixtures != nil {
			fixtures = story.Fixtures
		}
		// json.Marshal escapes the HTML delimiter characters, including those
		// in fixture keys. Keep this data outside the executable script.
		encodedFixtures, err := json.Marshal(fixtures)
		if err != nil {
			return errorPage("could not encode story fixtures", backend, componentID, "")
		}
		if backend == "webcomponent" {
			tag := toKebabCase(compName)
			if component.InterfacePath != "" {
				tag = "mos-" + tag
			}
			return wrapWebComponent(compiled, encodedFixtures, tag)
		}
		return wrapReact(compiled, encodedFixtures, compName)

	default:
		// Should never reach here because handlePreview validates the backend.
		return fmt.Sprintf(`<!DOCTYPE html><html><body>Unknown backend: %s</body></html>`, html.EscapeString(backend))
	}
}

// The generated element's own attribute contract determines which fixtures
// may be set. In particular, never turn arbitrary fixture keys into handlers.
func wrapWebComponent(compiled string, fixtures []byte, tag string) string {
	return fmt.Sprintf(`<!DOCTYPE html>
<html><head><meta charset="utf-8"></head>
<body>
<div id="root"></div>
<script id="mosaic-fixtures" type="application/json">%s</script>
<script type="module">
%s
const previewRoot = document.getElementById("root");
try {
  const tag = %q;
  const elementType = customElements.get(tag);
  if (!elementType) throw new Error("The generated module did not register " + tag);
  const preview = document.createElement(tag);
  const fixtures = JSON.parse(document.getElementById("mosaic-fixtures").textContent);
  for (const name of elementType.observedAttributes || []) {
    if (/^on/i.test(name) || name.toLowerCase() === "style") continue;
    if (!Object.hasOwn(fixtures, name)) continue;
    const value = fixtures[name];
    preview.setAttribute(name, typeof value === "string" ? value : JSON.stringify(value));
  }
  previewRoot.replaceChildren(preview);
} catch (error) {
  previewRoot.textContent = error.message;
}
</script>
</body></html>`, fixtures, safeForScriptTag(compiled), tag)
}

// The standalone Babel compiler handles both the generated TSX and the legacy
// React import. The preview resolves the React package to its browser runtime.
func wrapReact(compiled string, fixtures []byte, componentName string) string {
	return fmt.Sprintf(`<!DOCTYPE html>
<html><head>
<meta charset="utf-8">
<script src="https://unpkg.com/react@18/umd/react.development.js"></script>
<script src="https://unpkg.com/react-dom@18/umd/react-dom.development.js"></script>
<script src="https://unpkg.com/@babel/standalone/babel.min.js"></script>
</head>
<body>
<div id="root"></div>
<script id="mosaic-fixtures" type="application/json">%s</script>
<script id="mosaic-source" type="text/plain">%s
const reservedProps = new Set(["__proto__", "prototype", "constructor", "ref", "key", "__self", "__source"]);
const fixtureProps = Object.fromEntries(Object.entries(
  JSON.parse(document.getElementById("mosaic-fixtures").textContent)
).map(([name, value]) => [
  name.replace(/-+([a-zA-Z0-9_])/g, (_, character) => character.toUpperCase())
      .replace(/^[A-Z]/, character => character.toLowerCase()),
  value
]).filter(([name]) => !reservedProps.has(name)));
const component = exports[%q];
const previewRoot = ReactDOM.createRoot(document.getElementById("root"));
previewRoot.render(React.createElement(component, { ...fixtureProps, dispatch: () => {} }));
</script>
<script>
const previewRoot = document.getElementById("root");
try {
  if (!window.Babel || !window.React || !window.ReactDOM) {
    throw new Error("Could not load the React preview runtime.");
  }
  const source = document.getElementById("mosaic-source").textContent;
  const transformed = Babel.transform(source, {
    filename: "preview.tsx",
    presets: ["typescript", ["react", { runtime: "classic" }]],
    plugins: ["transform-modules-commonjs"]
  }).code;
  const module = document.createElement("script");
  module.type = "module";
  module.textContent = [
    "try {",
    "const exports = {};",
    "const require = name => {",
    "  if (name === 'react') return window.React;",
    "  throw new Error('Module unavailable in this preview: ' + name);",
    "};",
    transformed,
    "} catch (error) { document.getElementById('root').textContent = error.message; }"
  ].join("\n");
  previewRoot.after(module);
} catch (error) {
  previewRoot.textContent = error.message;
}
</script>
</body></html>`, fixtures, safeForScriptTag(compiled), componentName)
}

// errorPage returns a styled HTML error page for display inside the preview
// iframe.  Showing errors in-frame keeps the dev workflow smooth — no need to
// open browser DevTools to see what went wrong.
func errorPage(errMsg string, backend string, componentID string, storyName string) string {
	return fmt.Sprintf(`<!DOCTYPE html>
<html><head><meta charset="utf-8">
<style>
body{margin:16px;font-family:monospace;background:#1a1a1a;color:#f8f8f2}
.error-box{background:#2d1a1a;border:1px solid #ff5555;border-radius:6px;padding:16px}
h2{color:#ff5555;margin:0 0 12px}
pre{margin:0;white-space:pre-wrap;word-break:break-word;font-size:13px}
.meta{font-size:11px;color:#888;margin-bottom:12px}
</style>
</head>
<body>
<div class="error-box">
<h2>Compilation Error</h2>
<div class="meta">backend: %s &nbsp;|&nbsp; component: %s &nbsp;|&nbsp; story: %s</div>
<pre>%s</pre>
</div>
</body></html>`,
		html.EscapeString(backend),
		html.EscapeString(componentID),
		html.EscapeString(storyName),
		html.EscapeString(errMsg),
	)
}

// componentNameFromID derives a PascalCase component name from an ID like
// "src/ProfileCard" → "ProfileCard".  If the ID contains slashes we take the
// last segment (the filename without extension).
func componentNameFromID(id string) string {
	parts := strings.Split(id, "/")
	return parts[len(parts)-1]
}

// toKebabCase converts a PascalCase or camelCase name to kebab-case.
//
// Examples:
//
//	"ProfileCard"  → "profile-card"
//	"TaskBoard"    → "task-board"
//	"HTMLButton"   → "h-t-m-l-button"   (simplistic but handles most cases)
func toKebabCase(name string) string {
	var b strings.Builder
	for i, r := range name {
		if i > 0 && r >= 'A' && r <= 'Z' {
			b.WriteByte('-')
		}
		if r >= 'A' && r <= 'Z' {
			b.WriteByte(byte(r + 32)) // to lower
		} else {
			b.WriteRune(r)
		}
	}
	return b.String()
}
