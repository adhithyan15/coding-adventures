package main

// The products site's repository inputs (PF-021)
// =============================================
//
// The products site is a Forme pipeline whose render stage reads files that
// live outside code/sites/products:
//
//   - the Markdown its documentation pages render (code/specs/cli-builder*.md,
//     the FM00-FM09 and DOC00 specs, the lane and forme-* package READMEs and
//     the site READMEs);
//   - the statistics the prose pages print (code/sites/data/*.json);
//   - what the "Built with Forme" page reads from each site: forme.config.ts,
//     package.json and deploy.github-pages.json.
//
// Prefix matching maps a change to any of those to the package that owns it,
// never to the site, so without this row a spec edit would rebuild nothing and
// the deployed docs would go stale. The row selects the site (and, like every
// repository-input consumer, not its dependents).

import (
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/globmatch"
)

// productsDocsPaths are the exact files a products docs entry or prose page
// reads. They are the docs sources named in code/sites/products/data/*.product.
var productsDocsPaths = []string{
	"code/specs/cli-builder-spec.md",
	"code/specs/cli-builder-v1.1-spec.md",
	"code/specs/DOC00-docs-vision.md",
	"code/specs/FM00-forme-completion-roadmap.md",
	"code/specs/FM00-forme-vision.md",
	"code/specs/FM01-forme-kernel.md",
	"code/specs/FM02-forme-plugin-host.md",
	"code/specs/FM03-forme-orchestrator.md",
	"code/specs/FM04-forme-style-ir.md",
	"code/specs/FM05-forme-interactivity-ir.md",
	"code/specs/FM06-forme-aot-compiler.md",
	"code/specs/FM07-forme-cli-dev-server.md",
	"code/specs/FM08-forme-deploy-runner.md",
	"code/specs/FM09-forme-authoring-shell.md",
	"code/sites/blog/README.md",
	"code/sites/landing-page/README.md",
	"code/sites/data/portfolio-stats.json",
	"code/sites/data/ci-time-series.json",
}

// productsDocsGlobs declares the pattern inputs: the lane and forme-* package
// READMEs the docs pages quote, and each site's Forme config and package.json
// (the "Built with Forme" page reads their route templates and descriptions).
//
// What the CLI Builder usage page counts (every manifest that may depend on CLI
// Builder, every JSON file that may be a CLI spec) is deliberately NOT declared
// here: it is a repository-wide search, so declaring it would select the site
// for nearly every change. Those counts refresh on the next products deploy,
// like the lesson counts (see the site README, "Prose pages").
var productsDocsGlobs = []string{
	"code/packages/*/cli-builder/README.md",
	"code/packages/*/cli_builder/README.md",
	"code/packages/typescript/forme-*/README.md",
	"code/sites/*/forme.config.ts",
	"code/sites/*/package.json",
	"code/sites/*/deploy.github-pages.json",
}

// isProductsDocsInput reports whether a changed path is one the products
// site's docs pages read from outside its package root.
//
//	code/specs/FM03-forme-orchestrator.md                    → true
//	code/sites/blog/forme.config.ts                          → true
//	code/packages/typescript/forme-stage/README.md           → true
//	code/specs/FM10-something-new.md, code/programs/x/a.rs   → false
func isProductsDocsInput(changed string) bool {
	if strings.Contains(changed, "\\") {
		return false
	}
	for _, p := range productsDocsPaths {
		if changed == p {
			return true
		}
	}
	for _, g := range productsDocsGlobs {
		if globmatch.MatchPath(g, changed) {
			return true
		}
	}
	return false
}
