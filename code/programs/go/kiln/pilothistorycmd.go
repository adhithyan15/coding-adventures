// `kiln pilot history` (KILN22 section 11, slice 5b): the job
// `kiln-pilot-history`.  Built from the base commit, it finds the packages a
// change moves to retired and asks the runs of main whether each has earned
// it.  It runs no code of the change, and with nothing moving it asks the CI
// service nothing and needs no token.
//
// The job looks for this file in base to know whether base has the check, and
// `kiln pilot validate` refuses a change that removes it.
//
// hand-written mirror of the planned VER38 Warrant host contracts; to be
// replaced by generated interfaces.
package main

import (
	"context"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilothost"
)

const (
	historyToken = "KILN_HISTORY_TOKEN"
	// historyDeadline bounds the whole check, under the job's own limit.
	historyDeadline = 40 * time.Minute
)

// githubHistory assembles the real record.  The HTTP client follows only
// HTTPS, and Go's client does not send the token on to another host, which is
// where a report's download redirects.
func githubHistory(repository, token string) (pilotgate.History, error) {
	client := &http.Client{
		Timeout: time.Minute,
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if req.URL.Scheme != "https" || len(via) > 3 {
				return errors.New("a redirect that is not followed")
			}
			return nil
		},
	}
	return pilothost.NewGitHubHistory(client, repository, token)
}

// historyOnly exits 0 only when nothing is retiring or every package that is
// has been proven.
func historyOnly(a gateArgs, config pilotgate.Config, host gateHost, out console) int {
	var lines []string
	say := func(line string) {
		lines = append(lines, line)
		_ = out.Info(line)
	}
	failed := func(line string) {
		lines = append(lines, line)
		_ = out.Problem(line)
	}
	code := 0
	finish := func() int {
		if a.summary != "" {
			// The summary is rendered as the gate's is: inside a fence.
			text := "## kiln-pilot-history\n\n```text\n" + strings.ReplaceAll(strings.Join(lines, "\n"), "`", "'") + "\n```\n"
			if err := writeSummary(a.summary, text); err != nil {
				_ = out.Problem(err.Error())
				return 1
			}
		}
		return code
	}
	if failures := config.Judge.Check(config.Base); len(failures) > 0 || config.Judge.Bootstrap {
		code = 1
		failed("FAIL judge-not-from-base: this program was not built from the base commit")
		return finish()
	}
	ctx, cancel := context.WithTimeout(context.Background(), historyDeadline)
	defer cancel()
	config.Retirement = func(pkg string) error {
		token := host.getenv(historyToken)
		if token == "" {
			return errors.New("there is no " + historyToken + " to read the history with")
		}
		history, err := host.history(a.repository, token)
		if err != nil {
			return err
		}
		evidence, err := pilotgate.Prove(ctx, history, pkg, config.Judge.Head, host.now().Unix())
		for _, e := range evidence {
			say(pkg + " " + e.String())
		}
		return err
	}
	moving, v, err := pilotgate.Retirements(config.Input)
	if err != nil {
		code = 1
		failed("FAIL history-error: " + err.Error())
		return finish()
	}
	for _, f := range v.Failures {
		code = 1
		failed("FAIL " + f.Code + ": " + f.Detail)
	}
	switch {
	case code != 0:
		failed("kiln-pilot-history FAILED")
	case len(moving) == 0:
		say("no package moves to retired; there is nothing to prove")
	default:
		say("proven: " + strings.Join(moving, ", ") + " may move to retired")
	}
	return finish()
}
