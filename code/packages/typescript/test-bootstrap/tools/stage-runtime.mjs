import { copyFileSync, mkdirSync } from "node:fs";

const source = new URL("../../../../specs/fixtures/test-bootstrap-v1/cases.tfv", import.meta.url);
const directory = new URL("../dist/fixtures/test-bootstrap-v1/", import.meta.url);
mkdirSync(directory, { recursive: true });
copyFileSync(source, new URL("cases.tfv", directory));

copyFileSync(new URL("../bin/cli.mjs", import.meta.url), new URL("../dist/cli.mjs", import.meta.url));
