package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// The landing page reads code/sites/data/portfolio-stats.json from outside its
// package root, so a change to that file alone must schedule the page (and no
// dependents), and an unrelated sibling file must not.
func TestLandingPortfolioStatsSelectsLandingPage(t *testing.T) {
	packages := []discovery.Package{
		{Name: "unknown/landing-page", Language: "unknown"},
		{Name: "unknown/blog", Language: "unknown"},
	}
	got, err := repositoryInputConsumersForChange(
		[]string{"code/sites/data/portfolio-stats.json"}, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"unknown/landing-page": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	got, err = repositoryInputConsumersForChange(
		[]string{"code/sites/data/ci-time-series.json"}, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 0 {
		t.Fatalf("ci-time-series.json must not select the landing page, got %v", got)
	}
	for _, p := range landingPortfolioStatsPaths {
		if !isLandingPortfolioStats(p) {
			t.Errorf("declared path %q is not matched by its predicate", p)
		}
	}
}
