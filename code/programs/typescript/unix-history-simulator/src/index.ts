import "./style.css";
import { Session, type SyscallEvent } from "@coding-adventures/unix-history-simulator";
import { Machine, type Profile, type Stimulus } from "@coding-adventures/os-architecture-simulator";
import { BatchMonitorProfile, ProtectedMessageSchedulerProfile } from "@coding-adventures/os-architecture-simulator/profiles";
import { BOARD_CONFIGS } from "@coding-adventures/os-architecture-simulator/board";
import { RiscVBoardMachine } from "@coding-adventures/os-architecture-simulator/riscv-adapter";
import { Core, simpleConfig, type CoreConfig } from "@coding-adventures/core";
import { RiscVCoreAdapter } from "@coding-adventures/riscv-core-adapter";
import d05Input from "../../../../specs/fixtures/go-riscv-d05-v1/input.json";
import topologyInput from "../../../../specs/fixtures/rv32i-topology-v1/input.json";
import profilesFixture from "../../../../specs/fixtures/os-architecture-v1/profiles.json";

const session = new Session();
const form = document.querySelector<HTMLFormElement>("#command-form")!;
const command = document.querySelector<HTMLInputElement>("#command")!;
const output = document.querySelector("#output")!;
const prompt = document.querySelector("#prompt")!;
const trace = document.querySelector("#trace")!;
const emptyTrace = document.querySelector<HTMLElement>("#trace-empty")!;
const descriptors = document.querySelector("#descriptors")!;
const status = document.querySelector("#status")!;
const unixStep = document.querySelector<HTMLButtonElement>("#step")!;
const unixRun = document.querySelector<HTMLButtonElement>("#run")!;
let loadedCommand = "";

type ProfileChoice = "batch" | "scheduler";
const profileSelect = document.querySelector<HTMLSelectElement>("#profile-kind")!;
const profileDescription = document.querySelector<HTMLElement>("#profile-description")!;
const profileTick = document.querySelector<HTMLElement>("#profile-tick")!;
const profilePending = document.querySelector<HTMLElement>("#profile-pending")!;
const profileState = document.querySelector<HTMLElement>("#profile-state")!;
const profileEvents = document.querySelector<HTMLOListElement>("#profile-events")!;
const profileEmpty = document.querySelector<HTMLElement>("#profile-empty")!;
const profileStatus = document.querySelector<HTMLElement>("#profile-status")!;
let profileMachine = new Machine(createProfile(profileSelect.value as ProfileChoice));
let profilePlaybackLimit: number | null = null;

const boardSelect = document.querySelector<HTMLSelectElement>("#cpu-board")!;
const cpuMap = document.querySelector<HTMLElement>("#cpu-map")!;
const cpuCount = document.querySelector<HTMLElement>("#cpu-count")!;
const cpuPc = document.querySelector<HTMLElement>("#cpu-pc")!;
const cpuBudget = document.querySelector<HTMLElement>("#cpu-budget")!;
const cpuStatus = document.querySelector<HTMLElement>("#cpu-status")!;
const cpuRegisters = document.querySelector<HTMLElement>("#cpu-registers")!;
const cpuHistory = document.querySelector<HTMLOListElement>("#cpu-history")!;
const cpuConsole = document.querySelector<HTMLElement>("#cpu-console")!;
const cpuConsoleBytes = document.querySelector<HTMLElement>("#cpu-console-bytes")!;
const cpuEffects = document.querySelector<HTMLOListElement>("#cpu-effects")!;
const cpuEffectsEmpty = document.querySelector<HTMLElement>("#cpu-effects-empty")!;
const cpuStep = document.querySelector<HTMLButtonElement>("#cpu-step")!;
const cpuRun = document.querySelector<HTMLButtonElement>("#cpu-run")!;
let cpuMachine = new RiscVBoardMachine(BOARD_CONFIGS[0]!);

