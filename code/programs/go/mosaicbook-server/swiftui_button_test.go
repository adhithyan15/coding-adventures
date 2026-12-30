package main

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
)

func TestSwiftUIButtonPreviewRoute(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	s.components = []Component{
		{ID: swiftUIButtonID, Stories: []Story{
			{Name: "Primary", Fixtures: map[string]interface{}{"label": "Primary"}},
			{Name: "Disabled", Fixtures: map[string]interface{}{"label": "Disabled", "disabled": true}},
		}},
		{ID: "Button", Stories: []Story{{Name: "Primary"}}},
	}
	request := func(path string) *httptest.ResponseRecorder {
		recorder := httptest.NewRecorder()
		s.mux.ServeHTTP(recorder, httptest.NewRequest(http.MethodGet, path, nil))
		return recorder
	}
	disabledURL := "/preview/swiftui/" + swiftUIButtonID + "/Disabled"
	if res := request(disabledURL); res.Code != http.StatusNotFound {
		t.Fatalf("unconfigured preview returned %d", res.Code)
	}

	s.swiftUIButtonPreview = func(_ context.Context, story *Story) ([]byte, error) {
		if story.Name != "Disabled" || story.Fixtures["disabled"] != true {
			t.Fatalf("incorrect story passed to worker: %+v", story)
		}
		return []byte("snapshot"), nil
	}
	if res := request(disabledURL); res.Code != http.StatusOK ||
		res.Header().Get("Content-Type") != "image/png" || res.Body.String() != "snapshot" {
		t.Fatalf("preview returned %d %v %q", res.Code, res.Header(), res.Body)
	}
	if res := request("/preview/swiftui/Button/Primary"); res.Code != http.StatusNotFound {
		t.Fatalf("unrelated component returned %d", res.Code)
	}

	res := request("/api/backends")
	var metadata struct {
		Backends []struct {
			ID                 string
			Rendered           bool
			Analysis           bool
			RenderedComponents []string
		}
	}
	if err := json.NewDecoder(res.Body).Decode(&metadata); err != nil {
		t.Fatal(err)
	}
	for _, backend := range metadata.Backends {
		if backend.ID == "swiftui" {
			if !backend.Rendered || !backend.Analysis || len(backend.RenderedComponents) != 1 ||
				backend.RenderedComponents[0] != swiftUIButtonID {
				t.Fatalf("unexpected SwiftUI capabilities: %+v", backend)
			}
			return
		}
	}
	t.Fatal("SwiftUI capabilities missing")
}

func TestSwiftUIButtonWorkerLimits(t *testing.T) {
	story := &Story{Fixtures: map[string]interface{}{
		"label":    "< 2",
		"disabled": true,
		"command":  "ignored",
	}}
	fixtures, err := swiftUIButtonFixtures(story)
	if err != nil || string(fixtures) != `{"disabled":true,"label":"\u003c 2"}` {
		t.Fatalf("wrong fixture payload: %s (%v)", fixtures, err)
	}
	story.Fixtures["label"] = strings.Repeat("x", swiftUIInputLimit)
	if _, err := swiftUIButtonFixtures(story); err == nil {
		t.Fatal("accepted oversized fixtures")
	}
	var output swiftUIWorkerOutput
	if _, err := output.Write(make([]byte, swiftUIOutputLimit)); err != nil {
		t.Fatal(err)
	}
	if _, err := output.Write([]byte{1}); err == nil || output.buffer.Len() != swiftUIOutputLimit {
		t.Fatal("accepted oversized worker output")
	}
	if _, err := swiftUIButtonPNG([]byte("invalid PNG")); err == nil {
		t.Fatal("accepted invalid worker output")
	}
}

func TestNativeSwiftUIButtonPreview(t *testing.T) {
	path := os.Getenv("MOSAICBOOK_TEST_SWIFTUI_BUTTON_PREVIEW")
	if path == "" {
		t.Skip("set MOSAICBOOK_TEST_SWIFTUI_BUTTON_PREVIEW to a built macOS worker")
	}
	preview, err := newSwiftUIButtonPreview(path)
	if err != nil {
		t.Fatal(err)
	}
	render := func(label string, disabled bool) []byte {
		t.Helper()
		image, err := preview(context.Background(), &Story{Fixtures: map[string]interface{}{
			"label": label, "variant": "primary", "size": "md", "disabled": disabled,
		}})
		if err != nil {
			t.Fatal(err)
		}
		return image
	}
	primary := render("Primary", false)
	if bytes.Equal(primary, render("Changed", false)) {
		t.Error("the fixture label did not change the snapshot")
	}
	if bytes.Equal(primary, render("Primary", true)) {
		t.Error("the disabled fixture did not change the snapshot")
	}
	if _, err := preview(context.Background(), &Story{Fixtures: map[string]interface{}{
		"variant": "unknown",
	}}); err == nil {
		t.Error("the worker accepted an invalid variant")
	}
}
