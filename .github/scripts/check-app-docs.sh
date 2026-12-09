#!/usr/bin/env bash
set -eu

# Run from the repository root. Keeps the two pages applications read in step with the code:
# every Cargo feature of every crate has a row in docs/PORTING.md's features table, and every
# `#[deprecated]` function has a row in docs/CHANGES.md's deprecations table. Anything missing
# or not understood is printed and the script fails.
#
# Needs cargo and jq (both are on the CI runner); without them it fails rather than pass.
porting=${PORTING:-docs/PORTING.md}
changes=${CHANGES:-docs/CHANGES.md}
status=0

# ---------------------------------------------------------------------------------------------
# The features. Cargo itself says what each crate's features are (`cargo metadata` reads quoted
# and indented keys, which a text search misses). `default` is not a feature to turn on, so it
# needs no row. An optional dependency that no feature names with `dep:` is a feature of its own
# (cargo makes it one); it is listed by cargo too, so it needs a row like any other. A `dep:`
# one is not, and cargo does not list it.
for tool in cargo jq; do
    if ! command -v "$tool" > /dev/null; then
        printf 'check-app-docs.sh needs `%s` to read the crates'"'"' features, and it is not installed\n' \
            "$tool" >&2
        exit 1
    fi
done
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Cargo's warnings go to stderr, apart from the JSON; they are shown only if cargo fails.
if ! metadata=$(cargo metadata --no-deps --format-version 1 2> "$tmp/cargo-stderr"); then
    printf 'check-app-docs.sh: `cargo metadata` failed:\n%s\n' "$(cat "$tmp/cargo-stderr")" >&2
    exit 1
