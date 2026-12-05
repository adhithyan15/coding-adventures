# SC01 slice 2 (macOS): runner, report, CLI and live fixtures

Add `runner` (sandbox-exec spawn in its own process group, empty environment
plus allowed names, deadline with group kill, tagged-denial log parsing with
a canary flush), `report` (`install_sandbox_report.v1`), the `install-sandbox`
CLI, and live fixtures: benign, malicious (fs.read, net.connect, proc.exec,
env withheld), unsandboxed negative control against a loopback listener,
timeout with straggler, and a hostile directory name.
