# The pilot tests run the pinned Node toolchain (KILN22).
# needs-toolchain: typescript
go build -o kiln .
go vet ./...
go test ./... -cover -count=1
