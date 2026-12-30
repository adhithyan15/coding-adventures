package main

import (
	"context"
	"errors"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
)

func TestCheckDiscoveredStoriesRejectsMissingAndInvalidFiles(t *testing.T) {
	components := []Component{
		{ID: "Missing", Stories: []Story{{Name: "Default", Fixtures: map[string]interface{}{}}}},
		{
			ID:           "Broken",
			StoriesPath:  "Broken.stories.json",
			Stories:      []Story{{Name: "Default", Fixtures: map[string]interface{}{}}},
			StoriesError: "invalid character",
		},
	}
	called := false
	_, err := checkDiscoveredStories(
		context.Background(),
		components,
		[]string{"html"},
		1,
		nil,
		func(context.Context, Component, string, *Story) error {
			called = true
			return nil
		},
	)
	if err == nil {
		t.Fatal("expected catalogue error")
	}
	for _, want := range []string{"Broken: invalid character", "Missing: missing explicit .stories.json file"} {
		if !strings.Contains(err.Error(), want) {
			t.Errorf("error %q missing %q", err, want)
		}
	}
	if called {
		t.Fatal("compiler must not run when the catalogue itself is invalid")
	}
}

func TestCheckDiscoveredStoriesCompilesEveryStoryAndBackend(t *testing.T) {
	components := []Component{
		{
			ID:          "Button",
			StoriesPath: "Button.stories.json",
			Stories: []Story{
				{Name: "Primary", Fixtures: map[string]interface{}{"variant": "primary"}},
				{Name: "Danger", Fixtures: map[string]interface{}{"variant": "danger"}},
			},
		},
		{
			ID:          "Card",
			StoriesPath: "Card.stories.json",
			Stories:     []Story{{Name: "Default", Fixtures: map[string]interface{}{}}},
		},
	}
	backends := []string{"html", "react", "webcomponent"}
	var lock sync.Mutex
	seen := map[string]bool{}
	summary, err := checkDiscoveredStories(
		context.Background(),
		components,
		backends,
		3,
		nil,
		func(_ context.Context, component Component, backend string, story *Story) error {
			lock.Lock()
			seen[component.ID+"/"+story.Name+"/"+backend] = true
			lock.Unlock()
			return nil
		},
	)
	if err != nil {
		t.Fatalf("check: %v", err)
	}
	if summary.Components != 2 || summary.Stories != 3 || summary.Compilations != 9 {
		t.Fatalf("unexpected summary: %+v", summary)
	}
	if len(seen) != summary.Compilations {
		t.Fatalf("compiled %d unique tasks, want %d: %v", len(seen), summary.Compilations, seen)
	}
}

func TestCheckDiscoveredStoriesChecksEachAuthoredTheme(t *testing.T) {
	for _, tc := range []struct {
		name       string
		light      bool
		dark       bool
		wantStyles []string
	}{
		{name: "both", light: true, dark: true, wantStyles: []string{"Button.light.msl", "Button.dark.msl"}},
		{name: "dark only", dark: true, wantStyles: []string{"Button.dark.msl"}},
		{name: "light only", light: true, wantStyles: []string{"Button.light.msl"}},
		{name: "unstyled", wantStyles: []string{""}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			writeThreeFileComponent(t, dir, "Button", "")
			mustWrite(t, filepath.Join(dir, "Button.stories.json"), `{"stories":[{"name":"Enabled"}]}`)
			if tc.light {
				mustWrite(t, filepath.Join(dir, "Button.light.msl"), "style Button {}")
			}
			if tc.dark {
				mustWrite(t, filepath.Join(dir, "Button.dark.msl"), "broken dark stylesheet")
			}
			components, err := discoverComponents(dir)
			if err != nil {
				t.Fatal(err)
			}
			var seen []string
			summary, err := checkDiscoveredStories(context.Background(), components, []string{"html"}, 1, nil,
				func(_ context.Context, c Component, _ string, _ *Story) error {
					style := c.StylePath
					if style != "" {
						style = filepath.Base(style)
					}
					seen = append(seen, style)
					if style == "Button.dark.msl" {
						return errors.New("broken stylesheet")
					}
					return nil
				})
			if tc.dark {
				const want = "Button story \"Enabled\" on html (dark theme): broken stylesheet"
				if err == nil || !strings.Contains(err.Error(), want) {
					t.Errorf("expected dark-theme compiler failure, got %v", err)
				}
			} else if err != nil {
				t.Errorf("unexpected compiler failure: %v", err)
			}
			if !slices.Equal(seen, tc.wantStyles) {
				t.Errorf("styles compiled = %q, want %q", seen, tc.wantStyles)
			}
			if summary.Stories != 1 || summary.Compilations != len(tc.wantStyles) {
				t.Errorf("unexpected summary: %+v", summary)
			}
		})
	}
}

