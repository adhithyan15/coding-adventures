# build-tool: deps=csharp/test-bootstrap
# Run the suite in Debug AND Release: `dotnet pack` ships Release, so the
# optimized build must be tested too.
dotnet run --project tests/CodingAdventures.LogicGates.Tests/CodingAdventures.LogicGates.Tests.csproj --disable-build-servers -c Debug
dotnet run --project tests/CodingAdventures.LogicGates.Tests/CodingAdventures.LogicGates.Tests.csproj --disable-build-servers -c Release
