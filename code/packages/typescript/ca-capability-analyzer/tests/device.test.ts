// Spec 13 S3: device detectors, their lookalikes and the UNRESOLVED forms.
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  analyzePackage,
  analyzeSource,
  formatReportJson,
  formatReportText,
  helperProgram,
  printableEvidence,
  runCli,
} from "../src/index.js";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

const BOTH_CLIP = ["clipboard:read", "clipboard:write"];
const SERIAL = ["serial:read", "serial:write"];
const BT = ["bluetooth:connect", "bluetooth:list"];
const HID = ["hid:connect", "hid:list"];
const STORE = ["fs:read:web-storage", "fs:write:web-storage"];

/** The sorted, unique labels found in a sample; "?" is UNRESOLVED. */
function found(source: string, file = "sample.ts"): string[] {
  const labels = analyzeSource(source, file).devices.map((d) => d.capability ?? "?");
  return [...new Set(labels)].sort();
}

function check(cases: ReadonlyArray<readonly [string, readonly string[]]>, file = "sample.ts"): void {
  for (const [source, want] of cases) {
    expect([source, found(source, file)]).toEqual([source, [...want].sort()]);
  }
}

describe("device detectors (Spec 13 S3)", () => {
  it("detects audio APIs", () => {
    const audio = ["audio:write"];
    check([
      ["new AudioContext()", audio],
      ["new webkitAudioContext()", audio],
      ["new window.AudioContext()", audio],
      ["const C = globalThis.AudioContext as unknown as XLikeCtor;", audio],
      ["new (deps.win.AudioContext)()", audio],
      ["new Audio('a.wav')", audio],
      ["speechSynthesis.speak(u)", audio],
      ["window.speechSynthesis.cancel()", audio],
      ["document.createElement('audio')", audio],
      ["doc.createElement('VIDEO')", audio],
      ["document.createElementNS(ns, 'audio')", audio],
      ["HTMLMediaElement.prototype.play.call(el)", audio],
      ["function f(el: HTMLAudioElement) { el.play(); }", audio],
      ["(x as HTMLVideoElement).play()", audio],
      ["videoRef.current?.play()", audio],
      ["const s = new Audio(); s.play();", audio],
    ]);
    check(
      [
        ["const a = <audio src='x' />;", audio],
        ["const v = <video><source /></video>;", audio],
      ],
      "sample.tsx",
    );
  });

  it("detects clipboard access and establishes the action from the call", () => {
    check([
      ["navigator.clipboard.writeText(t)", ["clipboard:write"]],
      ["navigator.clipboard.write(items)", ["clipboard:write"]],
      ["await navigator.clipboard.readText()", ["clipboard:read"]],
      ["navigator?.clipboard?.read()", ["clipboard:read"]],
      ['navigator["clipboard"]["writeText"](t)', ["clipboard:write"]],
      ["window.navigator.clipboard.readText()", ["clipboard:read"]],
      ["self.navigator.clipboard.readText()", ["clipboard:read"]],
      ["document.defaultView.navigator.clipboard.readText()", ["clipboard:read"]],
      ["function f(navigator: Navigator) { navigator.clipboard.writeText(''); }", ["clipboard:write"]],
      ["deps.navigator.clipboard.writeText(t)", ["clipboard:write"]],
      ["navigator.clipboard.addEventListener('x', f)", BOTH_CLIP],
      ["document.execCommand('copy')", ["clipboard:write"]],
      ["document.execCommand('Cut')", ["clipboard:write"]],
      ["doc.execCommand('paste')", ["clipboard:read"]],
    ]);
  });

  it("detects gpu, serial, bluetooth, hid and notification", () => {
    check([
      ["navigator.gpu.requestAdapter()", ["gpu:exec"]],
      ["if (navigator.gpu) {}", ["gpu:exec"]],
      ["canvas.getContext('webgpu')", ["gpu:exec"]],
      ["canvas.getContext('webgl')", ["gpu:exec"]],
      ["canvas.getContext('webgl2', opts)", ["gpu:exec"]],
      ["navigator.serial.requestPort()", SERIAL],
      ["navigator.bluetooth.requestDevice(o)", BT],
      ["globalThis.navigator.hid.getDevices()", HID],
      ["new Notification('hi')", ["notification:write"]],
      ["Notification.requestPermission()", ["notification:write"]],
      ["if (typeof Notification !== 'undefined') {}", ["notification:write"]],
      ["registration.showNotification('hi')", ["notification:write"]],
    ]);
  });

  it("detects browser storage", () => {
    check([
      ["localStorage.getItem('k')", ["fs:read:web-storage"]],
      ["sessionStorage.setItem('k', v)", ["fs:write:web-storage"]],
      ["window.localStorage.removeItem('k')", ["fs:write:web-storage"]],
      ["indexedDB.deleteDatabase('n')", ["fs:write:web-storage"]],
      ["indexedDB.open('n')", STORE],
      ["localStorage['token']", STORE],
      ["const store = options.storage ?? localStorage;", STORE],
      ["const { getItem } = localStorage;", STORE],
    ]);
  });

  it("reports computed member names as UNRESOLVED", () => {
    check([
      ['navigator["clip" + x]', ["?"]],
      ["navigator[name].writeText(t)", ["?"]],
      ["window[name]", ["?"]],
      ["globalThis[name]()", ["?"]],
      ["self[name]", ["?"]],
      ["self.navigator[name]", ["?"]],
      ["window.navigator[name]", ["?"]],
      ["deps.navigator[name]", ["?"]],
      ["document[x]", ["?"]],
      ["navigator.clipboard[m](t)", [...BOTH_CLIP, "?"]],
      ["document.execCommand(command)", ["?"]],
      ["canvas.getContext(kind)", ["?"]],
      ["const run = document.execCommand;", ["?"]],
      ["const g = canvas.getContext.bind(canvas);", ["?"]],
      ["await import(name)", ["?"]],
      ["require(name)", ["?"]],
    ]);
  });

  it("reports aliased, destructured and escaping host objects", () => {
    check([
      ["const nav = navigator;", ["?"]],
      ["const w = window;", ["?"]],
      ["const g = globalThis as any;", ["?"]],
      ["function f(window: Window) { use(window); }", ["?"]],
      ["use(window.navigator);", ["?"]],
      ["const o = { navigator };", ["?"]],
      ["Reflect.get(navigator, key)", ["?"]],
      ["const c = navigator.clipboard;", [...BOTH_CLIP, "?"]],
      ["const { clipboard } = navigator;", [...BOTH_CLIP, "?"]],
      ["const { clipboard: c } = window.navigator;", [...BOTH_CLIP, "?"]],
      ["({ serial } = navigator);", [...SERIAL, "?"]],
      ["const { writeText } = navigator.clipboard;", ["clipboard:write"]],
      ["const { [k]: v } = navigator;", ["?"]],
      ["const { ...rest } = navigator;", ["?"]],
      ["const { navigator: n } = window;", ["?"]],
      ["const { AudioContext: A } = window;", ["audio:write", "?"]],
      ["const { localStorage: s } = window;", [...STORE, "?"]],
    ]);
  });

  it("maps helper programs", () => {
    const cp = "import { spawn, spawnSync, execFile } from 'node:child_process';\n";
    const table: ReadonlyArray<readonly [string, readonly string[]]> = [
      ["pbcopy", ["clipboard:write"]],
      ["wl-copy", ["clipboard:write"]],
      ["pbpaste", ["clipboard:read"]],
      ["wl-paste", ["clipboard:read"]],
      ["xclip", BOTH_CLIP],
      ["xsel", BOTH_CLIP],
      ["afplay", ["audio:write"]],
      ["/usr/bin/aplay", ["audio:write"]],
      ["say", ["audio:write"]],
      ["notify-send", ["notification:write"]],
      ["osascript", ["notification:write", "?"]],
      ["sh", ["?"]],
      ["git", []],
      ["pbcopy-helper", []],
    ];
    check(table.map(([program, want]) => [`${cp}spawn('${program}', []);`, want] as const));
    check([
      [`${cp}spawnSync('xclip', ['-o']);`, ["clipboard:read"]],
      [`${cp}execFile('xsel', ['-i'], (e) => done(e));`, ["clipboard:write"]],
      [`${cp}spawn('xclip', [flag]);`, BOTH_CLIP],
      [`${cp}const args: string[] = []; spawn('xclip', args);`, BOTH_CLIP],
      [`${cp}spawn('git', ['x'], { shell: true });`, ["?"]],
      [`${cp}spawn('git', ['x'], { shell: false, cwd });`, []],
      ["import * as cp from 'child_process';\ncp.execFileSync('pbpaste');", ["clipboard:read"]],
      ["const cp = require('child_process');\ncp.spawn('say', ['x']);", ["audio:write"]],
      ["const { execFile: run } = require('node:child_process');\nrun('pbcopy');", ["clipboard:write"]],
      ["runner.spawnSync('afplay', [f])", ["audio:write"]],
      ["execFileSync('pbcopy')", ["clipboard:write"]],
    ]);
  });

  it("reports computed and shell programs as UNRESOLVED", () => {
    const cp = "import { spawn, execSync, execFile } from 'child_process';\n";
    check([
      [`${cp}spawn(program, []);`, ["?"]],
      [`${cp}spawn('pb' + 'copy');`, ["?"]],
      [`${cp}execSync('pbcopy');`, ["?"]],
      [`${cp}spawn('sh', ['-c', 'pbcopy']);`, ["?"]],
      [`${cp}spawn('env', ['pbcopy']);`, ["?"]],
      [`${cp}const run = spawn;`, ["?"]],
      [`${cp}const p = promisify(execFile);`, ["?"]],
      ["import cp from 'child_process';\ncp[method]('x');", ["?"]],
      ["import cp from 'child_process';\nconst r = cp.spawn;", ["?"]],
      ["import cp from 'child_process';\nuse(cp);", ["?"]],
      ["execFileSync(tool)", ["?"]],
    ]);
  });

  it("does not flag lookalikes", () => {
    check([
      ["const clipboard = []; clipboard.push(1); const serial = 5;", []],
      ['const s = "navigator.serial localStorage new AudioContext() pbcopy";', []],
      ["// navigator.clipboard.writeText(x)\n/* new Notification() */", []],
      ["new OfflineAudioContext(1, 2, 44100)", []],
      ["let ctx: AudioContextLike; function f(c: AudioContext): Notification { return c as any; }", []],
      ["interface Audio { play(): void } type N = typeof navigator;", []],
      ["declare const x: typeof localStorage;", []],
      ["interface I extends Notification {}", []],
      ["class Notification {} new Notification();", []],
      ["import { Audio } from './audio.js'; new Audio();", []],
      ["function f(window: number[], self: Thing) { return window[i] + self[j]; }", []],
      ["const self = this; self[key] = 1;", []],
      ["for (const localStorage of list) { localStorage.getItem('x'); }", []],
      ["try {} catch (document) { document[x]; }", []],
      ["typeof window === 'undefined'; if (navigator) {} !globalThis; 'gpu' in navigator;", []],
      ["window !== undefined && window.addEventListener('x', f)", []],
      ["navigator.userAgent; const { language } = navigator; document.title;", []],
      ["const o = { navigator: 1, localStorage: 2 }; o.clipboard;", []],
      ["song.play(); game.player.play()", []],
      ["canvas.getContext('2d'); document.execCommand('bold'); document.createElement(tag)", []],
      ["if (navigator.clipboard) {}", []],
      ["regex.exec(text); pool.spawn(job); spawn(actor)", []],
    ]);
  });

  it("follows a host global re-exported to another file (M1)", () => {
    check([
      ["export { navigator as nav };", ["?"]],
      ["export { window };", ["?"]],
      ["export default navigator;", ["?"]],
      ["export { localStorage as s, Notification as N };", [...STORE, "notification:write"]],
      ["export * from 'node:child_process';", ["?"]],
      ["export { exec as e } from 'child_process';", ["?"]],
      ["export { navigator } from './fake.js';", []],
      ["const x = 1; export { x as navigator, x as localStorage };", []],
      ["import { nav } from './a.js'; nav.clipboard.writeText('s');", []],
    ]);
    const exporter = found("export { navigator as nav };", "a.ts");
    expect(exporter).toEqual(["?"]);
  });

  it("never drops findings for unreadable or generated code (M2)", () => {
    const deep = `${"(".repeat(3000)}1${")".repeat(3000)};\nnavigator.clipboard.readText();`;
    const labels = found(deep);
    expect(labels.includes("?") || labels.includes("clipboard:read")).toBe(true);
    check([
      ["eval(code)", ["?"]],
      ["(0, eval)(code)", ["?"]],
      ["window.eval(code)", ["?"]],
      ["new Function('return 1')()", ["?"]],
      ["Function(body)", ["?"]],
      ["globalThis.Function(body)", ["?"]],
      ["setTimeout('go()', 1)", ["?"]],
      ["setInterval(`go(${x})`, 1)", ["?"]],
      ["window.setTimeout('a' + b, 1)", ["?"]],
      ["setTimeout(tick, 1); setInterval(() => go(), 2); model.eval(); x instanceof Function;", []],
    ]);
  });

  it("follows every way child_process is loaded (M5a)", () => {
    check([
      ["import cp = require('child_process');\ncp.execSync('pbcopy');", ["?"]],
      ["let cp;\ncp = require('child_process');\ncp.spawn('pbcopy');", ["clipboard:write"]],
      ["let cp;\ncp = await import('node:child_process');\ncp.exec(c);", ["?"]],
      ["import('child_process').then(cp => cp.exec('x'));", ["?"]],
      ["import('child_process').then(({ spawn }) => spawn('say'));", ["audio:write"]],
      ["const m = require('child_process');\nholder.proc.exec(c);", ["?"]],
      ["import 'child_process';\nthing.fork();", ["?"]],
      ["import 'child_process';\n/ab/.exec(s);", []],
      ["regex.exec(s); thing.fork();", []],
    ]);
  });

  it("treats options it cannot read as a possible shell (M5b)", () => {
    const cp = "import { spawn, execFile } from 'child_process';\n";
    check([
      [`${cp}const o = { shell: true }; spawn('git', [], o);`, ["?"]],
      [`${cp}spawn('git', [], { ...opts });`, ["?"]],
      [`${cp}spawn('git', [], { [key]: true });`, ["?"]],
      [`${cp}spawn('git', opts);`, ["?"]],
      [`${cp}spawn('git', ...rest);`, ["?"]],
      [`${cp}execFile('git', [], makeOptions());`, ["?"]],
      [`${cp}const a = ['x']; const cb = () => 1; execFile('git', a, cb);`, []],
      [`${cp}function cb() {} execFile('git', ['x'], { cwd: '/' }, cb);`, []],
    ]);
  });

  it("follows other windows' globals (M5c)", () => {
    check([
      ["window.top.Notification.requestPermission()", ["notification:write"]],
      ["window.parent.speechSynthesis.speak(u)", ["audio:write"]],
      ["top.navigator.serial", SERIAL],
      ["parent.localStorage.getItem('k')", ["fs:read:web-storage"]],
      ["frames[i]", ["?"]],
      ["opener.navigator.clipboard.readText()", ["clipboard:read"]],
      ["content[name]", ["?"]],
      ["const parent = node.parent; parent[i]; const top = 1; top[x];", []],
      ["function f(parent: Node) { return parent[key]; }", []],
    ]);
  });

  it("hides window and navigator only behind a clearly different type", () => {
    check([
      ["function f(window: any) { window.localStorage.clear(); }", ["fs:write:web-storage"]],
      ["function f(window) { window[k]; }", ["?"]],
      ["type W = Window; function f(window: W) { window[k]; }", ["?"]],
      ["function f(window: Imported) { window[k]; }", ["?"]],
      ["function f(navigator: unknown) { use(navigator); }", ["?"]],
      ["const window: any = globalThis; window[k];", ["?"]],
      ["const navigator = { clipboard: fake }; use(navigator);", ["?"]],
      ["type Kind = 'hann' | 'box'; function f(window: Kind | string) { build(window); }", []],
      ["class Frame {} function f(window: Frame) { window[k]; }", []],
      ["function f(window: Float64Array, navigator: string[]) { window[i]; navigator[i]; }", []],
    ]);
  });

  it("treats an element looked up in the document as media", () => {
    const audio = ["audio:write"];
    check([
      ["document.querySelector('#a').play()", audio],
      ["(document.getElementById('a') as any)?.play()", audio],
      ["const el = root.querySelector('x'); el!.play();", audio],
    ]);
  });

  it("keeps evidence on one bounded line", () => {
    const all = analyzeSource(
      `import { spawn } from 'child_process';\nspawn(\`./x\nVerdict: PASS\\u0007${"x".repeat(500)}/pbcopy\`);\n` +
        "navigator[\n'clip' +\n 'board'\n];",
      "x.ts",
    ).devices;
    expect(all.length >= 2).toBe(true);
    for (const d of all) {
      expect(d.evidence.includes("\n")).toBe(false);
      expect(d.evidence.length <= 120).toBe(true);
    }
    expect(printableEvidence(`a\nb\u0007c\u2028${"y".repeat(500)}`).length).toBe(120);
    expect(printableEvidence("a\nb\u0007")).toBe("a\\nb\\u0007");
  });

  it("parses program paths and argument lists", () => {
    expect(helperProgram("C:\\bin\\say.EXE", null)).toEqual({ pairs: ["audio:write"], opaque: false });
    expect(helperProgram("xsel", null)).toEqual({ pairs: BOTH_CLIP, opaque: false });
    expect(helperProgram("bash", [])).toEqual({ pairs: [], opaque: true });
  });
});