func TestCheckDiscoveredStoriesReportsCompileFailuresDeterministically(t *testing.T) {
	components := []Component{{
		ID:          "Button",
		StoriesPath: "Button.stories.json",
		Stories:     []Story{{Name: "Default", Fixtures: map[string]interface{}{}}},
	}}
	_, err := checkDiscoveredStories(
		context.Background(),
		components,
		[]string{"html", "react"},
		2,
		nil,
		func(_ context.Context, _ Component, backend string, _ *Story) error {
			return errors.New("broken " + backend)
		},
	)
	if err == nil {
		t.Fatal("expected compilation error")
	}
	want := "Button story \"Default\" on html: broken html\nButton story \"Default\" on react: broken react"
	if !strings.Contains(err.Error(), want) {
		t.Fatalf("errors must follow task order, got %q", err)
	}
}

func TestCheckDiscoveredStoriesRejectsInvalidWorkerCount(t *testing.T) {
	_, err := checkDiscoveredStories(context.Background(), []Component{{ID: "Button"}}, []string{"html"}, 0, nil, nil)
	if err == nil || !strings.Contains(err.Error(), "workers must be at least 1") {
		t.Fatalf("expected worker-count error, got %v", err)
	}
}

func TestStoryCheckBackendsCoversEveryPreviewEmitter(t *testing.T) {
	want := []string{"html", "webcomponent", "react", "paint"}
	if strings.Join(storyCheckBackends, ",") != strings.Join(want, ",") {
		t.Fatalf("story check backends = %v, want %v", storyCheckBackends, want)
	}
}

func TestHasPNGSignature(t *testing.T) {
	png := []byte{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n', 0, 0, 0, 0}
	if !hasPNGSignature(png) {
		t.Fatal("valid PNG signature was rejected")
	}
	if hasPNGSignature([]byte("not a png")) {
		t.Fatal("non-PNG bytes were accepted")
	}
	if hasPNGSignature(png[:7]) {
		t.Fatal("truncated PNG signature was accepted")
	}
}

func TestCheckDiscoveredStoriesAcceptsOnlyMatchingRecordedDegradation(t *testing.T) {
	component := Component{ID: "Surface", StoriesPath: "Surface.stories.json", Stories: []Story{{Name: "Default", Fixtures: map[string]interface{}{}}}}
	recorded := []recordedDegradation{{
		Component: "Surface", Story: "Default", Backend: "html", ErrorContains: "$mosaic-child-slot", Issue: 14685,
	}}
	summary, err := checkDiscoveredStories(context.Background(), []Component{component}, []string{"html"}, 1, recorded,
		func(context.Context, Component, string, *Story) error {
			return errors.New("unsupported $mosaic-child-slot")
		})
	if err != nil {
		t.Fatalf("matching recorded degradation: %v", err)
	}
	if summary.RecordedDegradations != 1 {
		t.Fatalf("recorded degradations = %d, want 1", summary.RecordedDegradations)
	}
}

func TestCheckDiscoveredStoriesRejectsStaleRecordedDegradation(t *testing.T) {
	component := Component{ID: "Surface", StoriesPath: "Surface.stories.json", Stories: []Story{{Name: "Default", Fixtures: map[string]interface{}{}}}}
	recorded := []recordedDegradation{{
		Component: "Surface", Story: "Default", Backend: "html", ErrorContains: "$mosaic-child-slot", Issue: 14685,
	}}
	_, err := checkDiscoveredStories(context.Background(), []Component{component}, []string{"html"}, 1, recorded,
		func(context.Context, Component, string, *Story) error { return nil })
	if err == nil || !strings.Contains(err.Error(), "recorded degradation no longer matched") {
		t.Fatalf("expected stale degradation error, got %v", err)
	}
}
