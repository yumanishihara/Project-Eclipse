#!/bin/bash
# Installs the built application from its disk image on a real Mac and checks what happens around
# its windows: start, menu bar, Dock, reopening, quitting and the connection to browsers.
#
# Run it from apps/desktop after `npm run bundle:mac`. It writes to the folders of the current
# user and is therefore meant for a computer without another Eclipse, such as the one of GitHub
# Actions. Set ECLIPSE_TEST_MODEL to also run a model.
set -euo pipefail

name="Eclipse"
support="$HOME/Library/Application Support"
app="/Applications/$name.app"
state="$support/ProjectEclipse/state.json"
chrome="$support/Google/Chrome/NativeMessagingHosts/com.project_eclipse.host.json"
shots="$PWD/build/screenshots"

if [ -e "$app" ] || [ -e "$support/ProjectEclipse" ]; then
  echo "This computer already has an Eclipse. Nothing was changed."
  exit 1
fi
mkdir -p "$shots" "$support/Mozilla"

fail() { echo "FAILED: $1"; ps -axo pid,ppid,stat,etime,command | grep -iE "eclipse|llama" | grep -v grep || true; picture failure; exit 1; }
picture() { screencapture -x "$shots/$1.png" 2>/dev/null || echo "NOT TESTED: no picture of $1"; }
process() { pgrep -f "$1/Contents/MacOS/eclipse-desktop" || true; }
runs() { [ -n "$(process "$app")" ]; }
until_true() { for _ in $(seq 1 "$2"); do if eval "$1"; then return 0; fi; sleep 0.5; done; fail "timed out: $1"; }
# As "Quit" in the Dock. During a session, macOS reports that Eclipse refused.
quit() { osascript -e "quit app id \"com.project-eclipse.desktop\"" 2>&1 || true; }
# The same request with the reason that macOS adds when the user signs out. Nobody is signed out.
sign_out() {
  osascript -l JavaScript >/dev/null <<'JAVASCRIPT'
ObjC.import("Foundation");
const code = (text) => [...text].reduce((number, letter) => number * 256 + letter.charCodeAt(0), 0);
const kind = $.NSAppleEventDescriptor;
const event = kind.appleEventWithEventClassEventIDTargetDescriptorReturnIDTransactionID(
  code("aevt"), code("quit"), kind.descriptorWithBundleIdentifier("com.project-eclipse.desktop"), -1, 0);
event.setAttributeDescriptorForKeyword(kind.descriptorWithTypeCode(code("logo")), code("why?"));
event.sendEventWithOptionsTimeoutError(1, 10, null);
JAVASCRIPT
}
# "Foreground" has a place in the Dock, "UIElement" has not.
kind() { lsappinfo info -only ApplicationType "$(lsappinfo find bundleid=com.project-eclipse.desktop | head -1)" | tr -d '"' | cut -d= -f2; }
windows() { osascript -e "tell application \"System Events\" to count windows of (first process whose bundle identifier is \"com.project-eclipse.desktop\")" 2>/dev/null || echo unknown; }

