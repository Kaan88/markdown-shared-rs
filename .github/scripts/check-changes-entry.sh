#!/usr/bin/env bash
set -eu

# Run from the repository root, in a pull request: `check-changes-entry.sh <base commit>`, with
# the pull request's description in the environment variable PR_BODY.
#
# A pull request that changes what the crates build (a crate's src/, Cargo.toml or build.rs, or
# the root Cargo.toml, which sets the workspace's dependency versions and features) must either
# add to docs/CHANGES.md, so applications learn of it when their pin moves, or say in its
# description that no application can see it, with the words "No app-visible change". Tests,
# benches, examples and READMEs do not count as a change. The check cannot tell whether a
# change is visible: it makes the author decide, so that it is not forgotten.
base=${1:?usage: check-changes-entry.sh <base commit>}
body=${PR_BODY-}

changed=$(git diff --name-only "$base"...HEAD)

code=$(grep -E '^Cargo\.toml$|^crates/[^/]+/(src/|Cargo\.toml$|build\.rs$)' <<< "$changed" \
    | grep -Ev '(_tests\.rs|/tests\.rs)$|/tests/|/benches/|/examples/|\.md$' || true)
if [[ -z "$code" ]]; then
    exit 0
fi
# A new entry ("- `<merge>` **crate**: ..."), not any edit of the file: a pull request that only
# rewords or deletes lines has not told applications about its own change. Entries are counted
# at the merge base and here, under "## Changes" only (the short list and the deprecations have
# bullets too). A pull request that adds its entry and also removes another one nets zero and
# fails: say so in the description with the opt-out, or keep the old entry.
entries() {
    git show "$1:docs/CHANGES.md" 2>/dev/null \
        | awk '/^## / { in_changes = ($0 ~ /^## Changes[ \t]*$/) } in_changes && /^- `/ { n++ } END { print n + 0 }'
}
if (( $(entries HEAD) > $(entries "$(git merge-base "$base" HEAD)") )); then
    exit 0
fi
if grep -Fqi 'no app-visible change' <<< "$body"; then
    exit 0
fi

{
    echo 'This pull request changes what the crates build:'
    sed 's/^/  /' <<< "$code"
    echo 'but adds no entry under "## Changes" in docs/CHANGES.md (it has no more entries than its'
    echo 'merge base had). Add one at the top of "Changes" (AGENTS.md,'
    echo '"Commits", says what counts and how to tag it), or, if no application can see the'
    echo 'change (a refactor, a private fix with no effect outside), write'
    echo '"No app-visible change" in the pull request'"'"'s description and run the check again.'
} >&2
exit 1
