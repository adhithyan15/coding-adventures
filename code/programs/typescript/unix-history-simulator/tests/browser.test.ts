// @vitest-environment jsdom
// jsdom runs markup scripts and on* handlers under vitest's default
// (runScripts: "dangerously") and is no sandbox; turn that off.
// @vitest-environment-options {"runScripts": "outside-only"}
import { expect, it, vi } from "vitest";
import html from "../index.html?raw";
import profilesFixture from "../../../../specs/fixtures/os-architecture-v1/profiles.json";

async function mountWorkbench() {
  vi.resetModules();
  document.documentElement.innerHTML = html;
  await import("../src/index.js");
}

function click(selector: string) {
  document.querySelector<HTMLButtonElement>(selector)!.click();
}

function text(selector: string): string | null {
  return document.querySelector(selector)!.textContent;
}

it("preserves the Unix command, syscall, console and descriptor controls", async () => {
  await mountWorkbench();

  click("#step");
  expect(text("#trace")).toContain("open(/hello)");
  expect(text("#descriptors")).toContain("fd 0 · inode 2 · offset 0");
  click("#step");
  expect(text("#output")).toBe("Hello, U");
  expect(text("#descriptors")).toContain("offset 8");
  click("#run");
  expect(text("#output")).toBe("Hello, Unix!\n");
  expect(text("#trace")).toContain("EOF · 0 bytes");
  expect(text("#trace")).toContain("close(0)");
  expect(text("#descriptors")).toBe("None");

  click('[data-command="ls /etc"]');
  click("#run");
  expect(text("#output")).toBe("notes\n");

  const command = document.querySelector<HTMLInputElement>("#command")!;
  command.value = "cat /<strong>";
  click('#command-form button[type="submit"]');
  click("#run");
  expect(text("#output")).toBe("error: ENOENT\n");
  expect(document.querySelector("#trace strong")).toBeNull();

  click("#reset");
  expect(text("#status")).toBe("Idle");
  expect(text("#trace")).toBe("");
  expect(text("#output")).toBe("");
});

it("advances live OS and RV32I state independently from the Unix session", async () => {
  await mountWorkbench();

  expect(text("#profile-tick")).toBe("0");
  expect(text("#cpu-count")).toBe("0");
  expect(text("#cpu-pc")).toBe("0x0100");
  expect(text("#cpu-registers")).toContain("R1 · 00000000");

  click("#cpu-step");
  expect(text("#cpu-count")).toBe("1");
  expect(text("#cpu-pc")).toBe("0x0104");
  expect(text("#cpu-history")).toContain("lbu");
  expect(text("#cpu-registers")).toContain("R1 · 00000000");
  expect(text("#profile-tick")).toBe("0");
  expect(text("#trace")).toBe("");

  click("#profile-queue");
  expect(text("#profile-pending")).toBe("2");
  click("#profile-step");
  expect(text("#profile-tick")).toBe("1");
  expect(text("#profile-events")).toContain("job.accepted");
  expect(text("#profile-pending")).toBe("1");
  expect(text("#cpu-count")).toBe("1");

  click("#step");
  expect(text("#trace")).toContain("open(/hello)");
  expect(text("#descriptors")).toContain("fd 0 · inode 2 · offset 0");
  expect(text("#profile-tick")).toBe("1");
  expect(text("#cpu-count")).toBe("1");

  click("#profile-run");
  expect(text("#profile-tick")).toBe("9");
  expect(text("#profile-state")).toContain('"completed": [');
  expect(text("#profile-state")).toContain("archive");
  click("#cpu-run");
  expect(text("#cpu-count")).toBe("11");
  expect(text("#cpu-status")).toBe("Halted");
  expect(text("#cpu-console")).toBe("OK\n");
  expect(text("#cpu-effects")).toContain("console.byte-written");
  expect(text("#cpu-effects")).toContain("0xff00");

  click("#cpu-reset");
  expect(text("#cpu-count")).toBe("0");
  expect(text("#profile-tick")).toBe("9");
  expect(text("#descriptors")).toContain("fd 0 · inode 2 · offset 0");

  const profile = document.querySelector<HTMLSelectElement>("#profile-kind")!;
  profile.value = "scheduler";
  profile.dispatchEvent(new Event("change"));
  expect(text("#profile-tick")).toBe("0");
  click("#profile-queue");
  click("#profile-run");
  expect(text("#profile-tick")).toBe("8");
  expect(text("#profile-state")).toContain("worker");
  expect(text("#profile-events")).toContain("ipc.denied");
  expect(text("#profile-events")).toContain("ipc.enqueued");
  expect(text("#cpu-count")).toBe("0");

  click("#reset");
  expect(text("#trace")).toBe("");
  expect(text("#descriptors")).toBe("None");
  expect(text("#profile-tick")).toBe("8");
  expect(text("#cpu-count")).toBe("0");
});

