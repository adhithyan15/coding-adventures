# needs-toolchain: python
# build-tool: deps=csharp/test-bootstrap
dotnet test tests/CodingAdventures.TestBootstrap.FSharp.Tests/CodingAdventures.TestBootstrap.FSharp.Tests.fsproj --disable-build-servers /p:CollectCoverage=true "/p:Include=[CodingAdventures.TestBootstrap.FSharp]*" /p:Threshold=95 /p:ThresholdType=line
dotnet run --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers
python3 ../../../scripts/warrant_negctl.py -- dotnet run --no-build --project cli/CodingAdventures.TestBootstrap.FSharp.Cli.fsproj --disable-build-servers -- --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
