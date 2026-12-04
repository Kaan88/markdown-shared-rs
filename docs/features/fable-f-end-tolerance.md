# Feed end tolerance on upward scroll

An opt-in Feed stays attached when an upward thumb sample ends within half a logical pixel of the end. A larger upward move still detaches it. This prevents a small final scrollbar sample from stopping a streaming feed from following.

The regression failed before the fix and passed afterward. On Windows, formatting, catalogue and unsafe checks, release workspace and all-features UI clippy, release feed and rich filters, the full release workspace suite, and the separate feature, host, preview-server and no-defaults checks passed. Not run on Linux or macOS, or in mdmail; not seen by a person.