type CoreSnapshot = ReturnType<Core["step"]>;
type CoreToken = CoreSnapshot["stages"][string];
type CoreRetirement = { cycle: number; pc: number; opcode: string; raw: number };
type CoreForwarding = {
  cycle: number;
  pc: number;
  operand: string;
  register: number;
  sourceStage: string;
  value: number;
};
type CoreCycleSession = {
  core: Core;
  snapshots: CoreSnapshot[];
  retirements: CoreRetirement[];
  forwardings: CoreForwarding[];
  stages: { name: string }[];
  maxCycles: number;
  memoryMarkerAddress: number | null;
};
const coreMode = document.querySelector<HTMLSelectElement>("#cpu-execution-mode")!;
const coreLayout = document.querySelector<HTMLSelectElement>("#core-layout")!;
const cpuInstructionPanel = document.querySelector<HTMLElement>("#cpu-instruction-panel")!;
const corePanel = document.querySelector<HTMLElement>("#core-cycle-panel")!;
const coreCycle = document.querySelector<HTMLElement>("#core-cycle")!;
const coreNextFetchPc = document.querySelector<HTMLElement>("#core-next-fetch-pc")!;
const coreStallCount = document.querySelector<HTMLElement>("#core-stall-count")!;
const coreFlushCount = document.querySelector<HTMLElement>("#core-flush-count")!;
const coreCycleFlags = document.querySelector<HTMLElement>("#core-cycle-flags")!;
const coreStatus = document.querySelector<HTMLElement>("#core-status")!;
const coreDescription = document.querySelector<HTMLElement>("#core-description")!;
const coreStageList = document.querySelector<HTMLOListElement>("#core-stages")!;
const coreRetirementList = document.querySelector<HTMLOListElement>("#core-retirements")!;
const coreRetirementsEmpty = document.querySelector<HTMLElement>("#core-retirements-empty")!;
const coreForwardingList = document.querySelector<HTMLOListElement>("#core-forwarding")!;
const coreForwardingEmpty = document.querySelector<HTMLElement>("#core-forwarding-empty")!;
const coreRegisters = document.querySelector<HTMLElement>("#core-registers")!;
const coreMemory = document.querySelector<HTMLElement>("#core-memory")!;
const coreStep = document.querySelector<HTMLButtonElement>("#core-step")!;
const coreRun = document.querySelector<HTMLButtonElement>("#core-run")!;

function bytesFromHex(programHex: string): Uint8Array {
  if (!/^(?:[0-9a-fA-F]{2})+$/.test(programHex)) {
    throw new Error("RV32I fixture program_bytes_hex must contain complete bytes");
  }
  return Uint8Array.from(
    Array.from({ length: programHex.length / 2 }, (_, i) => Number.parseInt(programHex.slice(i * 2, i * 2 + 2), 16)),
  );
}

type CoreStageCategory = CoreConfig["pipeline"]["stages"][number]["category"];

function stageCategory(value: string): CoreStageCategory {
  const categories: Record<string, CoreStageCategory> = {
    fetch: "fetch" as CoreStageCategory,
    decode: "decode" as CoreStageCategory,
    execute: "execute" as CoreStageCategory,
    memory: "memory" as CoreStageCategory,
    writeback: "writeback" as CoreStageCategory,
  };
  const category = categories[value];
  if (category === undefined) throw new Error(`unsupported Core stage category: ${value}`);
  return category;
}

function createCoreCycleSession(layout = coreLayout.value): CoreCycleSession {
  const config = simpleConfig();
  config.registerFile = { count: 32, width: 32, zeroRegister: true };
  let program: Uint8Array;
  let maxCycles: number;
  let memoryMarkerAddress: number | null = 128;
  let entryPc = 0;
  const topology = layout === "d05"
    ? undefined
    : topologyInput.topologies.find(({ id }) => id === (
      layout === "d07-four-stage" ? "register-only-four-stage" : "classic-five-stage"
    ));
  if (layout !== "d05" && !topology) throw new Error(`unsupported Core layout: ${layout}`);

  if (topology) {
    program = bytesFromHex(topologyInput.program_bytes_hex);
    config.pipeline = {
      stages: topology.stages.map(({ name, category }) => ({ name, description: name, category: stageCategory(category) })),
      executionWidth: topology.execution_width,
    };
    config.hazardDetection = topologyInput.core_configuration.hazard_detection;
    config.memorySize = topologyInput.ram_bytes;
    maxCycles = topologyInput.max_cycles;
    entryPc = topologyInput.entry_pc;
    memoryMarkerAddress = null;
  } else {
    program = bytesFromHex(d05Input.program_bytes_hex);
    config.memorySize = d05Input.ram_bytes;
    maxCycles = d05Input.max_cycles;
  }

  const core = Core.create(config, new RiscVCoreAdapter(program.length, config.memorySize));
  core.loadProgram(program, entryPc);
  if (topology) {
    topologyInput.initial_registers.forEach((value, index) => core.writeRegister(index, value));
  } else {
    for (const word of d05Input.initial_memory_words) {
      core.memoryController().writeWord(word.address, word.value);
    }
  }
  const stages = config.pipeline.stages.map(({ name }) => ({ name }));
  return { core, snapshots: [], retirements: [], forwardings: [], stages, maxCycles, memoryMarkerAddress };
}