it("plays both canonical HOS03 profiles to their budgeted end and treats fixture outputs as assertions", async () => {
  await mountWorkbench();

  const selector = document.querySelector<HTMLSelectElement>("#profile-kind")!;
  for (const fixtureCase of profilesFixture.cases) {
    selector.value = fixtureCase.profile === "synthetic-protected-message-scheduler-v1" ? "scheduler" : "batch";
    selector.dispatchEvent(new Event("change"));
    click("#profile-load-fixture");

    expect(text("#profile-tick")).toBe("0");
    expect(text("#profile-pending")).toBe(String(fixtureCase.stimuli.length));
    click("#profile-step");
    expect(text("#profile-tick")).toBe("1");
    expect(text("#profile-pending")).toBe(String(fixtureCase.stimuli.length - 1));

    click("#profile-run");
    expect(text("#profile-tick")).toBe(String(fixtureCase.expectedTick));
    expect(JSON.parse(text("#profile-state")!)).toEqual(fixtureCase.expectedState);
    const actualEvents = Array.from(document.querySelectorAll<HTMLElement>("#profile-events li"), item => JSON.parse(item.dataset.event!));
    expect(actualEvents).toEqual(fixtureCase.expectedEffects);
    expect(document.querySelector<HTMLButtonElement>("#profile-step")!.disabled).toBe(true);
    expect(document.querySelector<HTMLButtonElement>("#profile-run")!.disabled).toBe(true);

    selector.value = selector.value === "batch" ? "scheduler" : "batch";
    selector.dispatchEvent(new Event("change"));
    expect(text("#profile-tick")).toBe("0");
    expect(text("#profile-pending")).toBe("0");
    expect(document.querySelector<HTMLButtonElement>("#profile-step")!.disabled).toBe(false);
    click("#profile-step");
    expect(text("#profile-tick")).toBe("1");

    click("#profile-reset");
    expect(text("#profile-tick")).toBe("0");
    expect(text("#profile-pending")).toBe("0");
    expect(document.querySelector<HTMLButtonElement>("#profile-step")!.disabled).toBe(false);
    click("#profile-step");
    expect(text("#profile-tick")).toBe("1");
    expect(text("#cpu-count")).toBe("0");
    expect(text("#trace")).toBe("");
  }
});

it("runs the optional staged Core from live cycle snapshots without coupling the existing modes", async () => {
  await mountWorkbench();

  const mode = document.querySelector<HTMLSelectElement>("#cpu-execution-mode")!;
  expect(mode.value).toBe("board");
  expect(document.querySelector<HTMLElement>("#core-cycle-panel")!.hidden).toBe(true);
  expect(text("#cpu-count")).toBe("0");
  expect(text("#profile-tick")).toBe("0");

  mode.value = "staged-core";
  mode.dispatchEvent(new Event("change"));
  expect(document.querySelector<HTMLElement>("#core-cycle-panel")!.hidden).toBe(false);
  expect(document.querySelector<HTMLElement>("#cpu-instruction-panel")!.hidden).toBe(true);
  expect(text("#core-cycle")).toBe("0");
  expect(text("#core-next-fetch-pc")).toBe("0x0000");

  click("#core-step");
  expect(text("#core-cycle")).toBe("1");
  expect(text("#core-next-fetch-pc")).toBe("0x0004");
  expect(text("#core-stages")).toContain("IF");
  expect(text("#core-stages")).toContain("fetched");
  expect(text("#core-retirements")).toBe("");
  expect(text("#cpu-count")).toBe("0");
  expect(text("#profile-tick")).toBe("0");
  expect(text("#trace")).toBe("");

  click("#core-step");
  expect(text("#core-cycle")).toBe("2");
  expect(text("#core-next-fetch-pc")).toBe("0x0008");
  expect(text("#core-stages")).toContain("ID · 0x0000 · addi");

  click("#core-run");
  const completedCycles = Number(text("#core-cycle"));
  const completedRetirements = text("#core-retirements");
  expect(completedCycles).toBeGreaterThan(1);
  expect(completedCycles).toBeLessThanOrEqual(100);
  expect(text("#core-status")).toBe("Halted");
  expect(Number(text("#core-stall-count"))).toBeGreaterThan(0);
  expect(Number(text("#core-flush-count"))).toBeGreaterThan(0);
  expect(text("#core-forwarding")).toContain("EX");
  expect(text("#core-forwarding")).toContain("MEM");
  expect(completedRetirements).toContain("0x0000");
  expect(completedRetirements).toContain("0x0024");
  expect(completedRetirements).not.toContain("0x001c");
  expect(text("#core-registers")).toContain("x4 · 00000001");
  expect(text("#core-registers")).toContain("x5 · 00000000");
  expect(text("#core-memory")).toContain("128 · 00000000");
  expect(text("#cpu-count")).toBe("0");
  expect(text("#profile-tick")).toBe("0");
  expect(text("#trace")).toBe("");

  mode.value = "board";
  mode.dispatchEvent(new Event("change"));
  expect(document.querySelector<HTMLElement>("#cpu-instruction-panel")!.hidden).toBe(false);
  click("#cpu-step");
  expect(text("#cpu-count")).toBe("1");
  expect(text("#core-cycle")).toBe(String(completedCycles));
  expect(text("#core-retirements")).toBe(completedRetirements);

  mode.value = "staged-core";
  mode.dispatchEvent(new Event("change"));
  click("#core-reset");
  expect(text("#core-cycle")).toBe("0");
  expect(text("#core-status")).toBe("Ready");
  expect(text("#cpu-count")).toBe("1");
  click("#core-run");
  expect(text("#core-cycle")).toBe(String(completedCycles));
  expect(text("#core-retirements")).toBe(completedRetirements);
  expect(text("#cpu-count")).toBe("1");
});