codesign --verify --deep --strict "build/release/bundle/macos/$name.app"
image=$(ls build/release/bundle/dmg/*.dmg)
volume=$(hdiutil attach -nobrowse "$image" | grep -o "/Volumes/.*")

echo "--- From the disk image"
"$volume/$name.app/Contents/MacOS/eclipse-desktop" & started=$!
sleep 6
kill -0 $started || fail "It does not start from the disk image."
[ ! -e "$chrome" ] || fail "A browser was connected to a place that disappears."
picture disk-image
kill $started; wait $started 2>/dev/null || true

echo "--- Installed"
cp -R "$volume/$name.app" /Applications/
hdiutil detach -quiet "$volume"
# The setup offers to delete the downloaded disk image, which is still open then.
downloads=$(mktemp -d)
cp "$image" "$downloads/"
hdiutil attach -nobrowse "$downloads/$(basename "$image")" >/dev/null
ECLIPSE_TEST_SETUP_FILE="$downloads/$(basename "$image")" cargo test --quiet --locked -p eclipse-core --features mock-provider --lib -- --ignored the_real_setup_file
[ -z "$(ls "$downloads")" ] && [ -f "$image" ] && [ -x "$app/Contents/MacOS/eclipse-desktop" ] || fail "The wrong files were deleted."
rmdir "$downloads"
echo "TESTED: the disk image was recognized, closed and deleted, and nothing else."
for file in eclipse-native-host eclipse-desktop; do [ -x "$app/Contents/MacOS/$file" ] || fail "$file is missing"; done
for file in chrome-extension/manifest.json firefox-extension/manifest.json runtime/llama-server LICENSE.txt THIRD-PARTY.md licenses/application.txt licenses/llama.cpp.txt; do
  [ -e "$app/Contents/Resources/$file" ] || fail "$file is missing"
done
open "$app"
until_true runs 20
until_true '[ -f "$state" ]' 20
sleep 3
[ "$(kind)" = Foreground ] || fail "With a window it is in the Dock, not $(kind)."
echo "Windows: $(windows)"
picture first-start
grep -q "$app/Contents/MacOS/eclipse-native-host" "$support/Mozilla/NativeMessagingHosts/com.project_eclipse.host.json"
# Chrome may be started for the first time after Eclipse.
mkdir -p "$support/Google/Chrome"
until_true '[ -f "$chrome" ]' 140
grep -q "$app/Contents/MacOS/eclipse-native-host" "$chrome"

echo "--- The menu"
keys() { osascript -e "tell application \"System Events\" to keystroke \"$1\" using command down" >/dev/null 2>&1; }
if [ "$(windows)" = 1 ] && keys w; then
  until_true '[ "$(kind)" = UIElement ]' 20
  open "$app"
  until_true '[ "$(kind)" = Foreground ]' 20
  sleep 2
  echo "TESTED: the keys of the menu closed the window."
else
  echo "NOT TESTED: this computer does not allow to press keys."
fi

echo "--- Closing the window"
if osascript -e "tell application \"System Events\" to click button 1 of window 1 of (first process whose bundle identifier is \"com.project-eclipse.desktop\")" >/dev/null; then
  until_true '[ "$(kind)" = UIElement ]' 20
  runs || fail "Closing the window ended the application."
  picture menu-bar
  open "$app"
  until_true '[ "$(kind)" = Foreground ]' 20
  [ "$(process "$app" | wc -l | tr -d ' ')" = 1 ] || fail "It runs twice."
  echo "TESTED: it left the Dock without a window and came back when it was opened again."
else
  echo "NOT TESTED: this computer does not allow to close the window."
fi

echo "--- Quitting during a session"
quit
until_true '! runs' 20
python3 - "$state" "${ECLIPSE_TEST_MODEL:-}" <<'PYTHON'
import json, sys, time
file, model = sys.argv[1:]
state, now = json.load(open(file)), int(time.time() * 1000)
state["settings"]["model"]["modelPath"] = model or None
state["onboarded"] = True
state["setup"] = {"finished": True}
# Without the consent there would be nothing to check after the task, and so no model.
state["settings"]["pageReadingConsent"] = True
state["tasks"] = [{"id": "ci", "title": "Write a report about volcanoes", "active": True, "check": "confirmed"}]
state["session"] = {"id": "ci", "startedAt": now, "endsAt": now + 3600000}
json.dump(state, open(file, "w"))
PYTHON
open "$app" --args --hidden
until_true runs 20
sleep 2
echo "Hidden start: $(kind), windows: $(windows)"
if [ -n "${ECLIPSE_TEST_MODEL:-}" ]; then until_true 'pgrep -f "$app/Contents/Resources/runtime/llama-server" >/dev/null' 60; fi
picture hidden-start
quit
sleep 1
picture quit-refused
sleep 3
runs || fail "An ordinary request ended Eclipse during a session."
echo "TESTED: quitting during a session is refused."
sign_out
until_true '! runs' 20
sleep 1
if pgrep -f "$app/Contents/Resources/runtime/llama-server"; then fail "The model still runs after quitting."; fi
echo "TESTED: signing out ends Eclipse during a session, and the model too."

echo "--- The chatbar and a schedule without a task"
open "$app"
until_true runs 20
sleep 8
echo "With the chatbar: $(kind), windows: $(windows)"
picture chatbar
sign_out
until_true '! runs' 20
cp "$state" "$state.session"
python3 - "$state" <<'PYTHON'
import json, sys
state = json.load(open(sys.argv[1]))
state["session"], state["tasks"] = None, []
state["schedules"] = [{"id": "ci", "name": "Now", "days": list(range(7)), "startMinute": 1, "endMinute": 1439, "enabled": True}]
json.dump(state, open(sys.argv[1], "w"))
PYTHON
open "$app" --args --hidden
until_true runs 20
sleep 8
echo "While a schedule waits: $(kind), windows: $(windows)"
picture covered
# The chatbar has the focus. The box in the middle of the screen shows the check and its result.
places() {
  osascript -e 'set text item delimiters to " "' -e 'set found to {}' \
    -e 'tell application "System Events" to repeat with one in (windows of (first process whose bundle identifier is "com.project-eclipse.desktop"))' \
    -e 'set {{x, y}, {w, h}} to {position, size} of one' -e 'set end of found to ((w as text) & "x" & h & "@" & x & "," & y)' \
    -e 'end repeat' -e 'found as text' 2>&1
}
box() { places | tr ' ' '\n' | grep '^260x300@' || true; }
shown() { local now; now=$(box); [ -n "$now" ] && [[ "$now" != *-20000* ]]; }
if osascript -e 'tell application "System Events" to keystroke "Write a report about volcanoes"' -e 'tell application "System Events" to key code 36' >/dev/null 2>&1; then
  for _ in $(seq 1 40); do if shown; then break; fi; sleep 0.5; done
  shown || { echo "Windows: $(places)"; fail "No message appeared."; }
  echo "With a message: $(box)"
  picture message
  # Checking takes up to 30 seconds, and the result stays for 3 seconds.
  until_true '! shown' 90
  echo "Afterwards: $(box), $(python3 -c 'import json, sys; print([task.get("check") for task in json.load(open(sys.argv[1]))["tasks"]])' "$state")"
  picture after-message
  echo "TESTED: a message disappeared."
else
  echo "NOT TESTED: this computer does not allow to press keys."
fi
sign_out
until_true '! runs' 20
cp "$state.session" "$state"

echo "--- The end of a session"
python3 - "$state" <<'PYTHON'
import json, sys, time
state = json.load(open(sys.argv[1]))
state["session"]["endsAt"] = int(time.time() * 1000) + 20000
json.dump(state, open(sys.argv[1], "w"))
PYTHON
open "$app" --args --hidden
until_true runs 20
sleep 5
quit
sleep 3
runs || fail "An ordinary request ended Eclipse during a session."
sleep 15
quit
until_true '! runs' 20
echo "TESTED: after a session, quitting works again."
mv "$state.session" "$state"

echo "--- After a crash"
# At once, while llama.cpp looks for a GPU, and later, while it loads or has loaded the model.
for moment in "" ".*--port"; do
  open "$app" --args --hidden
  until_true runs 20
  if [ -n "${ECLIPSE_TEST_MODEL:-}" ]; then until_true "pgrep -f '$app/Contents/Resources/runtime/llama-server$moment' >/dev/null" 120; fi
  kill -9 "$(process "$app")"
  until_true '! pgrep -f "$app/Contents/Resources/runtime/llama-server"' 10
done
echo "TESTED: after a crash, llama.cpp ends too."
tail -n 30 "$support/ProjectEclipse/ai.log" || true

echo "--- Removing"
"$app/Contents/MacOS/eclipse-native-host" --unregister
[ ! -e "$chrome" ] || fail "The browser is still connected."
echo "TESTED: everything around the windows."
