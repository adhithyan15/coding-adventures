# Board VM protocol (C#)

Bounded, in-memory codecs for the Board VM v1 wire format. BVM01 is the wire
authority and the package consumes the language-neutral BVM09 fixture. This
foundation contains frame/payload codecs only; it does not implement a client
session, negotiation, transport, device access, or runtime constraints.

## Build and tests

The package targets .NET 10. `global.json` pins SDK 10.0.404 for the package
build without changing the target framework of other C# packages.

```sh
dotnet run --artifacts-path ./obj/.build/bvm13 --project tests/CodingAdventures.BoardVmProtocol.Tests/CodingAdventures.BoardVmProtocol.Tests.csproj --disable-build-servers
```

The console test project uses the shared C# TAP/L0 bootstrap. The separate
CoverageAdapter project invokes the same L0 suite so Coverlet can instrument
the production assembly during a test-host run:

```sh
dotnet test --artifacts-path ./obj/.build/bvm13 tests/CodingAdventures.BoardVmProtocol.CoverageAdapter/CodingAdventures.BoardVmProtocol.CoverageAdapter.csproj --disable-build-servers /p:CollectCoverage=true '/p:Include=[CodingAdventures.BoardVmProtocol]*' /p:CoverletOutputFormat=cobertura /p:Threshold=95 /p:ThresholdType=line
```

The package `BUILD` runs the live reference check, the ordinary TAP console,
and this coverage-gated adapter. The adapter checks the TAP plan and named
results, then launches the just-built console DLL with a named injected failure
and requires process exit 1. It retains the bounded child stdout/stderr and
host, DLL, and PDB hashes beside the adapter output. Coverage reports include
the production package module only and enforce 95% line coverage.

## API shape

`BoardVmCodec` implements CRC-16/CCITT-FALSE, bounded u32 ULEB128, COBS, and
raw/wire frame encoding and decoding. `PayloadCodec` exposes typed BVM09
Slice 1 payload codecs. Array decoders take an explicit offset, length, and
optional `ProtocolLimits`; complete payload operations reject trailing bytes.
The CAPS_REPORT and RUN_REPORT header decoders return their consumed extent
and count without parsing or allocating the array body.

All public decoded values own their byte data. `BoardFrame.Payload`,
`ProgramChunkPayload.Bytes`, and `BoardValue.Bytes` return copies. Text input is
strict UTF-8; invalid UTF-16 strings cannot be encoded. All rejected wire and
value inputs use `ProtocolException` with a stable `Category`.
