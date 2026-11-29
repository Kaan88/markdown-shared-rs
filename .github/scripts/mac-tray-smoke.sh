#!/usr/bin/env bash
set -u

# Run from the repository root, on macOS with a graphical session (CI's macos-15 runner). Runs
# the example `tray` as a bundle, photographs the screen, opens the bundle again (the reopen
# Apple Event), tries to click the icon, and tries to photograph it again in dark mode (it puts
# the appearance back). Fails when the status item was not made, when
# "reopen" did not arrive, or when the tray was not dropped. The clicks need the right to
# control the computer, and dark mode the right to script System Events; a machine may refuse either: they
# are reported and fail nothing.
# What it leaves in target/mac-tray is for a person to look at.
out="$PWD/target/mac-tray"
rm -rf "$out"
mkdir -p "$out"

cargo build --release -p mdshared-ui --example tray || exit 1
app="$out/TrayExample.app"
mkdir -p "$app/Contents/MacOS"
cp target/release/examples/tray "$app/Contents/MacOS/tray" || exit 1
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.github.kaan88.mdshared.trayexample</string>
  <key>CFBundleName</key><string>TrayExample</string>
  <key>CFBundleExecutable</key><string>tray</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

log="$out/log.txt"
open --stdout "$log" --stderr "$out/err.txt" "$app" --args 90 || exit 1
sleep 10
screencapture -x "$out/1-shown.png"

# Opened again while it runs: no second process, and the running one is told.
open "$app"
sleep 3
echo "processes named tray: $(pgrep -x tray | wc -l)"

# Where the icon is, from the accessibility tree.
at=$(osascript -e 'tell application "System Events" to tell process "tray"
    set p to position of menu bar item 1 of menu bar 2
    set s to size of menu bar item 1 of menu bar 2
    return ((item 1 of p) + (item 1 of s) / 2 as integer as text) & " " & ((item 2 of p) + (item 2 of s) / 2 as integer as text)
end tell' 2> "$out/osascript.txt")
echo "the icon's centre: ${at:-unknown} $(cat "$out/osascript.txt")"

if [[ -n "$at" ]]; then
    cat > "$out/click.swift" <<'SWIFT'
import CoreGraphics
import Foundation
let a = CommandLine.arguments
let what = a[1]
func post(_ e: CGEvent?) {
    e?.post(tap: .cghidEventTap)
    usleep(150_000)
}
if what == "key" {
    let code = CGKeyCode(UInt16(a[2])!)
    post(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true))
    post(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false))
} else {
    let point = CGPoint(x: Double(a[2])!, y: Double(a[3])!)
    let right = what == "right"
    let button: CGMouseButton = right ? .right : .left
    post(CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: button))
    post(CGEvent(mouseEventSource: nil, mouseType: right ? .rightMouseDown : .leftMouseDown, mouseCursorPosition: point, mouseButton: button))
    post(CGEvent(mouseEventSource: nil, mouseType: right ? .rightMouseUp : .leftMouseUp, mouseCursorPosition: point, mouseButton: button))
}
SWIFT
    swiftc -o "$out/click" "$out/click.swift"
    read -r x y <<< "$at"
    echo "--- left click"
    "$out/click" left "$x" "$y"
    sleep 2
    echo "--- right click"
    "$out/click" right "$x" "$y"
    sleep 2
    screencapture -x "$out/2-menu.png"
    # Down, Down, Return: the menu's second item, "Shuffle".
    "$out/click" key 125
    "$out/click" key 125
    "$out/click" key 36
    sleep 2
    echo "--- right click again, for the check mark"
    "$out/click" right "$x" "$y"
    sleep 2
    screencapture -x "$out/3-menu-checked.png"
    "$out/click" key 53
    sleep 1
fi

# The template icon on a dark menu bar, and highlighted with its menu open.
dark() {
    osascript -e "tell application \"System Events\" to tell appearance preferences to set dark mode to $1"
}
if dark true 2> "$out/dark.txt"; then
    sleep 5
    echo "dark mode: $(defaults read -g AppleInterfaceStyle 2>&1)"
    screencapture -x "$out/4-dark.png"
    if [[ -n "$at" ]]; then
        "$out/click" right "$x" "$y"
        sleep 2
        screencapture -x "$out/5-dark-menu.png"
        "$out/click" key 53
        sleep 1
    fi
    dark false
    sleep 3
else
    echo "dark mode could not be set: $(cat "$out/dark.txt")"
fi
rm -f "$out/click"

# The example drops the tray 90 s after it started and exits 5 s later.
for _ in $(seq 1 90); do
    grep -q '^the icon was dropped' "$log" && break
    sleep 1
done
sleep 2
screencapture -x "$out/6-dropped.png"

echo "--- the example printed"
cat "$log"
echo "--- on its error stream"
cat "$out/err.txt"
rm -rf "$app"

status=0
for line in 'the icon is in the tray' 'reopen' 'the icon was dropped'; do
    if ! grep -qx "$line" "$log"; then
        echo "missing from the example's output: $line"
        status=1
    fi
done
exit "$status"
