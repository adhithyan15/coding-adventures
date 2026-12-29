# instrument.awk -- line coverage for a language with no coverage tool.
#
# Copies the library, putting `BVM__COV[n]++` in front of every line inside a
# function that starts a statement, and an END block that writes the lines
# reached. It relies on the library's style: one statement per line and braces
# round every body. It measures lines, not branches.
#
#   awk -f instrument.awk src/bvm.awk > copy.awk ; BVM_COVFILE=F awk -f copy.awk ...
#
# The file name travels in the environment, not in a `-v` option. An option
# has to be repeated at every call site, and a call that forgets it dies in
# the END block with "null file name" and status 2, after the program under
# test already succeeded. An exported variable reaches every child.

function code_of(line) {
    gsub(/\\\\/, "", line)
    gsub(/\\"/, "", line)
    gsub(/"[^"]*"/, "\"\"", line)
    gsub(/~ *\/[^\/]*\//, "~ x", line)
    sub(/#.*/, "", line)
    sub(/[ \t]+$/, "", line)
    return line
}

{
    code = code_of($0)
    text = code
    sub(/^[ \t]+/, "", text)
    if (depth > 0 && text != "" && text !~ /^([})]|else)/ && !continued) {
        print "BVM__COV[" NR "]++"
        lines = lines " " NR
    }
    print
    if (text != "") {
        continued = (code ~ /(\\|&&|\|\||,|\(|\?)$/)
        opens = code
        closes = code
        depth += gsub(/\{/, "", opens) - gsub(/\}/, "", closes)
    }
}

END {
    print "BEGIN { BVM__COV_LINES = \"" lines "\" }"
    print "END { BVM__COVFILE = ENVIRON[\"BVM_COVFILE\"]"
    print "      for (n in BVM__COV) print n >> BVM__COVFILE"
    print "      print BVM__COV_LINES >> (BVM__COVFILE \".all\") }"
}
