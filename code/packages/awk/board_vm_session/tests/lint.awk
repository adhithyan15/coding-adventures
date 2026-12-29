# lint.awk -- AWK reports a call to a function that does not exist only when
# the call is reached, and a misspelled variable never. This finds both for
# the library's names.
#
#   awk -f tests/lint.awk src/bvm.awk other.awk ...
#
# The first file is the library. Refused: a call to a `bvm_` function that no
# listed file defines, and a `BVM_` variable the library never mentions.

# Remove string literals, regular expressions and the comment.
function code_of(line) {
    gsub(/\\\\/, "", line)
    gsub(/\\"/, "", line)
    gsub(/"[^"]*"/, "\"\"", line)
    gsub(/~ *\/[^\/]*\//, "~ x", line)
    sub(/#.*/, "", line)
    return line
}

{
    code = code_of($0)
    if (code ~ /^function +[A-Za-z_]/) {
        name = code
        sub(/^function +/, "", name)
        sub(/\(.*/, "", name)
        defined[name] = 1
    }
    rest = code
    while (match(rest, /bvm_[A-Za-z0-9_]*\(/)) {
        called[substr(rest, RSTART, RLENGTH - 1)] = FILENAME ":" FNR
        rest = substr(rest, RSTART + RLENGTH)
    }
    rest = code
    while (match(rest, /BVM_[A-Za-z0-9_]*/)) {
        name = substr(rest, RSTART, RLENGTH)
        if (NR == FNR) {
            known[name] = 1
        } else {
            used[name] = FILENAME ":" FNR
        }
        rest = substr(rest, RSTART + RLENGTH)
    }
}

END {
    for (name in called) {
        if (!(name in defined)) {
            print "lint: " called[name] ": no function " name
            bad = 1
        }
    }
    for (name in used) {
        if (!(name in known)) {
            print "lint: " used[name] ": the library has no " name
            bad = 1
        }
    }
    exit bad
}
