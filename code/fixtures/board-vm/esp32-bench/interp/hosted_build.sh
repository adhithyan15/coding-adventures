# BVM21a: how a build script takes in somebody else's sources. Sourced by
# interp/wasm/build_wasm.sh and by each hosted engine's build script.
#
#   source hosted_build.sh
#
# Every function fails closed: it prints why on stderr, returns non-zero and,
# under the caller's `set -e`, stops the build. None of them reaches the
# network (the calling script runs under ../nonet.sh).
#
#   hosted_git_source <dir> <commit>
#       <dir> is a clean checkout at exactly <commit> (40 hex digits).
#   hosted_git_in_place <dir> <commit>
#       <dir> is at that commit with nothing edited and nothing untracked,
#       submodules included: for an engine whose build runs inside its own
#       checkout, where any such file can reach the image.
#   hosted_dir_digest <dir>
#       prints one SHA-256 over the names and contents of <dir>'s files, for
#       sources no commit pins. A symlink or other non-file is refused.
#   hosted_git_export <dir> <commit> <dest> [<path>...]
#       <dest>, a new or empty directory, holds the commit's tracked files
#       (git archive): no edit, untracked or ignored file of the checkout.
#   hosted_tarball <file> <sha256> <dest>
#       <file> has that SHA-256, checked before it is opened; <dest>, a new
#       or empty directory, holds its contents.
#   hosted_out_dir <out> <marker> <script>
#       <out> is a directory this script made (it holds <marker>) or an empty
#       one, which is then marked: the script may delete inside it.
#   hosted_outside <out> <input>...
#       no <input> directory is inside <out>, where the script deletes.

hosted_fail() {
    echo "hosted_build: $*" >&2
    return 1
}

hosted_hex() { # <text> <length>
    [[ ${#1} -eq $2 && $1 =~ ^[0-9a-f]+$ ]]
}

# A directory to fill: made if absent, refused if it holds anything. The
# listing is assigned on its own line so a failing ls is not read as empty.
hosted_empty_dir() {
    local contents
    mkdir -p "$1" || return 1
    contents=$(ls -A "$1") || return 1
    [[ -z $contents ]] || hosted_fail "$1 is not empty"
}

hosted_git_source() {
    local dir=$1 want=$2 got dirty
    hosted_hex "$want" 40 || { hosted_fail "not a full commit: '$want'"; return 1; }
    got=$(git -C "$dir" rev-parse HEAD) || { hosted_fail "$dir is not a checkout"; return 1; }
    [[ $got == "$want" ]] || { hosted_fail "$dir is at $got, not $want"; return 1; }
    # A tag's commit is not the whole story: an edited checkout must not pass.
    dirty=$(git -C "$dir" status --porcelain --untracked-files=no) || return 1
    [[ -z $dirty ]] || hosted_fail "$dir has local changes"
}

# Untracked files matter only where the build runs inside the checkout; an
# export (below) cannot carry them. Ignored files are not listed: they are
# the build's own output, and whatever else a build takes from them it must
# pin itself (hosted_dir_digest).
hosted_git_in_place() {
    local dir=$1 untracked
    hosted_git_source "$dir" "$2" || return 1
    untracked=$(git -C "$dir" -c status.showUntrackedFiles=all status --porcelain \
        --untracked-files=all --ignore-submodules=none) || return 1
    [[ -z $untracked ]] || hosted_fail "$dir has local changes or untracked files: $untracked"
}

hosted_dir_digest() {
    local dir=$1 odd
    [[ -d $dir && ! -L $dir ]] || { hosted_fail "no such directory: $dir"; return 1; }
    odd=$(find "$dir" ! -type f ! -type d) || return 1
    [[ -z $odd ]] || { hosted_fail "$dir holds something that is not a file: $odd"; return 1; }
    (
        set -o pipefail
        cd "$dir" && find . -type f -print0 | LC_ALL=C sort -z \
            | xargs -0 shasum -a 256 | shasum -a 256 | cut -c1-64
    ) || hosted_fail "could not hash $dir"
}

hosted_git_export() {
    local dir=$1 commit=$2 dest=$3
    shift 3
    hosted_git_source "$dir" "$commit" || return 1
    hosted_empty_dir "$dest" || return 1
    # Replace refs are ignored and no line endings are converted. The
    # checkout's own .git directory (its config, and .git/info/attributes) is
    # trusted: we cloned it, and git archive still reads it. pipefail, so a
    # git that fails is not hidden by a tar that succeeds.
    (
        set -o pipefail
        GIT_NO_REPLACE_OBJECTS=1 git -C "$dir" -c core.autocrlf=false \
            archive --format=tar "$commit" ${1+-- "$@"} | tar -x -f - -C "$dest"
    ) || hosted_fail "could not export $commit from $dir"
}

hosted_tarball() {
    local file=$1 want=$2 dest=$3 got
    hosted_hex "$want" 64 || { hosted_fail "no SHA-256 to check $file against"; return 1; }
    [[ -f $file ]] || { hosted_fail "no such file: $file"; return 1; }
    got=$(shasum -a 256 < "$file" | cut -c1-64) || return 1
    [[ $got == "$want" ]] || { hosted_fail "$file has SHA-256 $got, not $want"; return 1; }
    hosted_empty_dir "$dest" || return 1
    tar -x -f "$file" -C "$dest" || hosted_fail "could not extract $file"
}

hosted_out_dir() {
    local out=$1 marker="$1/$2" script=$3 contents
    mkdir -p "$out" || return 1
    [[ -e $marker ]] && return 0
    contents=$(ls -A "$out") || return 1
    if [[ -n $contents ]]; then
        hosted_fail "$out is not empty and is not a $script output directory; refusing to write there"
        return 1
    fi
    echo "made by $script; safe for it to rewrite" > "$marker"
}

# Compared by file identity (-ef) all the way up, so symlinks, `..` and the
# case-insensitive macOS file system cannot hide a match.
hosted_outside() {
    local out=$1 input p
    shift
    for input in "$@"; do
        p=$(cd -P "$input" && pwd -P) || { hosted_fail "no such directory: $input"; return 1; }
        while :; do
            if [[ $p -ef $out ]]; then
                hosted_fail "$input is inside $out, where this build deletes"
                return 1
            fi
            [[ $p == / ]] && break
            p=$(dirname "$p")
        done
    done
}
