// Host boundary for the NN59 development check. The pure helper receives model
// text and the explicitly selected compiler API; it never imports host services.
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { validateNN59Warrant } from './warrant_admission.mjs';

const compilerPath = process.argv[2];
if (!compilerPath) throw new Error('pass the compiled Warrant compiler entrypoint path');
const { parseWarrant, executeWarrantModule } = await import(pathToFileURL(compilerPath));
const source = await readFile(new URL('../scalar-affine-vm-experiment.warrant', import.meta.url), 'utf8');
console.log(JSON.stringify(validateNN59Warrant(source, parseWarrant, executeWarrantModule)));
