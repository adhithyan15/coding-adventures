// Development-only host boundary: one model read and one explicit compiler.
import {readFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
import {validateReleaseWarrant} from './release_warrant_admission.mjs';
const entry=process.argv[2];
if(!entry)throw new Error('pass the compiled Warrant compiler entrypoint path');
const {parseWarrant,executeWarrantModule}=await import(pathToFileURL(entry));
const source=await readFile(new URL('../release-descriptor.warrant',import.meta.url),'utf8');
console.log(JSON.stringify(validateReleaseWarrant(source,parseWarrant,executeWarrantModule)));