fi
if ! features=$(jq -r '.packages[] | .name as $crate | .features | keys[]
        | select(. != "default") | "\($crate)\t\(.)"' <<< "$metadata"); then
    printf 'check-app-docs.sh: cannot read the features from `cargo metadata`\n' >&2
    exit 1
fi

# The features table of the porting guide, as "crate<TAB>feature" lines, one per crate a row
# names: a row's first cell is `name` (`crate`) or `name` (`crate`, default) or
# `name` (`crate-a`, `crate-b`).
if ! grep -qx '### Features' "$porting"; then
    printf '%s: no "### Features" section\n' "$porting" >&2
    exit 1
fi
documented=$(awk '
    { sub(/\r$/, "") }
    /^### Features$/ { on = 1; next }
    on && /^#/ { exit }
    on && /^\| `/ {
        cell = $0
        sub(/^\| */, "", cell)
        sub(/ \|.*$/, "", cell)
        if (!match(cell, /^`[^`]+`/)) next
        name = substr(cell, 2, RLENGTH - 2)
        rest = substr(cell, RLENGTH + 1)
        while (match(rest, /`[^`]+`/)) {
            printf "%s\t%s\n", substr(rest, RSTART + 1, RLENGTH - 2), name
            rest = substr(rest, RSTART + RLENGTH)
        }
    }
' "$porting")
while IFS=$'\t' read -r crate feature; do
    [[ -z "$crate" ]] && continue
    if ! grep -Fxq -- "$crate"$'\t'"$feature" <<< "$documented"; then
        printf '%s: no row for feature `%s` of `%s` in its features table\n' \
            "$porting" "$feature" "$crate" >&2
        status=1
    fi
done <<< "$features"

# ---------------------------------------------------------------------------------------------
# The deprecations section of the change log, alone.
if ! table=$(awk '
    { sub(/\r$/, "") }
    /^## Deprecations$/ { found = 1; next }
    found && /^## / { exit }
    found { print }
    END { if (!found) exit 1 }
' "$changes"); then
    printf '%s: no "## Deprecations" section\n' "$changes" >&2
    exit 1
fi

# The names the table's rows give, from the backticked items of each row's first cell, less any
# arguments: `textfield::TextField::press` or `Type::function(..)` both name Type::function.
# A name may start with a module path, so a row matches a method (Type::fn) when it is the item
# or ends in `::item` (whole path segments, so `OtherType::old` is not `Type::old`). A free function
# is the item `module::path::name` (below), so it matches only a row naming its own module; one
# in the crate's root matches only `name` or `crate_name::name`.
named=$(awk '
    { sub(/\r$/, "") }
    /^\| `/ {
        cell = $0
        sub(/^\| */, "", cell)
        sub(/ \|.*$/, "", cell)
        while (match(cell, /`[^`]+`/)) {
            name = substr(cell, RSTART + 1, RLENGTH - 2)
            sub(/\(.*$/, "", name)
            print name
            cell = substr(cell, RSTART + RLENGTH)
        }
    }
' <<< "$table")

# Each deprecated function as Type::function, read from the source. The owner is the `impl` or
# `trait` block the function sits in, found by indentation (rustfmt is enforced, so a block
# opened at some indent is closed by a line that is that indent and `}`). Generics are stripped
# with their brackets balanced. What is not understood
# (a `#[deprecated]` on anything but a function, an owner of a shape the script does not read,
# a deprecation inside `cfg_attr`) is printed as an error, never guessed. A free function is
# named with its module path, read from the file's path (crates/x/src/a/b.rs is `a::b`), so a
# table row for the same name in another module does not cover it.
# The files that mention deprecation, then the awk's whole output for them in a file, so that
# a failing awk stops the script instead of looking like "nothing deprecated".
files=$(grep -rlE --include='*.rs' 'deprecated' crates | sort || true)
items=$tmp/items
: > "$items"
    for file in $files; do
        mod=${file#crates/*/src/}
        mod=${mod%.rs}
        mod=${mod%/mod}
        case "$mod" in lib | main | crates/*) mod= ;; esac
        mod=${mod//\//::}
        awk -v q="'" -v file="$file" -v mod="$mod" '
            { sub(/\r$/, "") }

            # Remove every balanced <...> from s (a "->" is not a bracket).
            function strip_generics(s,    out, depth, i, c, prev) {
                out = ""; depth = 0; prev = ""
                for (i = 1; i <= length(s); i++) {
                    c = substr(s, i, 1)
                    if (c == "<") depth++
                    else if (c == ">" && prev != "-" && depth > 0) depth--
                    else if (depth == 0) out = out c
                    prev = c
                }
                return out
            }

            # The owner name of an impl or trait header, or "" if the shape is not understood.
            function owner_of(h,    s, kw) {
                sub(/\{.*$/, "", h)
                sub(/[ \t]+where[ \t].*$/, "", h)
                sub(/[ \t]+where$/, "", h)
                s = strip_generics(h)
                sub(/^[ \t]*(pub(\([^)]*\))?[ \t]+)?(unsafe[ \t]+)?/, "", s)
                if (s ~ /^trait[ \t]/) {
                    sub(/^trait[ \t]+/, "", s)
                    sub(/[^A-Za-z0-9_].*$/, "", s)
                    return s
                }
                if (s !~ /^impl([ \t]|$)/) return ""
                sub(/^impl[ \t]*/, "", s)
                s = " " s " "
                if (s ~ /[ \t]for[ \t]/) sub(/^.*[ \t]for[ \t]+/, "", s)
                sub(/^[ \t]+/, "", s)
                while (s ~ ("^(&|" q "[A-Za-z_]+[ \t]*|mut[ \t]+|dyn[ \t]+|const[ \t]+)"))
                    sub("^(&|" q "[A-Za-z_]+[ \t]*|mut[ \t]+|dyn[ \t]+|const[ \t]+)", "", s)
                if (s !~ /^[A-Za-z_]/) return ""
                sub(/[^A-Za-z0-9_:].*$/, "", s)
                sub(/^.*::/, "", s)
                return s
            }

            function indent_of(s) { match(s, /^[ \t]*/); return substr(s, 1, RLENGTH) }
            # True when an attribute line ends its attribute: a "]" last, or followed only by a
            # line comment (`#[deprecated] // use new`). A "//" inside a string, as in
            # `note = "see https://..."]`, is not a comment: only one after the "]" is.
            function closes(s) { return s ~ /\][ \t]*(\/\/.*)?$/ }
            function err(msg) { printf "ERR\t%s:%d\t%s\n", file, NR, msg }

            # A cfg_attr over several lines is read whole, to its closing "]".
            in_cfg {
                cfg = cfg " " $0
                if (closes($0)) {
                    in_cfg = 0
                    if (cfg ~ /deprecated/) err("deprecated inside cfg_attr")
                }
                next
            }

            # A header of an impl or trait that has not reached its "{" yet is joined to the
            # following lines.
            pending != "" {
                header = header " " $0
                if ($0 ~ /\{/) { pending = ""; open_owner(header, hindent, NR) }
                next
            }
            function open_owner(h, ind, n,    o) {
                if (h ~ /\{.*\}[ \t]*$/) return   # closes on its own line: no owner
                o = owner_of(h)
                depth_n++
                ind_at[depth_n] = ind
                own_at[depth_n] = (o == "" ? "?" : o)
                if (o == "") bad_at[depth_n] = h
                else bad_at[depth_n] = ""
            }

            # Close an owner: a line that is its indent and "}".
            depth_n > 0 && $0 == ind_at[depth_n] "}" { depth_n--; next }

            # An attribute still running over several lines.
            in_attr { if (closes($0)) in_attr = 0; next }

            # After a #[deprecated]: skip comments, blank lines and other attributes, then the
            # next line must be the function.
            want {
                if ($0 ~ /^[ \t]*$/ || $0 ~ /^[ \t]*\/\//) next
                if ($0 ~ /^[ \t]*#!?\[/) { if (!closes($0)) in_attr = 1; next }
                if (match($0, /^[ \t]*(pub(\([^)]*\))?[ \t]+)?((const|async|unsafe|default)[ \t]+)*(extern[ \t]+"[^"]*"[ \t]+)?fn[ \t]+[A-Za-z0-9_]+/)) {
                    name = substr($0, RSTART, RLENGTH)
                    sub(/^.*fn[ \t]+/, "", name)
                    if (depth_n > 0 && own_at[depth_n] == "?")
                        err("`" name "` sits in an impl or trait header the script cannot read: " bad_at[depth_n])
                    else if (depth_n > 0 && own_at[depth_n] !~ /^mod:/)
                        printf "METHOD\t%s\t%s\n", file, own_at[depth_n] "::" name
                    else {
                        # A free function: the module of the file, then the inline modules around it.
                        path = mod
                        for (d = 1; d <= depth_n; d++)
                            if (own_at[d] ~ /^mod:/) path = (path != "" ? path "::" : "") substr(own_at[d], 5)
                        printf "FREE\t%s\t%s\n", file, (path != "" ? path "::" name : name)
                    }
                } else {
                    err("#[deprecated] on something that is not a function (line " NR ": " $0 ")")
                }
                want = 0
                next
            }

            /^[ \t]*#\[cfg_attr\(/ {
                cfg = $0
                if (!closes($0)) in_cfg = 1
                else if (cfg ~ /deprecated/) err("deprecated inside cfg_attr")
                next
            }
            /^[ \t]*#\[deprecated/ {
                want = 1
                if (!closes($0)) in_attr = 1
                next
            }

            # An inline `mod name {` opens a module, at its own indent: its free functions are
            # named with it (`a::inner::f`). A method keeps its type as owner.
            /^[ \t]*(pub(\([^)]*\))?[ \t]+)?mod[ \t]+[A-Za-z0-9_]+[ \t]*\{[ \t]*(\/\/.*)?$/ {
                m = $0
                sub(/^[ \t]*(pub(\([^)]*\))?[ \t]+)?mod[ \t]+/, "", m)
                sub(/[^A-Za-z0-9_].*$/, "", m)
                depth_n++
                ind_at[depth_n] = indent_of($0)
                own_at[depth_n] = "mod:" m
                bad_at[depth_n] = ""
                next
            }

            # An impl or trait header opens an owner, at its own indent.
            /^[ \t]*(pub(\([^)]*\))?[ \t]+)?(unsafe[ \t]+)?(impl|trait)([ \t<]|$)/ {
                if ($0 ~ /;[ \t]*$/) next
                if ($0 ~ /\{/) open_owner($0, indent_of($0), NR)
                else { pending = 1; header = $0; hindent = indent_of($0) }
                next
            }
        ' "$file" >> "$items" || {
            printf '%s: the script that reads the deprecations failed on this file\n' "$file" >&2
            exit 1
        }
    done

while IFS=$'\t' read -r kind file item; do
    case "$kind" in
        ERR)
            printf '%s: unsupported: %s\n' "$file" "$item" >&2
            status=1
            ;;
        METHOD | FREE)
            ok=0
            krate=${file#crates/}
            krate=${krate%%/*}
            krate=${krate//-/_}
            while IFS= read -r name; do
                # A method (Type::fn) may be written with any path before its type; a free
                # function only as its own module path, with or without its crate, so a row for
                # the same name in another module does not cover it.
                if [[ "$name" == "$item" ]] || [[ "$name" == "$krate::$item" ]] \
                    || { [[ "$kind" == METHOD ]] && [[ "$name" == *"::$item" ]]; }; then
                    ok=1
                    break
                fi
            done <<< "$named"
            if [[ $ok -eq 0 ]]; then
                printf '%s: `%s` (%s) is deprecated but not in its deprecations table\n' \
                    "$changes" "$item" "$file" >&2
                status=1
            fi
            ;;
    esac
done < "$items"

exit "$status"