let coreSession = createCoreCycleSession();

function createProfile(choice: ProfileChoice): Profile {
  return choice === "scheduler" ? new ProtectedMessageSchedulerProfile() : new BatchMonitorProfile();
}

function sampleStimuli(choice: ProfileChoice): Stimulus[] {
  if (choice === "scheduler") {
    return [
      { kind: "task.create", data: { id: "worker", quantum: "2" } },
      { kind: "task.create", data: { id: "client", quantum: "1" } },
      { kind: "message.send", data: { to: "worker", capability: "wrong", body: "denied" } },
      { kind: "message.send", data: { to: "worker", capability: "cap:worker", body: "ping" } },
    ];
  }
  return [
    { kind: "job.submit", data: { id: "compile", serviceTicks: "2" } },
    { kind: "job.submit", data: { id: "archive", serviceTicks: "1" } },
  ];
}

function describe(event: SyscallEvent): [string, string] {
  const arg = "path" in event ? event.path : String(event.fd);
  const call = `${event.call}(${arg})`;
  if ("error" in event && event.error) return [call, event.error];
  switch (event.call) {
    case "open":
      if ("inode" in event) return [call, `inode ${event.inode}, descriptor ${event.fd}, offset 0`];
      break;
    case "read":
      if ("bytes" in event) {
        const count = event.bytes === 0 ? "EOF · 0 bytes" : `${event.bytes} bytes`;
        return [call, `${count} · offset ${event.offset} to ${event.nextOffset}`];
      }
      break;
    case "close":
      return [call, "descriptor released"];
    case "list":
      if ("names" in event) return [call, `directory inode ${event.inode} · ${event.names.length} entries`];
      break;
  }
  return [call, ""];
}

function renderUnix() {
  prompt.textContent = loadedCommand ? `$ ${loadedCommand}` : "$";
  output.textContent = session.output;
  trace.replaceChildren(...session.events.map(event => {
    const item = document.createElement("li");
    const [call, detail] = describe(event);
    const label = document.createElement("code");
    label.textContent = call;
    const explanation = document.createElement("span");
    explanation.textContent = detail;
    item.append(label, explanation);
    return item;
  }));
  emptyTrace.hidden = session.events.length !== 0;
  emptyTrace.textContent = session.busy ? "Step to see the next kernel operation." : "No kernel operations to show.";
  descriptors.replaceChildren();
  session.kernel.descriptors.forEach((entry, fd) => {
    if (!entry) return;
    const item = document.createElement("li");
    item.textContent = `fd ${fd} · inode ${entry.inode} · offset ${entry.offset}`;
    descriptors.append(item);
  });
  if (!descriptors.childElementCount) {
    const item = document.createElement("li");
    item.textContent = "None";
    descriptors.append(item);
  }
  unixStep.disabled = unixRun.disabled = !session.busy;
  status.textContent = session.busy ? "Ready to step" : loadedCommand ? "Complete" : "Idle";
}

