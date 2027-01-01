set -eu
go test -count=1 ./... -cover
go test -race -count=1 ./...
go vet ./...
python3 tools/check_mutations.py
go test -run=^$ -fuzz=FuzzJournalCreateResultRoundTrip -fuzztime=60000x -parallel=1 -timeout=60s .
go test -run=^$ -fuzz=FuzzJournalCrashPrefixAtomic -fuzztime=60000x -parallel=1 -timeout=60s .
