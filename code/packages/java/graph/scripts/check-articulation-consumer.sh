#!/usr/bin/env bash
set -euo pipefail

graph_dir=$(cd "$(dirname "$0")/.." && pwd)
jar="$graph_dir/gradle-build/libs/graph-0.1.0.jar"
fixture="$graph_dir/src/test/consumers/ArticulationConsumer.java.txt"
test -f "$jar"
test -f "$fixture"

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cp "$jar" "$temp/graph.jar"
cp "$fixture" "$temp/ArticulationConsumer.java"
mkdir -p "$temp/classes"
javac -encoding UTF-8 -source 21 -target 21 -cp "$temp/graph.jar" \
  -d "$temp/classes" "$temp/ArticulationConsumer.java"
java -cp "$temp/graph.jar:$temp/classes" ArticulationConsumer "$temp/graph.jar"
