/** Explicit development CLI; the pure contract acquires no host authority. */
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { validateKerasEmbeddingModel } from './embedding_model_contract.mjs';
if (process.argv.length !== 3) throw new Error('usage: node tools/validate_embedding_model.mjs <compiler-dist/index.js>');
const compiler = await import(pathToFileURL(resolve(process.argv[2])).href);
const source = readFileSync('ml_framework_keras.warrant', 'utf8');
const report = validateKerasEmbeddingModel(source, compiler);
console.log(JSON.stringify(report));
