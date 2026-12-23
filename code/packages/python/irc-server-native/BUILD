# build-tool: deps=python/test-bootstrap
set -e

# Step 1: Build the Rust cdylib extension (all IRC + TCP logic lives in Rust).
# cargo, python3, and uv are in PATH (mise shims locally; GitHub Actions on CI).
cd ext/irc_server_native && cargo build --release && cd ../..

# Step 2: Copy the built cdylib into the Python package directory under the
# platform-specific extension suffix (e.g. .cpython-313-darwin.so).  Each BUILD
# line runs in its own shell, so a Python one-liner does the glob + copy atomically.
python3 -c "import sysconfig, glob, shutil, sys; ext = sysconfig.get_config_var('EXT_SUFFIX'); libs = glob.glob('ext/irc_server_native/target/release/libirc_server_native.*'); src = next((l for l in libs if l.endswith(('.so', '.dylib', '.dll'))), None); sys.exit('ERROR: Rust extension build failed -- no libirc_server_native found') if src is None else shutil.copy(src, 'src/coding_adventures/irc_server_native/irc_server_native' + ext)"

# Step 3: Run the test suite.  The tests use only the public ``IrcServer``
# interface and talk to it over real sockets; ``test-bootstrap`` is the
# zero-dependency harness, so no virtual environment or install step is needed.
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_irc_server_native.py