function renderProfile() {
  const snapshot = profileMachine.snapshot();
  profileTick.textContent = String(snapshot.tick);
  profilePending.textContent = String(snapshot.pending.length);
  profileState.textContent = JSON.stringify(snapshot.state, null, 2);
  profileEvents.replaceChildren(...profileMachine.events.map(event => {
    const item = document.createElement("li");
    item.dataset.event = JSON.stringify(event);
    item.textContent = `${event.tick} · ${event.kind} · ${JSON.stringify(event.data)}`;
    return item;
  }));
  profileEmpty.hidden = profileMachine.events.length > 0;
  const playbackComplete = profilePlaybackLimit !== null && snapshot.tick >= profilePlaybackLimit;
  profileStatus.textContent = playbackComplete
    ? `Fixture complete · tick ${snapshot.tick}`
    : `Tick ${snapshot.tick} · ${snapshot.pending.length} pending`;
  document.querySelector<HTMLButtonElement>("#profile-step")!.disabled = playbackComplete;
  document.querySelector<HTMLButtonElement>("#profile-run")!.disabled = playbackComplete;
  profileDescription.textContent = profileSelect.value === "scheduler"
    ? "Queue tasks and capability-checked messages, then advance policy transitions."
    : "Queue two batch jobs, then advance policy transitions.";
}

function selectedBoard() {
  return BOARD_CONFIGS.find(board => board.id === boardSelect.value) ?? BOARD_CONFIGS[0]!;
}

function resetCpu() {
  cpuMachine = new RiscVBoardMachine(selectedBoard());
  renderCpu();
}

function formatAddress(value: string | undefined): string {
  const address = Number(value);
  return Number.isSafeInteger(address) && address >= 0 ? `0x${address.toString(16).padStart(4, "0")}` : "unknown address";
}

function renderCpu() {
  const snapshot = cpuMachine.snapshot();
  const board = snapshot.board;
  cpuMap.textContent = `RAM [0x0100, ${formatAddress(String(board.ramEnd))}) · console MMIO: ${formatAddress(String(board.consoleAddress))}`;
  cpuCount.textContent = String(snapshot.cycles);
  cpuPc.textContent = formatAddress(String(snapshot.pc));
  cpuBudget.textContent = String(snapshot.budget);
  cpuStatus.textContent = snapshot.halted ? "Halted" : snapshot.cycles === 0 ? "Ready" : "Running";
  cpuStep.disabled = cpuRun.disabled = snapshot.halted;
  cpuRegisters.replaceChildren(...Object.entries(snapshot.registers).map(([name, value]) => {
    const item = document.createElement("span");
    item.setAttribute("role", "listitem");
    item.textContent = `${name} · ${value.toString(16).padStart(8, "0")}`;
    return item;
  }));
  cpuHistory.replaceChildren(...snapshot.instructions.map((mnemonic, index) => {
    const item = document.createElement("li");
    item.textContent = `${String(index + 1).padStart(2, "0")} · ${mnemonic}`;
    return item;
  }));
  cpuConsole.textContent = snapshot.consoleText || "(empty)";
  cpuConsoleBytes.textContent = snapshot.consoleBytes.length > 0
    ? `Bytes: ${snapshot.consoleBytes.map(byte => `0x${byte.toString(16).padStart(2, "0")}`).join(" ")}`
    : "Bytes: none";
  cpuEffects.replaceChildren(...snapshot.deviceEffects.map(effect => {
    const item = document.createElement("li");
    item.textContent = `${effect.kind} · byte ${effect.data.byte} · ${formatAddress(effect.data.address)} · ${effect.data.region}`;
    return item;
  }));
  cpuEffectsEmpty.hidden = snapshot.deviceEffects.length > 0;
}

function describeCoreToken(token: CoreToken | undefined): string {
  if (!token) return "empty";
  if (token.isBubble) return "bubble";
  if (token.opcode === "PAD") return "padding · not a guest instruction";
  const instruction = token.opcode || `fetched 0x${(token.rawInstruction >>> 0).toString(16).padStart(8, "0")}`;
  return `${formatAddress(String(token.pc))} · ${instruction}`;
}

