go build -o benchmark-tool .
go test ./... -v -cover
go test -run=^$ -fuzz=FuzzPairedReportIngress -fuzztime=110000x .
go test -run=^$ -fuzz=FuzzSummaryImport -fuzztime=230000x .
go test -run=^$ -fuzz=FuzzTrialRecordIngress -fuzztime=200000x .

go vet ./...
