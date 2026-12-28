// Run in a worker, which is a realm of its own: the test that starts it may
// write to *this* realm's root prototype without touching its own. The package
// must be loaded here (a `node:vm` realm cannot share it: an array made there
// is refused for its foreign prototype before any index is read).
import { parentPort } from "node:worker_threads";

import { createDomBudget, createRecordingDom } from "../dist/index.js";

const root = Object.getPrototypeOf({});
const { port } = createRecordingDom({ budget: createDomBudget() });
const { tree } = port;
const code = (work) => {
  try {
    work();
    return "accepted";
  } catch (error) {
    return error.code ?? error.problem ?? error.message;
  }
};
const results = {};
const host = tree.create("div");
tree.append(tree.documentRoot(), host);

// What a careless merge of `{"__proto__": {"0": "title"}}` leaves behind.
root[0] = "title";
const seen = [];
results.define = code(() =>
  port.components.define("x-a", { observedAttributes: new Array(1), attributeChanged: (_, name) => seen.push(name) }),
);
const element = tree.create("x-a");
tree.append(host, element);
port.attributes.set(element, "title", "x");
results.seen = seen;
// Negative control: an array that does hold the name is read, pollution or not.
results.own = code(() => port.components.define("x-b", { observedAttributes: ["title"] }));

const child = tree.create("p");
root[0] = child;
results.children = code(() => tree.replaceChildren(host, new Array(1)));
results.childrenMoved = tree.parent(child) === host;
results.ownChildren = code(() => tree.replaceChildren(host, [child]));
results.polluted = root[0] === child;

parentPort.postMessage(results);
