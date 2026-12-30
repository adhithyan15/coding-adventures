#!/usr/bin/env bash
set -euo pipefail

# Compile a consumer outside the source tree using a copied built DLL only.
package_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work_dir="$(mktemp -d "${TMPDIR:-/tmp}/csharp-graph-consumer.XXXXXX")"
trap 'rm -rf "$work_dir"' EXIT
mkdir -p "$work_dir/library" "$work_dir/consumer"
dotnet build "$package_dir/CodingAdventures.Graph.csproj" -c Release -o "$work_dir/library" --disable-build-servers >/dev/null
cp "$work_dir/library/CodingAdventures.Graph.dll" "$work_dir/consumer/"
cat > "$work_dir/consumer/Consumer.csproj" <<'PROJECT'
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net9.0</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>
  <ItemGroup>
    <Reference Include="CodingAdventures.Graph">
      <HintPath>CodingAdventures.Graph.dll</HintPath>
    </Reference>
  </ItemGroup>
</Project>
PROJECT
cat > "$work_dir/consumer/Program.cs" <<'PROGRAM'
using CodingAdventures.Graph;

var graph = new Graph<string>(GraphRepr.AdjacencyMatrix);
graph.AddEdge("A", "B", 0);
graph.AddEdge("B", "C", 1);
if (!GraphAlgorithms.IsBipartite(graph)) throw new Exception("path rejected");
graph.AddEdge("C", "A", 1);
if (GraphAlgorithms.IsBipartite(graph)) throw new Exception("odd cycle accepted");
Console.WriteLine("copied-assembly bipartite consumer PASS");
PROGRAM
dotnet run --project "$work_dir/consumer/Consumer.csproj" --disable-build-servers
