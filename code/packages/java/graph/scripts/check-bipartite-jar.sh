#!/usr/bin/env bash
set -euo pipefail
package_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source_jar="${1:-$package_root/gradle-build/libs/graph-0.1.0.jar}"
test -f "$source_jar"
temp_dir="$(mktemp -d)"
trap 'rm -rf -- "$temp_dir"' EXIT
cp -- "$source_jar" "$temp_dir/graph.jar"
mkdir -p "$temp_dir/classes"
javac --release 21 -cp "$temp_dir/graph.jar" -d "$temp_dir/classes" "$package_root/tests/consumers/BipartiteConsumer.java"
java -cp "$temp_dir/classes:$temp_dir/graph.jar" BipartiteConsumer "$temp_dir/graph.jar"
