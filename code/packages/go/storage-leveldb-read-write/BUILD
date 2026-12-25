go test -count=1 ./... -cover
go test -race -count=1 ./...
go vet ./...
GOOS=windows GOARCH=amd64 go test -exec=true ./...
python3 tools/check_flush_mutations.py
python3 tools/check_locked_mutations.py
python3 tools/check_open_cleanup_receipt_mutations.py
python3 tools/check_locked_create_receipt_mutations.py
python3 tools/check_locked_create_inventory_mutations.py
go test -run=^$ -fuzz=FuzzFlushReceiptBoundaries -fuzztime=1700x .
go test -run=^$ -fuzz=FuzzLockedOpenCleanupEvidence -fuzztime=60000x -parallel=1 -timeout=60s .
go test -run=^$ -fuzz=FuzzCreateLockedRootReceiptLifecycle -fuzztime=60000x -parallel=1 -timeout=60s .
go test -run=^$ -fuzz=FuzzFreshCreateBoundedInventory -fuzztime=60000x -parallel=1 -timeout=60s .
