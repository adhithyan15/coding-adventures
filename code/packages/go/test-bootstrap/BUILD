# needs-toolchain: python
GOWORK=off go vet ./...
GOWORK=off go test -count=1 ./tools/... ./cmd/...
GOWORK=off go test -count=1 -coverprofile=coverage.out ./prng ./pbt ./tfv ./fuzz ./internal/... ./harness
GOWORK=off go run ./tools/covergate coverage.out 95
GOWORK=off go run ./cmd/self-corpus-runner
GOWORK=off python3 ../../../scripts/warrant_negctl.py -- go run ./cmd/self-corpus-runner --sabotage always-pass
