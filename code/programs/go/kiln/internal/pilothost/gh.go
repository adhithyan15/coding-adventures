package pilothost

// [Fetcher] over the `gh` program (KILN22 section 11, slice 5b).
//
// Why a program and not Go's HTTP client: the kiln binary is also the
// sandbox's helper, and linking `net` would make it depend on the C library.
// `gh` is on the runner image, speaks to api.github.com unless told
// otherwise, and does not pass the token on when a download redirects to
// another host.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.

import (
	"bytes"
	"context"
	"errors"
	"io"
	"os/exec"
	"strings"
)

// ghPasses are the only variables of the job that `gh` sees.  Its own
// settings (GH_HOST above all) are not among them.
var ghPasses = []string{"PATH", "HOME", "HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE"}

// Gh runs `gh api`.
type Gh struct {
	program, token string
	getenv         func(string) string
	// start runs a program to its end.  A test replaces it.
	start func(ctx context.Context, program string, args, env []string, stdout, stderr io.Writer) error
}

// NewGh takes the program's name, the token it authenticates with and the
// environment it may pass on.
func NewGh(program, token string, getenv func(string) string) *Gh {
	return &Gh{program: program, token: token, getenv: getenv, start: startProgram}
}

func startProgram(ctx context.Context, program string, args, env []string, stdout, stderr io.Writer) error {
	cmd := exec.CommandContext(ctx, program, args...)
	cmd.Env, cmd.Stdout, cmd.Stderr = env, stdout, stderr
	return cmd.Run()
}

// capped keeps the first limit+1 bytes, enough to know there were too many,
// and drops the rest so that a huge answer is never held.
type capped struct {
	b     bytes.Buffer
	limit int64
}

func (c *capped) Write(p []byte) (int, error) {
	if room := c.limit + 1 - int64(c.b.Len()); room > 0 {
		c.b.Write(p[:min(int64(len(p)), room)])
	}
	return len(p), nil
}

// Get is one GET request.  Every path is built from a checked repository
// name, numbers and fixed text, and begins "repos/", so it cannot be read as
// an option.
func (g *Gh) Get(ctx context.Context, path string, limit int64) ([]byte, error) {
	env := []string{"GH_TOKEN=" + g.token, "GH_PROMPT_DISABLED=1", "GH_NO_UPDATE_NOTIFIER=1", "NO_COLOR=1"}
	for _, name := range ghPasses {
		if v := g.getenv(name); v != "" {
			env = append(env, name+"="+v)
		}
	}
	out, problem := &capped{limit: limit}, &capped{limit: 200}
	if err := g.start(ctx, g.program, []string{"api", "--method", "GET", path}, env, out, problem); err != nil {
		// Only gh's own one-line verdict ("gh: Not Found (HTTP 404)") is
		// repeated: a transport error would hold a signed download address.
		said, _, _ := strings.Cut(problem.b.String(), "\n")
		if !strings.HasPrefix(said, "gh: ") {
			said = err.Error()
		}
		return nil, errors.New("the request for " + path + " failed: " + said)
	}
	if int64(out.b.Len()) > limit {
		return nil, errors.New("the answer for " + path + " is too large")
	}
	return out.b.Bytes(), nil
}
