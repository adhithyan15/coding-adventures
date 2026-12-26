go vet ./...
go test ./... -race -cover
go test -fuzz=FuzzAnalyzeSinglePair -fuzztime=400000x .
go test -fuzz=FuzzAnalyzePairSetInvariants -fuzztime=350000x .
go test -fuzz=FuzzPerformanceTicksNS -fuzztime=50000x .
go build ./...
python3 ../../../../code/scripts/microbenchmark-installed-consumer.py go
