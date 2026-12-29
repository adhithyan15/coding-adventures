# board-vm-session-bin

The `board-vm-session` program: one request per line on standard input, one
reply per line on standard output
([BVM04h](../../../specs/BVM04h-board-vm-session-protocol.md)).

## Where it sits

```text
lua / awk SDK --pipes--> board-vm-session (this package)
                           |-- board-vm-session      the protocol (library)
                           `-- board-vm-cli          opens TCP and Bluetooth
```

It is a package of its own so that the capability analyzer runs over all of
the program. `required_capabilities.json` declares what it touches:
arguments, standard input, standard output, an exit status and a clock.
The analyzer matches a capability by category and action only, so each target
is `*`. Dependencies, which open the devices and sockets, are not analyzed
from here.

## Use

```sh
cargo build -p board-vm-session-bin
printf 'ping\n' | ./target/debug/board-vm-session --endpoint sim://
```

`--endpoint <ep>` or `--port <path>`, with `--board`, `--baud`, `--timeout-ms`
and `--console-prefix`. The library's
[README](../board-vm-session/README.md) lists the requests.

## Tests

```sh
cargo test -p board-vm-session-bin
```

The command line, a real TCP board that goes silent and recovers, a closed
output pipe, and the built program on its real pipes.
