GOTOOLCHAIN=local go test -count=1 ./... -cover
GOTOOLCHAIN=local go test -race -count=1 ./...
GOTOOLCHAIN=local go vet ./...
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2MarkerWords$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2RawSource$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2ListsTokenWords$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2ListsRawSource$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2ListsConstructedText$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2DocumentShellMarkerWords$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTML2DocumentShellRawSource$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_html2_document_shell_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10RequestLineRawWire$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10RequestLineStructuredEncoder$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_request_line_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10StatusLineRawWire$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10StatusLineStructuredEncoder$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_status_line_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10HeaderFieldLineRawWire$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10HeaderFieldLineSplitParts$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_header_field_line_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10HeaderBlockRawWire$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10HeaderBlockRowHistories$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_header_block_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10ResponseHeadRawWire$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10ResponseHeadComposedParts$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_response_head_go.py
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10ContentLengthRawValue$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local go test -run '^$' -fuzz '^FuzzHTTP10ContentLengthDigitConstruction$' -fuzztime=2500x -parallel=1 .
GOTOOLCHAIN=local python3 verification/parity_http10_content_length_go.py
