/**
 * Archives made by GNU tar 1.35, gzipped and in base64, for tar-prefix.test.ts.
 * To make them again:
 *
 *     # Run in an empty directory, with GNU tar 1.35.
 *     a=$(printf 'a%.0s' $(seq 60)); b=$(printf 'b%.0s' $(seq 60)); f=$(printf 'f%.0s' $(seq 50))
 *     mkdir -p "one$a/$b" "two$a/$b" inc
 *     echo FIRST > first; echo ONE > "one$a/$b/$f"; echo TWO > "two$a/$b/$f"; echo HI > inc/f
 *     t() { tar -b1 --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX --mtime=@0 "$@"; }
 *     for format in ustar gnu posix; do t --format=$format -cf long-$format.tar first "one$a/$b/$f" "two$a/$b/$f"; done
 *     t --format=posix -cf short-posix.tar first inc/f
 *     t --format=gnu --listed-incremental=snapshot -cf incremental-gnu.tar inc
 *     for x in *.tar; do echo "$x $(gzip -9n < $x | base64 -w0)"; done
 */

import { gunzipSync } from "node:zlib";

const PACKED = {
  "incremental-gnu":
    "H4sIAAAAAAACA8vMS9ZnoDEwAAJzU1MwDQToNBCYILGB4oYGZiamDAouDHQApcUliUUKClQ319DU2NDE" +
    "xNjY0MgchT3IQGQawygYwSATmP/T6JD/zUxM8OR/Y/T8b25mzKBgMJr/aQ48PLlGM8EoGAWjYBSMQAAA" +
    "q5mY3gAMAAA=",
  "long-gnu":
    "H4sIAAAAAAACA+3VQQuCMBjG8ffcp9gncDPXdu1SEIyEEjobZEiwgS76+mmn8hIlLmLP7zKZx/Hwr+qm" +
    "9TQt0VFSPs7O8Oz/Pn3390ovMmKCAri2vmwYo0itN7t9MSOIVMITvjTOnk1tLz/a/1yJwf611ikxg/1P" +
    "ztlTOQI/jsCrj2Gwf/j+7/svX/efCaUU+h9Cvl2h/ug/+h8pf3Pof8RCvP8X/dcp+h9EccjRfwCACN0B" +
    "HNPyagAYAAA=",
  "long-posix":
    "H4sIAAAAAAACA+3WsW7CMBAGYM95ijwBuYvPdjxkLCpLqSBSZ9MGwVCoEqPy+E27IECIRCVWS+5bzrIH" +
    "L/71e5Q8u/1j6d7Kqk6W66r24uagoYl+ZuN0Ahg6rL/3ESWiiPcigF3tXdVcL4ZJQuz8+r3M0diMVJql" +
    "cmQlGYtWU9Scvp6dppYIFelIsH+vp8h3yz/o4/yDAZQiBs5/78aT2bzgJA/WdlO6X0gWLVzLv9TqOP8S" +
    "QQH3fwiYqfjD+VUe4iFckiw7i/jjcjf5Bzj5/0swqeb+D2H69MBxGDD/uf2L/Y/A/R+2/0M8BO5/zn/L" +
    "/lfc/0EUL1OOA2OMDdAXDDDjnQAcAAA=",
  "long-ustar":
    "H4sIAAAAAAACA0vLLCouYaAtMAACMxMTMA0E6DRIFokNEjc3MDRmUDBgoAMoLS5JLAJayTAygZtnUHAI" +
    "F8MoGKEgjWRAi/xvgpr/TcyNzYyGeP7Pz0tNpADoJ1EASHCmv5/raO4fzf+DLf+bGA71/F9Snj8U8n9I" +
    "uP9o/h8Fo2AUjIIRCAD0ym6yABAAAA==",
  "short-posix":
    "H4sIAAAAAAACA+2WsQ6CMBBAO/MVfAHctUdrB1cDm1F/oEFIGHQATPh8q4MGGIyJQAz3lmt6Q6eX1yje" +
    "uy4t3Lmom7is6qYVPwc8mug5PcMJYOh9ftwjKkQRdmIGbk3rav+8WCcKQtdWl2KLxm4okRupIqvIWLSa" +
    "Ar/NR1tpiTAhHQjm75lI+e/8B933HwygEiGw/5Ozyw7HE5u8Wqpr3vsBLOL/uP8gFfd/sf6/Cs/9X4P/" +
    "5cRvfO6/GvRf68Rw/+cgzVhjhmGYNXIHNAoDUQAUAAA=",
};

export const archive = (name: keyof typeof PACKED): Buffer =>
  gunzipSync(Buffer.from(PACKED[name], "base64"));