function renderCoreCycle() {
  const current = coreSession.snapshots.at(-1);
  const core = coreSession.core;
  coreDescription.textContent = coreLayout.value === "d05"
    ? "Five-stage teaching Core running the bounded D05 program."
    : `D07 register-only program running the ${coreLayout.value === "d07-four-stage" ? "four-stage" : "five-stage"} topology.`;
  const cycleCount = core.cycle();
  const stats = core.stats();
  coreCycle.textContent = String(cycleCount);
  coreNextFetchPc.textContent = formatAddress(String(current?.pc ?? 0));
  coreStallCount.textContent = String(stats.stallCount);
  coreFlushCount.textContent = String(stats.flushCount);
  coreStatus.textContent = core.isHalted()
    ? "Halted"
    : cycleCount >= coreSession.maxCycles
      ? "Cycle limit reached"
      : cycleCount === 0
        ? "Ready"
        : "Running";
  coreStep.disabled = coreRun.disabled = core.isHalted() || cycleCount >= coreSession.maxCycles;
  coreCycleFlags.textContent = current
    ? `Cycle ${current.cycle} · ${current.stalled ? "stalled" : "not stalled"} · ${current.flushing ? "flushed" : "not flushed"}`
    : "No cycle has run.";

  coreStageList.replaceChildren(...coreSession.stages.map(stage => {
    const item = document.createElement("li");
    const token = current?.stages[stage.name];
    item.setAttribute("aria-label", `${stage.name} stage: ${describeCoreToken(token)}`);
    item.textContent = `${stage.name} · ${describeCoreToken(token)}`;
    return item;
  }));

  coreRetirementList.replaceChildren(...coreSession.retirements.map(retirement => {
    const item = document.createElement("li");
    item.dataset.pc = String(retirement.pc);
    item.textContent = `Cycle ${retirement.cycle} · ${formatAddress(String(retirement.pc))} · ${retirement.opcode} · 0x${(retirement.raw >>> 0).toString(16).padStart(8, "0")}`;
    return item;
  }));
  coreRetirementsEmpty.hidden = coreSession.retirements.length > 0;

  coreForwardingList.replaceChildren(...coreSession.forwardings.map(forwarding => {
    const item = document.createElement("li");
    item.textContent = `Cycle ${forwarding.cycle} · ${formatAddress(String(forwarding.pc))} · ${forwarding.operand} x${forwarding.register} ← ${forwarding.sourceStage} · 0x${(forwarding.value >>> 0).toString(16).padStart(8, "0")}`;
    return item;
  }));
  coreForwardingEmpty.hidden = coreSession.forwardings.length > 0;

  coreRegisters.replaceChildren(...Array.from({ length: 32 }, (_, index) => {
    const item = document.createElement("span");
    item.setAttribute("role", "listitem");
    item.textContent = `x${index} · ${(core.readRegister(index) >>> 0).toString(16).padStart(8, "0")}`;
    return item;
  }));
  const marker = coreSession.memoryMarkerAddress;
  if (marker === null) {
    coreMemory.textContent = "No data-memory marker for this register-only program.";
    coreMemory.setAttribute("aria-label", "No data-memory marker for the register-only program");
  } else {
    coreMemory.textContent = `${marker} · ${(core.memoryController().readWord(marker) >>> 0).toString(16).padStart(8, "0")}`;
    coreMemory.setAttribute("aria-label", `Live Core RAM at byte address ${marker}`);
  }
}

function stepCoreCycle() {
  if (coreSession.core.isHalted() || coreSession.core.cycle() >= coreSession.maxCycles) return;
  const snapshot = coreSession.core.step();
  coreSession.snapshots.push(snapshot);
  const writeback = snapshot.stages.WB;
  if (writeback && !writeback.isBubble && writeback.opcode !== "PAD") {
    coreSession.retirements.push({
      cycle: snapshot.cycle,
      pc: writeback.pc,
      opcode: writeback.opcode,
      raw: writeback.rawInstruction,
    });
  }
  const execute = snapshot.stages.EX;
  if (execute && !execute.isBubble) {
    for (const bypass of execute.forwardedOperands ?? []) {
      coreSession.forwardings.push({ cycle: snapshot.cycle, pc: execute.pc, ...bypass });
    }
  }
  renderCoreCycle();
}

function runCoreToBound() {
  while (!coreSession.core.isHalted() && coreSession.core.cycle() < coreSession.maxCycles) {
    stepCoreCycle();
  }
}

function resetCoreCycles() {
  coreSession = createCoreCycleSession();
  renderCoreCycle();
}