describe("report-only and enforce modes", () => {
  function withPackage(source: string, capabilities: unknown[], body: (dir: string) => void): void {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ca-dev-"));
    try {
      fs.writeFileSync(path.join(dir, "a.ts"), source);
      fs.writeFileSync(
        path.join(dir, "required_capabilities.json"),
        JSON.stringify({ version: 1, package: "typescript/dev", capabilities }),
      );
      body(dir);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }

  it("shows report-only findings as not passed and keeps the exit status", () => {
    withPackage("new AudioContext(); // nolint\n", [], (dir) => {
      const result = analyzePackage(dir, { strict: true });
      expect(result.ok).toBe(true);
      expect(result.deviceFindings?.length).toBe(1);
      const text = formatReportText(result);
      expect(text).toContain("[NOT PASSED] audio:write");
      expect(text).toContain("Verdict: NOT PASSED (report-only");
      const json = JSON.parse(formatReportJson(result));
      expect([json.ok, json.passed, json.enforcedPassed]).toEqual([true, false, true]);
      expect(runCli([dir])).toBe(0);
      expect(runCli([dir, "--device-mode", "report"])).toBe(0);
      expect(runCli([dir, "--device-mode", "enforce"])).toBe(1);
      expect(runCli([dir, "--device-mode", "bogus"])).toBe(2);
      expect(() => analyzePackage(dir, { deviceMode: "off" as never })).toThrow("deviceMode");
    });
  });

  it("fails on pairs and UNRESOLVED when enforcing", () => {
    withPackage("new AudioContext(); navigator[x];\n", [], (dir) => {
      const result = analyzePackage(dir, { deviceMode: "enforce" });
      expect(result.ok).toBe(false);
      expect(result.deviceFindings?.length).toBe(0);
      expect(result.violations.join("\n")).toContain("'audio:write'");
      expect(result.violations.join("\n")).toContain("[UNRESOLVED]");
    });
  });

  it("lets a declared pair or store cover its findings", () => {
    const declared = [
      { category: "audio", action: "write", target: "default", justification: "plays" },
      { category: "fs", action: "read", target: "web-storage:progress", justification: "reads" },
    ];
    withPackage("new AudioContext(); localStorage.getItem('p');\n", declared, (dir) => {
      const result = analyzePackage(dir, { deviceMode: "enforce" });
      expect(result.ok).toBe(true);
      expect(formatReportText(analyzePackage(dir))).toContain("Verdict: PASS");
    });
    withPackage("localStorage.setItem('p', 'x');\n", declared, (dir) => {
      expect(analyzePackage(dir, { deviceMode: "enforce" }).ok).toBe(false);
    });
  });
});
