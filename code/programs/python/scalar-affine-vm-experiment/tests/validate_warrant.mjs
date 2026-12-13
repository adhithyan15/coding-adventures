import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const compilerPath = process.argv[2];
if (!compilerPath) throw new Error("pass the compiled Warrant compiler entrypoint path");
const { parseWarrant, executeWarrantModule } = await import(pathToFileURL(compilerPath));
const source = await readFile(new URL("../scalar-affine-vm-experiment.warrant", import.meta.url), "utf8");
const options = { seed: 590059, claimSamples: 128 };
const good = executeWarrantModule(parseWarrant(source), {}, options);
if (good.some(result => !result.passed) || good.length !== 19) throw new Error(`NN59 Warrant model failed: ${JSON.stringify(good)}`);
const mutantSource = source.replace(
  "model train_target(index: Int) -> Int = if train_x(index) < 0 then -1 else 1",
  "model train_target(index: Int) -> Int = if train_x(index) < 0 then 1 else 1",
);
if (mutantSource === source) throw new Error("wrong-target Warrant mutant was not applied");
const mutant = executeWarrantModule(parseWarrant(mutantSource), {}, options);
if (mutant.every(result => result.passed)) throw new Error("wrong-target Warrant mutant escaped the examples/claims");
console.log(JSON.stringify({ options, good, mutant }));
