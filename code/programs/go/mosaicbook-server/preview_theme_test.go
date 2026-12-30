package main

import (
	"bufio"
	"context"
	"image/png"
	"net/http"
	"net/http/httptest"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"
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

func TestAddingDarkStylesheetReloadsMosaicBook(t *testing.T) {
	dir := t.TempDir()
	writeThreeFileComponent(t, dir, "Button", ".light.msl")
	server := newServer(dir, "")
	mtimes := make(map[string]time.Time)
	server.pollFiles(mtimes)

	httpServer := httptest.NewServer(server.mux)
	defer httpServer.Close()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, httpServer.URL+"/events", nil)
	if err != nil {
		t.Fatal(err)
	}
	response, err := httpServer.Client().Do(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.Header.Get("Content-Type") != "text/event-stream" {
		t.Fatalf("unexpected event stream status and type: %d %s", response.StatusCode, response.Header.Get("Content-Type"))
	}

	mustWrite(t, filepath.Join(dir, "Button.dark.msl"), "style Button {}")
	if !server.pollFiles(mtimes) {
		t.Fatal("adding a dark theme did not trigger a reload")
	}
	server.refreshAfterChange()

	events := bufio.NewScanner(response.Body)
	for events.Scan() {
		if events.Text() == `data: {"type":"reload","component_id":"all"}` {
			return
		}
	}
	t.Fatalf("missing MosaicBook reload event: %v", events.Err())
}
