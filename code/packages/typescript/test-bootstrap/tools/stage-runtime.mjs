import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

const source = new URL("../../../../specs/fixtures/test-bootstrap-v1/cases.tfv", import.meta.url);
const directory = new URL("../dist/fixtures/test-bootstrap-v1/", import.meta.url);
mkdirSync(directory, { recursive: true });
const corpus = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(readFileSync(source));
writeFileSync(new URL("cases.json", directory), JSON.stringify(corpus) + "\n");

copyFileSync(new URL("../bin/cli.mjs", import.meta.url), new URL("../dist/cli.mjs", import.meta.url));
