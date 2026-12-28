# needs-toolchain: python
python3 ../../../../code/fixtures/board-vm/protocol/v1/reference.py --check
dotnet run --artifacts-path ./obj/.build/bvm13 --project tests/CodingAdventures.BoardVmProtocol.Tests/CodingAdventures.BoardVmProtocol.Tests.csproj --disable-build-servers
dotnet test --artifacts-path ./obj/.build/bvm13 tests/CodingAdventures.BoardVmProtocol.CoverageAdapter/CodingAdventures.BoardVmProtocol.CoverageAdapter.csproj --disable-build-servers -m:1 /p:CollectCoverage=true "/p:Include=[CodingAdventures.BoardVmProtocol]*" /p:CoverletOutputFormat=cobertura /p:Threshold=95 /p:ThresholdType=line
