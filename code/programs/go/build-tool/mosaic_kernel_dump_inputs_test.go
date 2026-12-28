package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// A hand edit of a committed kernel dump changes only MosaicBook's directory,
// so it must still schedule the Rust drift test that would catch it.
func TestKernelDumpChangeSelectsTheDumpTool(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/mosaic-kit-dump", Language: "rust"}}
	want := map[string]bool{"rust/mosaic-kit-dump": true}
	for _, changed := range []string{
		"code/programs/go/mosaicbook-server/kernel/HostButton.kdump",
		"code/programs/go/mosaicbook-server/kernel/roster.kroster",
	} {
		got, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s selected %v, err %v; want %v", changed, got, err, want)
		}
	}
	for _, lookalike := range []string{
		"code/programs/go/mosaicbook-server/kernel.go",
		"code/programs/go/mosaicbook-server/main.go",
		"nested/code/programs/go/mosaicbook-server/kernel/roster.kroster",
	} {
		got, err := repositoryInputConsumersForChange([]string{lookalike}, packages, "all")
		if err != nil || len(got) != 0 {
			t.Errorf("%s selected %v, err %v; want nothing", lookalike, got, err)
		}
	}
}
