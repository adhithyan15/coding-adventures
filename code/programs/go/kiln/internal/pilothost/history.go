package pilothost

// The record of earlier CI runs, read from GitHub's REST API (KILN22 section
// 11, slice 5b).  It is the adapter behind [pilotgate.History]; the decision
// about what the answers mean is there.
//
// Four kinds of request, all GET:
//
//	.../actions/workflows/ci.yml/runs?branch=main&event=E   the runs
//	.../actions/runs/ID/jobs?filter=all                     their jobs
//	.../actions/runs/ID/artifacts?name=N                    the reports kept
//	.../actions/artifacts/ID/zip                            one report
//
// The answers are data from a service, so each is size-limited, and anything
// unexpected is an error, which the caller takes as "not proven".

import (
	"archive/zip"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilotgate"
)

const (
	githubAPI    = "https://api.github.com"
	ciRunsPath   = ".github/workflows/ci.yml"
	gateStep     = "Run the pilot gate"
	reportName   = "kiln-pilot-report-"
	reportFile   = "kiln-pilot-report.json"
	maxAnswer    = 8 << 20
	maxZip       = 1 << 20
	maxReport    = 4 << 20
	maxJobPages  = 10
	pageSize     = 100
	maxArtifacts = 10
)

// A name is letters, digits, "-", "_" and "."; never "." or "..", which would
// climb in the request's path.
var repositoryName = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_.-]*/[A-Za-z0-9_-][A-Za-z0-9_.-]*$`)

// The name the CI service gives a leg of the pilot's job: the calling job's
// name, then the called one's.
var pilotLegName = regexp.MustCompile(`^Kiln pilot \(([a-z0-9-]+)\) / gate \(([a-z0-9-]+)\)$`)

// Doer sends one request.  *http.Client is one.
type Doer interface {
	Do(*http.Request) (*http.Response, error)
}

// GitHubHistory reads one repository's runs.
type GitHubHistory struct {
	client            Doer
	repository, token string
}

// NewGitHubHistory checks the repository's name before it becomes part of an
// address.
func NewGitHubHistory(client Doer, repository, token string) (*GitHubHistory, error) {
	if !repositoryName.MatchString(repository) || strings.Contains(repository, "..") {
		return nil, errors.New("--repository is not owner/name")
	}
	if token == "" {
		return nil, errors.New("there is no token")
	}
	return &GitHubHistory{client: client, repository: repository, token: token}, nil
}

func (g *GitHubHistory) get(ctx context.Context, path string, limit int64) ([]byte, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, githubAPI+"/repos/"+g.repository+path, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+g.token)
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
	req.Header.Set("User-Agent", "kiln-pilot-history")
	res, err := g.client.Do(req)
	if err != nil {
		// The error of a redirected download holds a signed address.
		return nil, errors.New("the request for " + path + " failed")
	}
	defer func() { _ = res.Body.Close() }()
	if res.StatusCode != http.StatusOK {
		return nil, errors.New("the request for " + path + " was answered with status " + strconv.Itoa(res.StatusCode))
	}
	data, err := io.ReadAll(io.LimitReader(res.Body, limit+1))
	if err != nil {
		return nil, errors.New("the answer for " + path + " was cut off")
	}
	if int64(len(data)) > limit {
		return nil, errors.New("the answer for " + path + " is too large")
	}
	return data, nil
}

func (g *GitHubHistory) getJSON(ctx context.Context, path string, into any) error {
	data, err := g.get(ctx, path, maxAnswer)
	if err != nil {
		return err
	}
	if err := json.Unmarshal(data, into); err != nil {
		return errors.New("the answer for " + path + " is not the JSON expected")
	}
	return nil
}

// seconds is a time as the core takes it; an absent one stays zero, which the
// core refuses.
func seconds(t time.Time) int64 {
	if t.IsZero() {
		return 0
	}
	return t.Unix()
}

// Runs lists the CI workflow's runs on main for one event.  The request
// filters; each entry is checked again, so that a run of a fork, another
// branch or another event is never evidence.
func (g *GitHubHistory) Runs(ctx context.Context, event string, page int) ([]pilotgate.HistoryRun, error) {
	if event != "push" && event != "schedule" {
		return nil, errors.New("only push and schedule runs are evidence")
	}
	var answer struct {
		Runs []struct {
			ID         int64     `json:"id"`
			Event      string    `json:"event"`
			Branch     string    `json:"head_branch"`
			HeadSHA    string    `json:"head_sha"`
			Path       string    `json:"path"`
			Created    time.Time `json:"created_at"`
			Repository struct {
				ID int64 `json:"id"`
			} `json:"repository"`
			HeadRepository struct {
				ID int64 `json:"id"`
			} `json:"head_repository"`
		} `json:"workflow_runs"`
	}
	query := url.Values{"branch": {"main"}, "event": {event}, "per_page": {strconv.Itoa(pageSize)},
		"page": {strconv.Itoa(page)}}
	if err := g.getJSON(ctx, "/actions/workflows/ci.yml/runs?"+query.Encode(), &answer); err != nil {
		return nil, err
	}
	if answer.Runs == nil {
		return nil, errors.New("the answer lists no runs field")
	}
	out := []pilotgate.HistoryRun{}
	for _, r := range answer.Runs {
		if r.ID <= 0 || r.Event != event || r.Branch != "main" || r.Path != ciRunsPath ||
			r.Repository.ID == 0 || r.HeadRepository.ID != r.Repository.ID {
			// A page holding a run that should not be there cannot be
			// trusted to hold all that should.
			return nil, errors.New("run " + strconv.FormatInt(r.ID, 10) + " is not a " + event + " run of " + ciRunsPath + " on main")
		}
		out = append(out, pilotgate.HistoryRun{ID: r.ID, HeadSHA: r.HeadSHA, Created: seconds(r.Created)})
	}
	return out, nil
}

func runPath(run pilotgate.HistoryRun) string {
	return "/actions/runs/" + strconv.FormatInt(run.ID, 10)
}

// Legs lists the pilot's jobs of a run, of every attempt.
func (g *GitHubHistory) Legs(ctx context.Context, run pilotgate.HistoryRun) ([]pilotgate.Leg, error) {
	var out []pilotgate.Leg
	seen := 0
	for page := 1; page <= maxJobPages; page++ {
		var answer struct {
			Total *int `json:"total_count"`
			Jobs  []struct {
				Name       string    `json:"name"`
				Status     string    `json:"status"`
				Conclusion string    `json:"conclusion"`
				Started    time.Time `json:"started_at"`
				Finished   time.Time `json:"completed_at"`
				Steps      []struct {
					Name       string `json:"name"`
					Conclusion string `json:"conclusion"`
				} `json:"steps"`
			} `json:"jobs"`
		}
		path := runPath(run) + "/jobs?filter=all&per_page=" + strconv.Itoa(pageSize) + "&page=" + strconv.Itoa(page)
		if err := g.getJSON(ctx, path, &answer); err != nil {
			return nil, err
		}
		if answer.Total == nil {
			return nil, errors.New("the answer counts no jobs")
		}
		for _, j := range answer.Jobs {
			m := pilotLegName.FindStringSubmatch(j.Name)
			// A job that has not finished has compared nothing yet.
			if m == nil || m[1] != m[2] || j.Status != "completed" {
				continue
			}
			leg := pilotgate.Leg{Host: m[1], Conclusion: j.Conclusion, Started: seconds(j.Started), Finished: seconds(j.Finished)}
			for _, s := range j.Steps {
				if s.Name == gateStep && s.Conclusion != "skipped" {
					leg.GateRan = true
				}
			}
			out = append(out, leg)
		}
		seen += len(answer.Jobs)
		if seen >= *answer.Total {
			return out, nil
		}
		if len(answer.Jobs) == 0 {
			break
		}
	}
	return nil, errors.New("not all the jobs were listed")
}

// Reports downloads the gate reports a run kept for a host.
func (g *GitHubHistory) Reports(ctx context.Context, run pilotgate.HistoryRun, host string) ([][]byte, error) {
	name := reportName + host
	var answer struct {
		Total     *int `json:"total_count"`
		Artifacts []struct {
			ID      int64  `json:"id"`
			Name    string `json:"name"`
			Expired bool   `json:"expired"`
			Run     struct {
				ID      int64  `json:"id"`
				HeadSHA string `json:"head_sha"`
			} `json:"workflow_run"`
		} `json:"artifacts"`
	}
	path := runPath(run) + "/artifacts?per_page=" + strconv.Itoa(pageSize) + "&name=" + url.QueryEscape(name)
	if err := g.getJSON(ctx, path, &answer); err != nil {
		return nil, err
	}
	if answer.Total == nil || *answer.Total != len(answer.Artifacts) || len(answer.Artifacts) > maxArtifacts {
		return nil, errors.New("not all the reports were listed")
	}
	var out [][]byte
	for _, a := range answer.Artifacts {
		if a.Name != name || a.Expired || a.ID <= 0 || a.Run.ID != run.ID || a.Run.HeadSHA != run.HeadSHA {
			return nil, errors.New("a report is expired or is not this run's")
		}
		data, err := g.get(ctx, "/actions/artifacts/"+strconv.FormatInt(a.ID, 10)+"/zip", maxZip)
		if err != nil {
			return nil, err
		}
		report, err := unzipReport(data)
		if err != nil {
			return nil, err
		}
		out = append(out, report)
	}
	return out, nil
}

// unzipReport takes the one file of a report artifact, in memory.  Nothing is
// written to disk, so a name in the archive cannot place a file anywhere.
func unzipReport(data []byte) ([]byte, error) {
	archive, err := zip.NewReader(bytes.NewReader(data), int64(len(data)))
	if err != nil {
		return nil, errors.New("a report is not a zip archive")
	}
	if len(archive.File) != 1 || archive.File[0].Name != reportFile {
		return nil, errors.New("a report artifact holds something other than " + reportFile)
	}
	f, err := archive.File[0].Open()
	if err != nil {
		return nil, errors.New("a report cannot be unpacked")
	}
	defer func() { _ = f.Close() }()
	// The archive's own size field is not believed.
	out, err := io.ReadAll(io.LimitReader(f, maxReport+1))
	if err != nil || len(out) > maxReport {
		return nil, errors.New("a report cannot be unpacked, or is too large")
	}
	return out, nil
}
