/**
 * Archives made by GNU tar 1.35 whose numbers are too large or too low for
 * octal, so it wrote them in base-256. Gzipped, in base64. To make them again:
 *
 *     # Run in an empty directory, with GNU tar 1.35.
 *     echo HI > f
 *     t() { tar -b1 --format=gnu --group=0 --numeric-owner --mode=u=rwX,go=rX "$@" f; }
 *     t --owner=big:3000000 --mtime=@0 -cf big-uid.tar
 *     t --owner=0 --mtime=@-1000 -cf before-1970.tar
 *     for x in *.tar; do echo "$x $(gzip -9n < $x | base64 -w0)"; done
 */

import { gunzipSync } from "node:zlib";

const PACKED = {
  "before-1970":
    "H4sIAAAAAAACA0tjoD0wAAIzExMwDQToNBAYM/yHgz8SBoZGJiYGDAoGdHAbQ2lxSWKRggLDCAUenlwM" +
    "o2AUjIJRMApGHgAAlIWT2gAIAAA=",
  "big-uid":
    "H4sIAAAAAAACA0tjoD0wAAIzExOGBhBH99gBAwhgMIADYyQ2SNzMxNCQQcGADm5jKC0uSSxSUGAYocDD" +
    "k4thFIyCUTAKRsHIAwACj3NFAAgAAA==",
};

export const archive = (name: keyof typeof PACKED): Buffer =>
  gunzipSync(Buffer.from(PACKED[name], "base64"));
