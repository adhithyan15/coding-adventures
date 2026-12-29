#!/bin/sh
# board-vm-session on a sim:// scenario.  bvm_open refuses a line break in an
# option, and scenario text is made of lines, so a test hands the scenario
# over in a file: `--board <file>`, whose first line is the program to run and
# whose other lines are the scenario.
{ IFS= read -r session; scenario=$(cat); } <"$2"
exec "$session" --endpoint "sim://$scenario"
