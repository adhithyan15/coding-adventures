# Fixed canceled interactive previews stopping compilation

Interactive preview compilation now inherits its HTTP request context and uses
a 15-second deadline. Canceled and timed out requests stop the compiler
subprocess and show a readable iframe diagnostic, including for Paint previews.
Compiler output arriving after cancellation is discarded. Added fault coverage
for timeouts, request cancellation, compiler errors, recovery on the next story,
and an already-canceled request reaching the subprocess adapter.
