- The `chief-of-staff-agent-broker` binary:
  - core dumps suppressed first;
  - keys read from inherited descriptors, with a tripwire on the
    descriptor count;
  - `Ready` reports public halves;
  - requests served one at a time;
  - it exits non-zero, silently, on anything an honest supervisor never
    sends.
