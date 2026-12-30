package main

import (
	"context"
	"image/png"
	"net/http"
	"net/http/httptest"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestButtonThemeCheckAndPreviewUseTheCompiler(t *testing.T) {
	dir := t.TempDir()
	compiler := filepath.Join(dir, "mosaic-compile")
	if runtime.GOOS == "windows" {
		compiler += ".exe"
	}
	if out, err := exec.Command("go", "build", "-o", compiler, "./testdata/themecompiler").CombinedOutput(); err != nil {
		t.Fatalf("build compiler fixture: %v\n%s", err, out)
	}

	writeThreeFileComponent(t, dir, "Button", ".light.msl")
	dark := filepath.Join(dir, "Button.dark.msl")
	mustWrite(t, dark, "style Button {}")
	mustWrite(t, filepath.Join(dir, "Button.stories.json"), `{"stories":[{"name":"Enabled"}]}`)
	server := newServer(dir, compiler)

	summary, err := server.checkStories(context.Background(), 2, "")
	if err != nil {
		t.Fatal(err)
	}
	if want := 2 * len(storyCheckBackends); summary.Compilations != want {
		t.Fatalf("compiled %d times, want %d", summary.Compilations, want)
	}

	mustWrite(t, dark, "broken stylesheet")
	_, err = server.checkStories(context.Background(), 2, "")
	if err == nil || !strings.Contains(err.Error(), "html (dark theme): mosaic-compile failed: broken stylesheet") {
		t.Fatalf("expected a dark-only compiler error, got %v", err)
	}
	if strings.Contains(err.Error(), "(light theme)") {
		t.Fatalf("the light story should still compile: %v", err)
	}

	for _, backend := range storyCheckBackends {
		t.Run(backend, func(t *testing.T) {
			response := httptest.NewRecorder()
			request := httptest.NewRequest(http.MethodGet, "/preview/"+backend+"/Button/Enabled", nil)
			server.handlePreview(response, request)
			if response.Code != http.StatusOK {
				t.Fatalf("preview status %d: %s", response.Code, response.Body.String())
			}
			if backend == "paint" {
				if _, err := png.Decode(response.Body); err != nil {
					t.Fatalf("preview is not a PNG: %v", err)
				}
			} else if !strings.Contains(response.Body.String(), "Button.light.msl") {
				t.Fatalf("preview did not use the light stylesheet: %s", response.Body.String())
			}
		})
	}
}
