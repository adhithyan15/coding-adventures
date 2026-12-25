# The pilot tests run the pinned Node toolchain (KILN22).
# needs-toolchain: typescript
go build -o kiln .
go vet ./...
# TestPilotRunsThePilotPackage runs every action of typescript/lz77, fuzz
# campaigns included, so the root package can pass go test's 10 minute default.
go test ./... -cover -count=1 -timeout 30m
