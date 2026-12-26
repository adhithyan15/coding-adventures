// A JavaScript realm that a test owns, with properties on its own root
// prototype, the way a careless merge of parsed JSON leaves them. Objects made
// here inherit them. The realm the tests (and the package) run in is never
// written to, so no other test can be affected.
import vm from "node:vm";

export function pollutedRealm(properties) {
  const realm = vm.createContext(Object.create(null));
  const root = vm.runInContext("Object.getPrototypeOf({})", realm);
  for (const key of Object.keys(properties)) root[key] = properties[key];
  const copy = vm.runInContext("(given) => Object.assign({}, given)", realm);
  const run = (source) => vm.runInContext(source, realm);
  return Object.freeze({
    /** A plain object of the polluted realm with `given` as own properties. */
    plain: (given = {}) => copy(given),
    run,
  });
}
