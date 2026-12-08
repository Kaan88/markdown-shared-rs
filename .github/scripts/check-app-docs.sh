#!/usr/bin/env bash
set -eu

# Run from the repository root. Keeps the two pages applications read in step with the code:
# every Cargo feature of every crate has a row in docs/PORTING.md's features table, and every
# `#[deprecated]` function has a row in docs/CHANGES.md's deprecations table, named as
# `Type::function`. Anything missing is printed and the script fails.
porting=docs/PORTING.md
changes=docs/CHANGES.md
status=0

# The features: the keys of each crate's [features] table, but `default`.
for manifest in crates/*/Cargo.toml; do
    while IFS= read -r feature; do
        [[ -z "$feature" || "$feature" == default ]] && continue
        if ! grep -Fq -- "| \`$feature\` (" "$porting"; then
            printf '%s: no row for feature `%s` of %s in its features table\n' \
                "$porting" "$feature" "$manifest" >&2
            status=1
        fi
    done < <(awk '
        { sub(/\r$/, "") }
        /^\[features\]/ { on = 1; next }
        /^\[/ { on = 0 }
        on && /^[A-Za-z0-9_-]+[ \t]*=/ { sub(/[ \t]*=.*/, ""); print }
    ' "$manifest")
done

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

# Each deprecated function as Type::function: the `impl` it sits in, and the first `fn` after
# the attribute. A free function is named by itself.
while IFS=$'\t' read -r file item; do
    if ! grep -Fq -- "$item\`" <<< "$table"; then
        printf '%s: `%s` (%s) is deprecated but not in its deprecations table\n' \
            "$changes" "$item" "$file" >&2
        status=1
    fi
done < <(
    for file in $(grep -rl --include='*.rs' '#\[deprecated' crates); do
        awk -v file="$file" '
            { sub(/\r$/, "") }
            /^impl/ {
                line = $0
                sub(/^impl(<[^>]*>)?[ \t]+/, "", line)
                sub(/^.*[ \t]for[ \t]+/, "", line)
                sub(/[^A-Za-z0-9_].*$/, "", line)
                type = line
            }
            /^}/ { type = "" }
            /#\[deprecated/ { want = 1 }
            want && match($0, /fn [A-Za-z0-9_]+/) {
                name = substr($0, RSTART + 3, RLENGTH - 3)
                printf "%s\t%s\n", file, (type == "" ? name : type "::" name)
                want = 0
            }
        ' "$file"
    done
)

exit "$status"
