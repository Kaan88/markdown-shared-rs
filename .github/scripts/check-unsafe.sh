#!/usr/bin/env bash
set -eu

# Run from the repository root. `unsafe` lives only at the system's edge (AGENTS.md, "Shape of
# the code"): every Rust source file that uses it must be named in the allow list, one path a
# line, sorted. A file that gains its first `unsafe` fails here until its path is added, which
# is the moment to ask whether it belongs at the edge. A listed file that no longer uses
# `unsafe`, or is gone, fails too, so the list stays true.
#
# What counts: the word `unsafe` outside `//` comments, `/* */` comments and one-line string
# literals (a block, an `unsafe fn`, `unsafe impl`, `unsafe extern`, an `#[unsafe(..)]`
# attribute). The word inside an identifier (`unsafe_name`) does not count. This reads lines,
# not Rust: a string literal that runs over several lines and holds the word would count.
allowed=.github/unsafe-allowed.txt
export LC_ALL=C

if [[ ! -f "$allowed" ]]; then
    printf '%s: missing\n' "$allowed" >&2
    exit 1
fi

status=0
listed=$(tr -d '\r' < "$allowed" | sed '/^$/d')
if [[ "$listed" != "$(printf '%s\n' "$listed" | sort -u)" ]]; then
    printf '%s: not sorted, or a path is there twice (sort with LC_ALL=C)\n' "$allowed" >&2
    status=1
fi

found=$(
    # grep picks the files that hold the word at all; awk then reads only those.
    find . -name '*.rs' -type f -not -path './target/*' -not -path './.git/*' \
        -exec grep -lw unsafe {} + | sed 's|^\./||' | sort |
    while IFS= read -r file; do
        if awk '
            {
                sub(/\r$/, "")
                line = $0
                out = ""
                # Leave out what a block comment still open from an earlier line covers.
                while (line != "") {
                    if (in_comment) {
                        at = index(line, "*/")
                        if (!at) { line = ""; break }
                        line = substr(line, at + 2)
                        in_comment = 0
                        continue
                    }
                    # One-line string literals first, so that a `//` inside one is not a comment.
                    gsub(/"([^"\\]|\\.)*"/, "\"\"", line)
                    slashes = index(line, "//")
                    block = index(line, "/*")
                    if (slashes && (!block || slashes < block)) {
                        out = out substr(line, 1, slashes - 1)
                        line = ""
                    } else if (block) {
                        out = out substr(line, 1, block - 1) " "
                        line = substr(line, block + 2)
                        in_comment = 1
                    } else {
                        out = out line
                        line = ""
                    }
                }
                if (out ~ /(^|[^A-Za-z0-9_])unsafe([^A-Za-z0-9_]|$)/) { hit = 1; exit }
            }
            END { exit hit ? 0 : 1 }
        ' "$file"; then
            printf '%s\n' "$file"
        fi
    done
)

# In the code, not in the list.
while IFS= read -r file; do
    [[ -n "$file" ]] || continue
    printf '%s: uses `unsafe` and is not in %s\n' "$file" "$allowed" >&2
    status=1
done < <(comm -23 <(printf '%s\n' "$found") <(printf '%s\n' "$listed" | sort -u))

# In the list, not in the code.
while IFS= read -r file; do
    [[ -n "$file" ]] || continue
    if [[ -f "$file" ]]; then
        printf '%s: lists `%s`, which no longer uses `unsafe`; remove the line\n' "$allowed" "$file" >&2
    else
        printf '%s: lists `%s`, which does not exist\n' "$allowed" "$file" >&2
    fi
    status=1
done < <(comm -13 <(printf '%s\n' "$found") <(printf '%s\n' "$listed" | sort -u))

exit "$status"
