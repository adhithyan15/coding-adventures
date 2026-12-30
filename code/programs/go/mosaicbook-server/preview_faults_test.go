package main

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestPreviewCompilerFaultsLeaveTheNextStoryUsable(t *testing.T) {
	tests := []struct {
		name    string
		backend string
		budget  time.Duration
		fault   func(*testing.T, context.Context, context.CancelFunc) ([]byte, error)
		want    string
	}{
		{
			name:    "deadline",
			backend: "html",
			budget:  50 * time.Millisecond,
			fault: func(t *testing.T, ctx context.Context, _ context.CancelFunc) ([]byte, error) {
				select {
				case <-ctx.Done():
					return nil, ctx.Err()
				case <-time.After(2 * time.Second):
					return nil, errors.New("compiler never received the preview deadline")
				}
			},
			want: "Preview compilation timed out",
		},
		{
			name:    "request canceled",
			backend: "html",
			budget:  time.Second,
			fault: func(t *testing.T, ctx context.Context, cancel context.CancelFunc) ([]byte, error) {
				cancel()
				if !errors.Is(ctx.Err(), context.Canceled) {
					t.Fatalf("compiler context error = %v, want context.Canceled", ctx.Err())
				}
				// A late success is discarded after the caller cancels.
				return []byte("<button>Stale</button>"), nil
			},
			want: "Preview compilation canceled",
		},
		{
			name:    "failed paint compile",
			backend: "paint",
			budget:  time.Second,
			fault: func(_ *testing.T, _ context.Context, _ context.CancelFunc) ([]byte, error) {
				return nil, errors.New("compiler reported <missing style>")
			},
			want: "compiler reported &lt;missing style&gt;",
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			srv := &Server{components: []Component{{
				ID: "Button",
				Stories: []Story{
					{Name: "Fault"},
					{Name: "Ready", Fixtures: map[string]interface{}{"label": "Ready"}},
				},
			}}}
			faultContext, cancel := context.WithCancel(context.Background())
			defer cancel()

			output := "<button>Ready</button>"
			if tc.backend == "paint" {
				output = "\x89PNG\r\n\x1a\n"
			}
			compile := func(ctx context.Context, component Component, backend string, story *Story) ([]byte, error) {
				if component.ID != "Button" || backend != tc.backend || story == nil {
					t.Fatalf("unexpected compiler request: component=%s backend=%s story=%+v", component.ID, backend, story)
				}
				if story.Name == "Fault" {
					return tc.fault(t, ctx, cancel)
				}
				if story.Name != "Ready" || story.Fixtures["label"] != "Ready" || ctx.Err() != nil {
					t.Fatalf("unexpected recovery request: story=%+v context error=%v", story, ctx.Err())
				}
				return []byte(output), nil
			}
			serve := func(ctx context.Context, story string) *httptest.ResponseRecorder {
				rec := httptest.NewRecorder()
				req := httptest.NewRequest(http.MethodGet, "/preview/"+tc.backend+"/Button/"+story, nil)
				srv.handlePreview(rec, req.WithContext(ctx), compile, tc.budget)
				return rec
			}

			failed := serve(faultContext, "Fault")
			if failed.Code != http.StatusOK || !strings.HasPrefix(failed.Header().Get("Content-Type"), "text/html") ||
				!strings.Contains(failed.Body.String(), tc.want) || strings.Contains(failed.Body.String(), "<button>Stale</button>") {
				t.Fatalf("wrong fault response: status=%d headers=%v body=%q", failed.Code, failed.Header(), failed.Body.String())
			}
			if tc.backend == "html" && failed.Header().Get("Content-Security-Policy") != "script-src 'none'" {
				t.Fatal("HTML preview lost its content security policy on failure")
			}

			recovered := serve(context.Background(), "Ready")
			if recovered.Code != http.StatusOK || !strings.Contains(recovered.Body.String(), output) {
				t.Fatalf("next story did not render: status=%d body=%q", recovered.Code, recovered.Body.String())
			}
			if tc.backend == "paint" && recovered.Header().Get("Content-Type") != "image/png" {
				t.Fatalf("recovered paint Content-Type = %q, want image/png", recovered.Header().Get("Content-Type"))
			}
		})
	}
}

func TestCompileToBytesReturnsBeforeStartingCompilerForCanceledRequest(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()

	srv := &Server{compilerPath: "/compiler-that-must-not-run"}
	_, err := srv.compileToBytes(ctx, Component{}, "html", nil)
	if !errors.Is(err, context.Canceled) {
		t.Fatalf("compileToBytes error = %v, want context.Canceled", err)
	}
}
