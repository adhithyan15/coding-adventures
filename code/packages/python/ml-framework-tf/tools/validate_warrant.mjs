// Trusted development CLI: all host effects stay at this application boundary.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { validateTFWarrant } from './tf_model_contract.mjs';

if (process.argv.length !== 3) throw new Error('Usage: node tools/validate_warrant.mjs <trusted-compiler-index.js>');
const compiler = await import(pathToFileURL(resolve(process.argv[2])).href);
const source = readFileSync(new URL('../ml_framework_tf.warrant', import.meta.url), 'utf8');
const report = validateTFWarrant(source, compiler.parseWarrant, compiler.executeWarrantModule);
// Report only after every positive result and named faulty-host witness passes.
console.log(JSON.stringify(report));
