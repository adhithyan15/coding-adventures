# instrument.awk -- line coverage for a language with no coverage tool.
#
# Copies the library, putting `BVM__COV[n]++` in front of every line inside a
# function that starts a statement, and an END block that writes the lines
# reached. It relies on the library's style: one statement per line and braces
# round every body. It measures lines, not branches.
#
#   awk -f instrument.awk src/bvm.awk > copy.awk ; awk -v covfile=F -f copy.awk ...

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
    print "END { for (n in BVM__COV) print n >> covfile; print BVM__COV_LINES >> (covfile \".all\") }"
}
