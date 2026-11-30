# Capturing dependency bytes is not parsing them

The D171b test initially expected `capture_dependency_files` to reject a
malformed `contract.vos`. That function deliberately performs the bounded
filesystem capture and retains exact bytes; parsing and semantic validation
happen later in `validate_vos_adapter_snapshot`, from those captured buffers.
Test malformed input at the validation boundary, not at the byte-capture
boundary. This keeps one-read provenance while checking the actual contract.
