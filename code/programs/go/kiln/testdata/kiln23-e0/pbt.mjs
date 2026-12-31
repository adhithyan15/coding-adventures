// Stand-in for @coding-adventures/pbt: only the evidence seam of KILN23
// section 3.2 and a case loop.  The spike is about module identity and about
// who is told of a campaign, not about generating inputs.
let sink;

export const connected = () => sink !== undefined;

export function connectEvidence(next) {
  if (sink !== undefined) {
    sink.violation("second-connect");
    throw new Error("evidence: already connected");
  }
  sink = next;
}

export function checkProperty(predicate, cases = 3) {
  sink?.begin("pbt");
  for (let i = 0; i < cases; i++) {
    const verdict = predicate(i);
    // With a sink, only exactly `true` passes (KILN23 section 3.1).
    if (sink !== undefined && verdict !== true) {
      sink.violation("not-true");
      throw new Error("property failed");
    }
    if (verdict === false) throw new Error("property failed");
  }
  sink?.record({ engine: "pbt", cases });
}
