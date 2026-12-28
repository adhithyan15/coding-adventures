// BVM21: the board's boot code (Storage file ".bootcde"). The host fills in
// SOURCE, ENTRY, WORKLOAD and VARIANT and uploads it with the workload's
// file; Espruino runs it on every boot, and serve() hands the console to the
// bench core until the host sends #X.
//
// SOURCE decides where the workload's function lives:
//   source, ram   E.toFlatString(...) copies the file to RAM first, so the
//                 function's source is in RAM, as code sent to the REPL is
//                 ("ram" also pretokenises it);
//   flash         the file is read in place, so the function runs from
//                 memory-mapped flash, as code saved to flash does.
// The boot chunk reports where the served function's code really is.
eval(SOURCE);
require("bvmbench").serve(ENTRY, "WORKLOAD", "VARIANT");
