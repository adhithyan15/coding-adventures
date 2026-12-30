function fail(message) {
  throw new Error(`coverage report: ${message}`);
}

// Node 22 uses # as its report prefix; Node 24 uses the info glyph.
const prefix = String.raw`(?:#|ℹ)`;
const marker = (name) => new RegExp(`^\\s*${prefix}\\s+${name}\\s*$`, "gm");

export function parseCoverageReport(report) {
  const starts = [...report.matchAll(marker("start of coverage report"))];
  const ends = [...report.matchAll(marker("end of coverage report"))];
  if (starts.length !== 1 || ends.length !== 1 || ends[0].index <= starts[0].index) {
    fail("Node did not emit exactly one complete built-in coverage report");
  }
  const body = report.slice(starts[0].index + starts[0][0].length, ends[0].index);
  const rows = [];
  let summary;
  for (const line of body.split(/\r?\n/)) {
    if (!line.trim()) continue;
    const row = line.match(/^\s*(?:#|ℹ)\s+(\S+\.js)\s*\|\s*([\d.]+)\s*\|\s*([\d.]+)(?:\s*\|.*)?\s*$/);
    const aggregate = line.match(/^\s*(?:#|ℹ)\s+all files\s*\|\s*([\d.]+)\s*\|\s*([\d.]+)(?:\s*\|.*)?\s*$/);
    if (aggregate) {
      if (summary) fail("duplicate aggregate all-files coverage row");
      summary = { lines: Number(aggregate[1]), branches: Number(aggregate[2]) };
    } else if (row) {
      const lines = Number(row[2]), branches = Number(row[3]);
      if (row[1].includes("/") || row[1].includes("\\") || row[1].includes("..")) fail(`unexpected coverage path ${row[1]}`);
      if (!Number.isFinite(lines) || !Number.isFinite(branches) || lines > 100 || branches > 100) fail("malformed coverage percentage");
      rows.push({ file: row[1], lines, branches });
    } else if (/^\s*(?:#|ℹ)\s+(?:all files|\S+\.js)\b/.test(line)) {
      fail(`malformed coverage row: ${line.trim()}`);
    }
  }
  if (!summary || !Number.isFinite(summary.lines) || !Number.isFinite(summary.branches) || summary.lines > 100 || summary.branches > 100) {
    fail("Node did not emit one valid aggregate all-files coverage row");
  }
  if (new Set(rows.map(({ file }) => file)).size !== rows.length) fail("duplicate coverage file row");
  return { rows, ...summary, body };
}
