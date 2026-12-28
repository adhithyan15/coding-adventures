// Stand-in for @coding-adventures/fuzz: the same seam as ./pbt.mjs.
let sink;

export const connected = () => sink !== undefined;

export function connectEvidence(next) {
  if (sink !== undefined) {
    sink.violation("second-connect");
    throw new Error("evidence: already connected");
  }
  sink = next;
}

export function fuzzTarget(target, iterations = 5) {
  sink?.begin("fuzz");
  for (let i = 0; i < iterations; i++) target(i);
  sink?.record({ engine: "fuzz", iterations });
}