it("runs both D07 register-only topologies from live Core snapshots", async () => {
  await mountWorkbench();

  const mode = document.querySelector<HTMLSelectElement>("#cpu-execution-mode")!;
  mode.value = "staged-core";
  mode.dispatchEvent(new Event("change"));
  const layout = document.querySelector<HTMLSelectElement>("#core-layout")!;
  const cases = [
    {
      layout: "d07-four-stage",
      cycles: 6,
      retirementCycles: [4, 5, 6],
      stages: ["IF", "ID", "EX", "WB"],
      absent: "MEM",
    },
    {
      layout: "d07-five-stage",
      cycles: 7,
      retirementCycles: [5, 6, 7],
      stages: ["IF", "ID", "EX", "MEM", "WB"],
      absent: "IFBUF",
    },
  ];

  for (const testCase of cases) {
    layout.value = testCase.layout;
    layout.dispatchEvent(new Event("change"));
    expect(text("#core-cycle")).toBe("0");
    expect(text("#core-description")).toContain("D07 register-only program");

    click("#core-step");
    expect(text("#core-cycle")).toBe("1");
    expect(text("#core-stages")).toContain("0x0000");
    for (const stage of testCase.stages) expect(text("#core-stages")).toContain(stage);
    expect(text("#core-stages")).not.toContain(testCase.absent);

    click("#core-run");
    expect(text("#core-status")).toBe("Halted");
    expect(text("#core-cycle")).toBe(String(testCase.cycles));
    expect(text("#core-stall-count")).toBe("0");
    expect(text("#core-flush-count")).toBe("0");
    const retirements = text("#core-retirements")!;
    expect(retirements).toContain(`Cycle ${testCase.retirementCycles[0]} · 0x0000`);
    expect(retirements).toContain(`Cycle ${testCase.retirementCycles[1]} · 0x0004`);
    expect(retirements).toContain(`Cycle ${testCase.retirementCycles[2]} · 0x0008`);
    expect(text("#core-registers")).toContain("x0 · 00000000");
    expect(text("#core-registers")).toContain("x1 · 00000007");
    expect(text("#core-registers")).toContain("x2 · 0000000b");
    expect(text("#core-memory")).toContain("No data-memory marker");

    click("#core-reset");
    expect(text("#core-cycle")).toBe("0");
    expect(text("#core-status")).toBe("Ready");
    click("#core-run");
    expect(text("#core-cycle")).toBe(String(testCase.cycles));
    expect(text("#core-retirements")).toBe(retirements);
  }
});

// Negative control for `runScripts: "outside-only"`: markup must stay inert.
// Under vitest's default ("dangerously") each of these three routes runs and
// writes its name into a data attribute. See
// lessons.d/vitest-runs-markup-scripts-in-jsdom-unless-runscripts-is-outside-only-undefined.md
it("does not run script that arrives as markup", () => {
  const host = document.createElement("div");
  document.body.append(host);
  const mark = (name: string) =>
    `document.documentElement.dataset.ran = (document.documentElement.dataset.ran || "") + "${name},"`;
  host.innerHTML = `<img src="x" onerror='${mark("img")}'><button onclick='${mark("click")}'>b</button>`;
  host.querySelector("img")!.dispatchEvent(new Event("error"));
  host.querySelector("button")!.click();
  const script = document.createElement("script");
  script.textContent = mark("script");
  host.append(script);
  expect(document.documentElement.dataset.ran).toBeUndefined();
  host.remove();
});
