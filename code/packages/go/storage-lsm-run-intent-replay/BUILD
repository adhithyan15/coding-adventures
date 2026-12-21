set -eu
go mod tidy
go test -count=1 ./... -cover
go test -race -count=1 ./...
go vet ./...
python3 tools/check_mutations.py
go test -run=^$ -fuzz=FuzzReplayMatchesBoundedOracle -fuzztime=60000x -parallel=1 -timeout=60s .
