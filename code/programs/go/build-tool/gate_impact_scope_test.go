package main

import (
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/cigates"
)

// This small dependency graph makes the scheduling/selection distinction
// visible without using either production helper as its own expected oracle.
// The full-tree plans separately check the real resolved package graph.
func TestOSAndFormeGatesUseImpactWithoutLosingRealDependencies(t *testing.T) {
	graph := directedgraph.New()
	const (
		core          = "typescript/forme-sandbox-core"
		linux         = "typescript/forme-sandbox-linux"
		windows       = "typescript/forme-sandbox-windows"
		cli           = "typescript/forme-cli"
		products      = "typescript/products-site"
		nativeWindows = "rust/chief-of-staff-windows-sandbox"
	)
	for _, node := range []string{core, linux, windows, cli, products, nativeWindows} {
		graph.AddNode(node)
	}
	for _, edge := range [][2]string{{core, linux}, {core, windows}, {linux, cli}, {windows, cli}, {cli, products}} {
		graph.AddEdge(edge[0], edge[1])
	}
	registry, err := cigates.Load(filepath.Join("..", "..", "..", "specs", "data", "ci-gates.json"), readBounded)
	if err != nil {
		t.Fatal(err)
	}
	assertGates := func(label string, affected, impact map[string]bool, files []string, linuxWant, windowsWant, formeWant bool) {
		t.Helper()
		got, err := cigates.EvaluateWithImpact(registry, affected, impact, files, false)
		if err != nil {
			t.Fatalf("%s: EvaluateWithImpact: %v", label, err)
		}
		if got["build-linux-os-suites"] != linuxWant || got["build-windows-os-suites"] != windowsWant || got["forme-release-platform"] != formeWant {
			t.Errorf("%s: Linux=%t Windows=%t Forme=%t, want %t %t %t", label,
				got["build-linux-os-suites"], got["build-windows-os-suites"], got["forme-release-platform"], linuxWant, windowsWant, formeWant)
		}
	}

	// A docs-only repository input directly selects products-site. Its
	// prerequisites are still built, but are not themselves source impact.
	docsChanged := map[string]bool{}
	docsConsumer := map[string]bool{products: true}
	docsImpact := packageImpactForPlatform(graph, nil, docsChanged, docsConsumer, nil)
	docsAffected := withRepositoryInputConsumers(graph, map[string]bool{}, docsConsumer)
	for _, name := range []string{core, linux, windows, cli, products} {
		if !docsAffected[name] {
			t.Errorf("docs-only BUILD closure omitted prerequisite %s", name)
		}
	}
	if len(docsImpact) != 1 || !docsImpact[products] {
		t.Fatalf("docs impact=%v, want only direct products-site consumer", docsImpact)
	}
	assertGates("docs-only", docsAffected, docsImpact, []string{"code/specs/VER-BACKLOG.md"}, false, false, false)

	coreChanged := map[string]bool{core: true}
	coreImpact := packageImpactForPlatform(graph, nil, coreChanged, nil, nil)
	for _, name := range []string{core, linux, windows, cli} {
		if !coreImpact[name] {
			t.Errorf("real Forme dependency change omitted %s from impact", name)
		}
	}
	assertGates("common Forme dependency", affectedForGraph(graph, coreChanged, nil, false), coreImpact,
		[]string{"code/packages/typescript/forme-sandbox-core/src/core.ts"}, true, true, true)
	for _, direct := range []struct {
		name           string
		linux, windows bool
	}{
		{linux, true, false},
		{windows, false, true},
	} {
		changed := map[string]bool{direct.name: true}
		assertGates("direct sandbox "+direct.name, affectedForGraph(graph, changed, nil, false),
			packageImpactForPlatform(graph, nil, changed, nil, nil),
			[]string{"code/packages/typescript/" + direct.name[len("typescript/"):] + "/src/index.ts"},
			direct.linux, direct.windows, true)
	}

	nativeChanged := map[string]bool{nativeWindows: true}
	assertGates("non-Forme native Windows", affectedForGraph(graph, nativeChanged, nil, false),
		packageImpactForPlatform(graph, nil, nativeChanged, nil, nil),
		[]string{"code/packages/rust/chief-of-staff-windows-sandbox/src/lib.rs"}, false, true, false)
	assertGates("direct FM02 path", map[string]bool{}, map[string]bool{},
		[]string{"code/specs/FM02-forme-plugin-host.md"}, true, true, true)
}
