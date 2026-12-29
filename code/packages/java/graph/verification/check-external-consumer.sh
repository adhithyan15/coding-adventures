#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: check-external-consumer.sh <graph-jar>" >&2
  exit 2
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cp -- "$1" "$scratch/graph.jar"
mkdir -p "$scratch/classes"

if [ -n "${JAVA_HOME:-}" ]; then
  javac="$JAVA_HOME/bin/javac"
  java="$JAVA_HOME/bin/java"
else
  javac=javac
  java=java
fi

"$javac" -Xlint:all -Werror -cp "$scratch/graph.jar" -d "$scratch/classes" \
  "$script_dir/ExternalConsumer.java"
"$java" -cp "$scratch/classes:$scratch/graph.jar" ExternalConsumer
