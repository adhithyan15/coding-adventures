# needs-toolchain: python
dotnet test tests/CodingAdventures.TestBootstrap.Tests/CodingAdventures.TestBootstrap.Tests.csproj --disable-build-servers /p:CollectCoverage=true "/p:Include=[CodingAdventures.TestBootstrap]*" /p:Threshold=95 /p:ThresholdType=line
dotnet run --project cli/CodingAdventures.TestBootstrap.Cli.csproj --disable-build-servers
python3 ../../../scripts/warrant_negctl.py -- dotnet run --no-build --project cli/CodingAdventures.TestBootstrap.Cli.csproj --disable-build-servers -- --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
