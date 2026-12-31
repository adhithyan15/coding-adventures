# needs-toolchain: python
# Compiles and checks the native import. Behavioral tests live in
# code/programs/typescript/state-machine-test-cli, which depends on this
# package and is therefore rebuilt whenever it changes.
npm ci --prefix ../directed-graph --silent
npm run build --prefix ../directed-graph
npm ci --quiet
# The source list in tsconfig.json must match src/ exactly.
python3 ../../../scripts/check_source_list.py .
npm run build
node --input-type=module -e "import { DFA } from '@coding-adventures/state-machine'; if (typeof DFA !== 'function') throw new Error('compiled state-machine entry did not load')"
