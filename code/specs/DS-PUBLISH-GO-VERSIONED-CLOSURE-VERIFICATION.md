# DS-PUBLISH-GO-VERSIONED-CLOSURE verification receipt

**Base:** durable Go publication audit `warehouse/go-publish-audit@296af34f447b31fab5a8df88163531945ddcb9ae`. **Candidate package source:** `warehouse/go-hashmap-six-variant-bench@b20d80b6d38baaf08cf44d02b958edafff49f9df`, tree `8e26206f9968582b80879ce1681fedc8cb775d24`. Current main at selection was `5972d850c8682fc2ceee4c4686f9458d217b8d13`. As of final rehearsal, main advanced to `3f6c538bd07474cc64805ee0fc56d3f50b78eb78`; the `5972d850..3f6c538b` changed paths are 13 release-workflow/script/lesson files, disjoint from this candidate's five paths and the seven source module directories. The experiment never altered a production manifest or pushed a tag.

## Exact local experiment

`python3 -I code/scripts/go_local_proxy_closure.py --repo <task clone> --source-commit b20d80b6d38baaf08cf44d02b958edafff49f9df --source-tree 8e26206f9968582b80879ce1681fedc8cb775d24 --output <new temporary path> --go <pinned Go 1.26.1 binary>` ran twice from fresh output paths. The Go tarball's SHA-256 was checked against official Go download metadata: `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`. The script read seven module directories from the one pinned Git tree, changed only temporary `go.mod` copies, made six provisional `v0.0.1` file-proxy modules, and used the benchmark module as a separate no-`replace` consumer. The six ZIPs were byte-identical across the two runs.

Both runs passed with fresh `GOPATH`, `GOMODCACHE`, and `GOCACHE`, `GOPROXY=file://<task proxy>`, `GOSUMDB=off`, `GOWORK=off`, `GOTOOLCHAIN=local`, `GOENV=off`, empty `GOFLAGS`, and `CGO_ENABLED=1` on Linux/amd64 for the race gate:

| Check | Bounded observation |
|---|---|
| `go version` and `go env -json` | Go 1.26.1 on Linux/amd64, `CGO_ENABLED=1`, empty `GOFLAGS`, local file `GOPROXY`, and `GOSUMDB=off`, asserted by the harness. The process sets `GOENV=off`; Go reports that disabled setting as an empty `GOENV` value. |
| `go mod download -json all` | Exactly six expected modules at provisional `v0.0.1`, each with `Zip`, `Sum`, and `GoModSum` in the new local cache. |
| `go list -m -json all` | Six dependency modules and the main benchmark consumer; dependency versions are `v0.0.1`, each dependency `Dir` is under the fresh local cache, and no dependency has `Replace`. The temporary consumer `go.mod` contains no `replace`. |
| `go mod verify` | `all modules verified` against the local download/checksum record. With `GOSUMDB=off`, this is not a public checksum-database authenticity check. |
| `go vet ./...`, `go build ./...`, `go test -race -count=1 ./...` | Exit zero from the temporary consumer root; the benchmark module test package passed under the race detector in both runs. This compiles the six imported modules, but their deeper model/fuzz evidence remains in the earlier package receipts. |
| `python3 -I code/scripts/tests/test_go_local_proxy_closure.py` | Seven tests pass: known rewrite, four rejection cases (including mismatched replacement set), proxy ZIP path/manifest match, and Go JSON stream parsing. |
| CLI refusal controls | An existing output directory and an incorrect source tree SHA each return nonzero before creating a new rehearsal, with the expected error. |
| Ruff 0.14.14 `check` and `format --check` | Both helper and test file pass after formatting. |

The ZIPs contain exact tracked source files from the pinned warehouse tree except the temporary manifest rewrite. The file proxy proves local versioned graph resolution and reproducible ZIP construction, **not** that the provisional version exists as a repository tag, that `proxy.golang.org` or the public checksum database serves it, or that an owner-approved release gate ran. Production version numbers, `replace` removal, actual tag creation, public proxy installation, and owner approval remain open. No registry or tag was contacted or mutated by the rehearsal. SAT/fuzzing would not add useful evidence to this packaging-state check.

The final candidate tree is subject to `git diff --check`, independent exact-tree review, and the CI-S19 unpublished-history secret scan before a warehouse push. `gitleaks` was unavailable in the task executor; no `gitleaks` result is claimed.
