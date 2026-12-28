// server_more_test.go — the shell, the catalogue API, live reload, the file
// watcher's snapshot and the fixture type rules.

package main

import (
	"bufio"
	"encoding/json"
	"math"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestTheShellIsServedOnlyAtTheRoot(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	w := get(t, s, "/")
	if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), "<title>MosaicBook</title>") {
		t.Fatalf("%d", w.Code)
	}
	direct := httptest.NewRecorder()
	s.handleRoot(direct, httptest.NewRequest(http.MethodGet, "/other", nil))
	if direct.Code != http.StatusNotFound {
		t.Fatalf("other path: %d", direct.Code)
	}
}

func TestAValueThatCannotBeEncodedWritesNoBody(t *testing.T) {
	w := httptest.NewRecorder()
	writeJSON(w, math.Inf(1))
	if w.Body.Len() != 0 {
		t.Fatalf("body %q", w.Body.String())
	}
}

func TestAConnectedBrowserIsToldToReload(t *testing.T) {
	s := newServer(t.TempDir(), "unused")
	server := httptest.NewServer(s.mux)
	defer server.Close()
	response, err := http.Get(server.URL + "/events")
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	lines := bufio.NewReader(response.Body)
	read := func() string {
		line, err := lines.ReadString('\n')
		if err != nil {
			t.Fatal(err)
		}
		return line
	}
	// The greeting is sent after the client is registered.
	if got := read(); !strings.HasPrefix(got, ": MosaicBook SSE connected") {
		t.Fatalf("greeting %q", got)
	}
	read()
	s.refreshAfterChange()
	if got, want := read(), `data: {"type":"reload","component_id":"all"}`+"\n"; got != want {
		t.Fatalf("got %q", got)
	}
}

func TestASlowBrowserDoesNotBlockTheOthers(t *testing.T) {
	slow := make(chan string) // never read
	ready := make(chan string, 1)
	s := &Server{sseClients: map[chan string]struct{}{slow: {}, ready: {}}}
	s.broadcast("x")
	if got := <-ready; got != "x" {
		t.Fatalf("got %q", got)
	}
}

// Discovery treats a root that is not there as holding nothing: it is not an
// error, so the API and a reload both show an empty catalogue.
func TestAMissingRootIsAnEmptyCatalogue(t *testing.T) {
	s := newServer(filepath.Join(t.TempDir(), "absent"), "unused")
	w := get(t, s, "/api/stories")
	var got struct{ Components []Component }
	if err := json.Unmarshal(w.Body.Bytes(), &got); err != nil || w.Code != http.StatusOK || len(got.Components) != 0 {
		t.Fatalf("%d %s %v", w.Code, w.Body.String(), err)
	}
	s.components = []Component{{ID: "Gone"}}
	s.refreshAfterChange()
	if s.findComponent("Gone") != nil {
		t.Fatal("the old catalogue was kept")
	}
}

func TestThePollSeesAdditionsEditsAndRemovals(t *testing.T) {
	root := t.TempDir()
	s := &Server{root: root}
	mtimes := map[string]time.Time{}
	poll := func(want bool, when string) {
		t.Helper()
		if got := s.pollFiles(mtimes); got != want {
			t.Fatalf("%s: changed=%v", when, got)
		}
	}
	poll(false, "empty")
	path := filepath.Join(root, "A.mil")
	write(t, path, "")
	write(t, filepath.Join(root, ".hidden", "B.mil"), "")
	write(t, filepath.Join(root, "notes.txt"), "")
	poll(true, "added")
	if len(mtimes) != 1 {
		t.Fatalf("watched %v", mtimes)
	}
	poll(false, "unchanged")
	later := time.Now().Add(time.Hour)
	if err := os.Chtimes(path, later, later); err != nil {
		t.Fatal(err)
	}
	poll(true, "edited")
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	poll(true, "removed")
}

func TestSlotTypesAndFixtureValues(t *testing.T) {
	for typ, values := range map[string]struct{ good, bad, message string }{
		`"text"`:               {`"a"`, `1`, "got number"},
		`"number"`:             {`1`, `"a"`, "got string"},
		`"bool"`:               {`true`, `null`, "got null"},
		`{"list":"number"}`:    {`[1,2]`, `[1,true]`, "label[1], got bool"},
		`{"list":"text"}`:      {`[]`, `{}`, "got object"},
		`{"oneOf":["a","b"]}`:  {`"b"`, `"c"`, "is not one of"},
		`{"oneOf":["x"]}`:      {`"x"`, `[]`, "got list"},
		`{"component":"Card"}`: {`{}`, `"a"`, "expected object"},
		`"node"`:               {`{}`, `1`, "expected object"},
	} {
		slot, err := parseFixtureSlotType(json.RawMessage(typ))
		if err != nil {
			t.Fatalf("%s: %v", typ, err)
		}
		var good, bad any
		if json.Unmarshal([]byte(values.good), &good) != nil || json.Unmarshal([]byte(values.bad), &bad) != nil {
			t.Fatalf("%s: bad test values", typ)
		}
		if err := validateFixtureValue(good, slot, "label"); err != nil {
			t.Errorf("%s refused %s: %v", typ, values.good, err)
		}
		if err := validateFixtureValue(bad, slot, "label"); err == nil || !strings.Contains(err.Error(), values.message) {
			t.Errorf("%s with %s: %v", typ, values.bad, err)
		}
	}
	for _, typ := range []string{
		`1`, `{}`, `{"oneOf":[]}`, `{"oneOf":1}`, `{"list":{}}`, `{"component":""}`, `{"component":1}`, `{"map":"text"}`,
	} {
		if _, err := parseFixtureSlotType(json.RawMessage(typ)); err == nil {
			t.Errorf("%s was accepted", typ)
		}
		description := componentDescription{}
		if err := json.Unmarshal([]byte(`{"slots":[{"name":"s","type":`+typ+`}]}`), &description); err != nil {
			t.Fatal(err)
		}
		if err := validateStoryFixtures(nil, description); err == nil {
			t.Errorf("%s passed story validation", typ)
		}
	}
	if err := validateFixtureValue("a", fixtureSlotType{kind: "mystery"}, "s"); err == nil {
		t.Error("an unknown kind was accepted")
	}
	if got := fixtureValueKind(int8(1)); got != "int8" {
		t.Errorf("kind %q", got)
	}
}
