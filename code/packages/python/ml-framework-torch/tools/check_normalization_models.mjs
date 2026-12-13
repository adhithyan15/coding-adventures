/** CLI adapter for NN60 only. Embedding requires its separate hosted validator.
 * Read one model and explicitly import the caller-selected compiler. The pure
 * contract receives text/functions; it never acquires filesystem authority.
 * This adapter is a local development tool, not an OS sandbox or source proof.
 */
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { validateNormalizationModel } from './normalization_model_contract.mjs';
const compilerPath = process.argv[2];
assert(compilerPath, 'usage: node tools/check_normalization_models.mjs /path/to/warrant-compiler/dist/index.js');
const compiler = await import(pathToFileURL(resolve(compilerPath)).href);
const source = await readFile(new URL('../ml_framework_torch_normalization.warrant', import.meta.url), 'utf8');
console.log(JSON.stringify(validateNormalizationModel(compiler, source)));
