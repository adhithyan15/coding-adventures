# needs-toolchain: python
# build-tool: deps=java/test-bootstrap
L=../../../../.build-locks/jvm-test-bootstrap.lock; mkdir -p ../../../../.build-locks; n=0; while ! mkdir "$L" 2>/dev/null; do n=$((n+1)); [ $n -ge 1800 ] && { echo "lock $L held for 30 min; remove it if no build is running" >&2; exit 1; }; sleep 1; done; trap 'rmdir "$L" 2>/dev/null' EXIT INT TERM; python3 ../../../fixtures/board-vm/protocol/v1/reference.py --check && gradle --no-daemon --no-build-cache --max-workers=1 test check
