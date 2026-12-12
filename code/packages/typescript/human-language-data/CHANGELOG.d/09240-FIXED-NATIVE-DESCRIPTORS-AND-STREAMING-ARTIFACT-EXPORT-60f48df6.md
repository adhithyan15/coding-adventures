### Fixed: native descriptors and streaming artifact export

The noninteractive native launcher now supplies `/dev/null` as standard input;
filesystem isolation and a cleared environment alone did not disconnect a
caller-owned input descriptor. A real strict-driver regression proves refusal
after an unrestricted control embeds a test-owned sentinel in a PDF stream.

The trusted exporter now holds validated regular descriptors and copies named
PDF/log artifacts in fixed-size chunks. Both temporary copies finish before
either output is replaced. Empty/malformed or protected second outputs and
copy failures preserve original artifacts; temporary files are cleaned. There
is no arbitrary PDF/page-size cap on legitimate long courses.

Validation: 21 sandbox unit tests, including export of a sparse 128 MiB artifact
with only the test child limited to 64 MiB address space; 93% combined statement/
branch coverage; all 10 real native controls pass, including the new caller-
input regression. Full-corpus native evidence must be regenerated after this
boundary change. Independent review remains required before push; hosted
acceptance follows PR publication once CI is available.
