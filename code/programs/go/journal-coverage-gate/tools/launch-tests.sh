#!/bin/sh
set -eu

package_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
if [ -n "${RUNNER_TEMP:-}" ]; then
	requested_root=$RUNNER_TEMP
else
	requested_root=${JOURNAL_COVERAGE_TEST_SCRATCH_ROOT:-}
fi
case "$requested_root" in
	/*) ;;
	*) echo "an absolute RUNNER_TEMP or JOURNAL_COVERAGE_TEST_SCRATCH_ROOT is required" >&2; exit 2 ;;
esac
if [ ! -d "$requested_root" ]; then
	echo "scratch parent must already exist" >&2
	exit 2
fi
scratch_parent=$(CDPATH= cd -- "$requested_root" && pwd -P)
run_root=$(mktemp -d "$scratch_parent/journal-coverage-gate.XXXXXXXX")
mkdir -p "$run_root/go-cache" "$run_root/module-cache" "$run_root/home" "$run_root/tmp"

go_bin=$(command -v go)
git_bin=$(command -v git)
cc_bin=$(command -v cc || command -v gcc || true)
case "$go_bin:$git_bin" in
	/*:/*) ;;
	*) echo "Go and Git must resolve to absolute executable paths" >&2; exit 2 ;;
esac
case "$cc_bin" in
	/*) ;;
	*) echo "a native C compiler is required for the race suite" >&2; exit 2 ;;
esac
go_dir=$(dirname -- "$go_bin")
git_dir=$(dirname -- "$git_bin")
cc_dir=$(dirname -- "$cc_bin")
child_path="$go_dir:$git_dir:$cc_dir:/usr/bin:/bin"

if ! env -i PATH="$child_path" GOCACHE="$run_root/go-cache" GOMODCACHE="$run_root/module-cache" \
	TMPDIR="$run_root/tmp" HOME="$run_root/home" CC="$cc_bin" GOTOOLCHAIN=local \
	GOFLAGS='-mod=readonly -p=1' GOMAXPROCS=2 GOPROXY=off GOWORK=off LANG=C LC_ALL=C TZ=UTC \
	GIT_CONFIG_NOSYSTEM=1 "$go_bin" version | grep -q 'go1.26.1 '; then
	echo "Go 1.26.1 is required" >&2
	exit 2
fi

run_go() {
	env -i \
		PATH="$child_path" \
		JOURNAL_COVERAGE_TEST_GO="$go_bin" \
		JOURNAL_COVERAGE_TEST_GIT="$git_bin" \
		JOURNAL_COVERAGE_TEST_PATH="$child_path" \
		JOURNAL_COVERAGE_TEST_SCRATCH_ROOT="$run_root" \
		GOCACHE="$run_root/go-cache" GOMODCACHE="$run_root/module-cache" \
		TMPDIR="$run_root/tmp" HOME="$run_root/home" CC="$cc_bin" \
		GOTOOLCHAIN=local GOFLAGS='-mod=readonly -p=1' GOMAXPROCS=2 GOPROXY=off \
		GOWORK=off LANG=C LC_ALL=C TZ=UTC GIT_CONFIG_NOSYSTEM=1 \
		"$go_bin" "$@"
}

run_go -C "$package_dir" test -count=1 ./...
run_go -C "$package_dir" test -race -count=1 ./...
run_go -C "$package_dir" vet ./...
run_go -C "$package_dir" test -run='^$' -fuzz=FuzzWriteSnapshotFaultCombination -fuzztime=2s -parallel=1 -timeout=60s .
run_go -C "$package_dir" test -run='^$' -fuzz=FuzzChildArtifactStatusDecoder -fuzztime=2s -parallel=1 -timeout=60s .
run_go -C "$package_dir" mod tidy -diff
find "$package_dir/testdata/fixtures" -mindepth 2 -maxdepth 2 -name go.mod -print | sort | while IFS= read -r modfile; do
	run_go -C "$(dirname -- "$modfile")" mod tidy -diff
done