function renderCpuMode() {
  const stagedCore = coreMode.value === "staged-core";
  cpuInstructionPanel.hidden = stagedCore;
  corePanel.hidden = !stagedCore;
  if (stagedCore) renderCoreCycle();
}

function load(text: string) {
  session.reset();
  loadedCommand = text.trim();
  command.value = text;
  session.submit(text);
  renderUnix();
}

form.addEventListener("submit", event => {
  event.preventDefault();
  load(command.value);
});
document.querySelectorAll<HTMLButtonElement>("[data-command]").forEach(button => {
  button.addEventListener("click", () => load(button.dataset.command!));
});
unixStep.addEventListener("click", () => { session.step(); renderUnix(); });
unixRun.addEventListener("click", () => { session.run(); renderUnix(); });
document.querySelector("#reset")!.addEventListener("click", () => {
  session.reset();
  loadedCommand = "";
  renderUnix();
});

document.querySelector<HTMLButtonElement>("#profile-queue")!.addEventListener("click", () => {
  if (profilePlaybackLimit !== null) {
    profileMachine = new Machine(createProfile(profileSelect.value as ProfileChoice));
  }
  profilePlaybackLimit = null;
  sampleStimuli(profileSelect.value as ProfileChoice).forEach(stimulus => profileMachine.inject(stimulus));
  renderProfile();
});
document.querySelector<HTMLButtonElement>("#profile-step")!.addEventListener("click", () => {
  if (profilePlaybackLimit !== null && profileMachine.tick >= profilePlaybackLimit) return;
  profileMachine.step();
  renderProfile();
});
document.querySelector<HTMLButtonElement>("#profile-run")!.addEventListener("click", () => {
  const remaining = profilePlaybackLimit === null ? 8 : Math.max(0, profilePlaybackLimit - profileMachine.tick);
  profileMachine.run(remaining);
  renderProfile();
});
document.querySelector<HTMLButtonElement>("#profile-load-fixture")!.addEventListener("click", () => {
  const profileId = profileSelect.value === "scheduler"
    ? "synthetic-protected-message-scheduler-v1"
    : "synthetic-batch-monitor-v1";
  const fixtureCase = profilesFixture.cases.find(testCase => testCase.profile === profileId);
  if (!fixtureCase) throw new Error(`canonical profile fixture is missing ${profileId}`);
  profileMachine = new Machine(createProfile(profileSelect.value as ProfileChoice));
  fixtureCase.stimuli.forEach(stimulus => profileMachine.inject(stimulus as Stimulus));
  profilePlaybackLimit = fixtureCase.budgets.reduce((total, budget) => total + budget, 0);
  renderProfile();
});
document.querySelector<HTMLButtonElement>("#profile-reset")!.addEventListener("click", () => {
  profilePlaybackLimit = null;
  profileMachine = new Machine(createProfile(profileSelect.value as ProfileChoice));
  renderProfile();
});
profileSelect.addEventListener("change", () => {
  profilePlaybackLimit = null;
  profileMachine = new Machine(createProfile(profileSelect.value as ProfileChoice));
  renderProfile();
});

BOARD_CONFIGS.forEach(board => {
  const option = document.createElement("option");
  option.value = board.id;
  option.textContent = board.id.replaceAll("-", " ");
  boardSelect.append(option);
});
boardSelect.value = BOARD_CONFIGS[0]!.id;
boardSelect.addEventListener("change", resetCpu);
cpuStep.addEventListener("click", () => { cpuMachine.step(); renderCpu(); });
cpuRun.addEventListener("click", () => { cpuMachine.run(16); renderCpu(); });
document.querySelector<HTMLButtonElement>("#cpu-reset")!.addEventListener("click", resetCpu);
coreMode.addEventListener("change", renderCpuMode);
coreStep.addEventListener("click", stepCoreCycle);
coreRun.addEventListener("click", runCoreToBound);
document.querySelector<HTMLButtonElement>("#core-reset")!.addEventListener("click", resetCoreCycles);
coreLayout.addEventListener("change", resetCoreCycles);

load(command.value);
renderProfile();
renderCpu();
renderCoreCycle();
renderCpuMode();
