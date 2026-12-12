# needs-toolchain: python
# build-tool: deps=java/test-bootstrap
L=../../../../.build-locks/jvm-test-bootstrap.lock; mkdir -p ../../../../.build-locks; n=0; while ! mkdir "$L" 2>/dev/null; do n=$((n+1)); [ $n -ge 1800 ] && { echo "lock $L held for 30 min; remove it if no build is running" >&2; exit 1; }; sleep 1; done; trap 'rmdir "$L" 2>/dev/null' EXIT INT TERM; gradle --no-daemon --no-build-cache --max-workers=1 test check
java -cp "gradle-build/runtime-libs/*" com.codingadventures.testbootstrapkt.l0.SelfCorpusRunner
python3 ../../../scripts/warrant_negctl.py -- java -cp "gradle-build/runtime-libs/*" com.codingadventures.testbootstrapkt.l0.SelfCorpusRunner --sabotage always-pass
python3 ../../../scripts/bootstrap_harness_conformance.py
