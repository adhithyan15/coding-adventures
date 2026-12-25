import fs from "node:fs";

process.on("SIGUSR2", () => process.kill(process.pid, "SIGKILL"));
if (process.platform === "win32") {
  fs.createReadStream(null, { fd: 4, autoClose: false }).once("data", () => process.exit(137));
}

const values = Object.fromEntries(process.argv.slice(2).map(argument => {
  const equals = argument.indexOf("=");
  return equals === -1 ? [argument, ""] : [argument.slice(0, equals), argument.slice(equals + 1)];
}));

// The supervisor may see only what the host chose to give it.  Checking the
// whole environment needs no planted sentinel: the test runner's own PATH and
// friends stand in for ambient secrets.
const permitted = new Set(["HOME", "TMPDIR", "TMP", "TEMP", "NODE_V8_COVERAGE"]);
// macOS adds this one to every process; libuv adds the rest on Windows.
if (process.platform === "darwin") permitted.add("__CF_USER_TEXT_ENCODING");
if (process.platform === "win32") {
  for (const name of [
    "HOMEDRIVE", "HOMEPATH", "LOCALAPPDATA", "LOGONSERVER", "PATH", "SYSTEMDRIVE", "SYSTEMROOT",
    "USERDOMAIN", "USERNAME", "USERPROFILE", "WINDIR",
  ]) permitted.add(name);
}
const leaked = Object.keys(process.env)
  .filter(name => !permitted.has(process.platform === "win32" ? name.toUpperCase() : name));
if (leaked.length > 0) process.exit(90);
if (process.env.NODE_V8_COVERAGE) process.exit(96);
if (values["--runtime-kind"] !== "node") process.exit(94);
if (values["--expect-fd-limit"] !== undefined
    && values["--fd-limit"] !== values["--expect-fd-limit"]) process.exit(95);
if (values["--mode"] === "silent") {
  setTimeout(() => process.exit(91), 10_000);
} else if (values["--mode"] === "eof") {
  fs.closeSync(3);
  process.exit(92);
} else if (values["--mode"] === "stderr-eof") {
  process.stderr.write("native launcher diagnostic\n");
  fs.closeSync(3);
  process.exit(93);
} else if (values["--mode"] === "oversized") {
  fs.writeSync(3, "x".repeat(4097));
} else if (values["--mode"] === "trailing") {
  fs.writeSync(3, "{}\ntrailing");
} else if (values["--mode"] === "malformed") {
  fs.writeSync(3, "{\n");
} else if (values["--mode"] === "invalid-shape") {
  fs.writeSync(3, "[]\n");
} else if (values["--mode"] === "invalid-fields") {
  fs.writeSync(3, '{"protocol":2}\n');
} else {

  fs.writeSync(3, JSON.stringify({
    protocol: 1,
    provider: "forme-test-v1",
    manifestHash: values["--manifest-hash"],
    configSchemaHash: values["--schema-hash"] === "-" ? null : values["--schema-hash"],
    entryHash: values["--mode"] === "wrong-entry" ? "sha256:wrong" : values["--entry-hash"],
  }) + "\n");
  fs.closeSync(3);
  process.stdin.resume();
}
