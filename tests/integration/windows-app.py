"""Uses the chatbar of the real application on Windows: windows-app.py <eclipse-desktop.exe>

The browser tests use the same pages, but without real windows. This one presses keys and looks at
the screen, so it is meant for a computer that nobody is using. Needs Pillow.
"""
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes

from PIL import ImageGrab

user = ctypes.windll.user32
user.SetProcessDPIAware()
WIDTH, HEIGHT = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
TAB, ENTER = 0x09, 0x0D


def windows(process):
    """The places of its visible windows that are on the screen."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def look(window, _):
        owner, rect = wintypes.DWORD(), wintypes.RECT()
        user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
        user.GetWindowRect(wintypes.HWND(window), ctypes.byref(rect))
        place = (rect.left, rect.top, rect.right, rect.bottom)
        here = place[0] < WIDTH and place[1] < HEIGHT and place[2] > 0 and place[3] > 0 and place[2] > place[0]
        if owner.value == process.pid and user.IsWindowVisible(wintypes.HWND(window)) and here:
            found.append(place)
        return True

    user.EnumWindows(look, 0)
    return found


def message(process):
    """The box in the middle of the screen and the number of green and red points in it."""
    for left, top, right, bottom in windows(process):
        if abs(left + right - WIDTH) < 120 and abs(top + bottom - HEIGHT) < 120:
            points = list(ImageGrab.grab((left, top, right, bottom)).convert("RGB").getdata())
            green = sum(g > r + 50 and g > b + 50 for r, g, b in points)
            red = sum(r > g + 80 and r > b + 80 for r, g, b in points)
            return {"place": (left, top, right, bottom), "green": green, "red": red}
    return None


def press(key, shift=False):
    for code, up in ([(0x10, 0)] if shift else []) + [(key, 0), (key, 2)] + ([(0x10, 2)] if shift else []):
        user.keybd_event(code, 0, up, 0)
    time.sleep(0.03)


def write(text):
    for letter in text:
        press(user.VkKeyScanW(ctypes.c_wchar(letter)) & 0xFF)


def follow(process, seconds, text):
    """Prints every change of the box and returns the last state."""
    begin, before = time.monotonic(), "nothing yet"
    while time.monotonic() - begin < seconds:
        now = message(process)
        kind = None if now is None else (now["place"], now["green"] > 200, now["red"] > 200)
        if kind != before:
            print(f"  {text}, {time.monotonic() - begin:.1f} s: {now}", flush=True)
            before = kind
        time.sleep(0.1)
    return message(process)


def main():
    folder = tempfile.mkdtemp(prefix="eclipse-")
    state = os.path.join(folder, "state.json")
    start = lambda: subprocess.Popen([sys.argv[1], "--hidden"], env={**os.environ, "ECLIPSE_DATA_DIR": folder})
    process = start()
    time.sleep(8)
    process.kill()
    process.wait()
    with open(state, encoding="utf-8") as file:
        saved = json.load(file)
    saved["onboarded"] = True
    with open(state, "w", encoding="utf-8") as file:
        json.dump(saved, file)
    process = start()
    time.sleep(10)
    problems = []
    try:
        # Twice, because the first message creates the window and the second one uses it again.
        for number in (1, 2):
            places = windows(process)
            print(f"Screen {WIDTH} x {HEIGHT}, windows: {places}", flush=True)
            # The chevron is the lowest window in the middle.
            left, top, right, bottom = max((place for place in places if abs(place[0] + place[2] - WIDTH) < 60), key=lambda place: place[3])
            user.SetCursorPos((left + right) // 2, (top + bottom) // 2)
            user.mouse_event(2, 0, 0, 0, 0)
            user.mouse_event(4, 0, 0, 0, 0)
            time.sleep(2)
            write(f"write report {number}")
            press(TAB)
            write("0")
            press(ENTER)
            if follow(process, 8, "rejected"):
                problems.append(f"The rejection {number} is still there.")
            write("30") if number == 1 else write("25")
            press(ENTER)
            if follow(process, 8, "accepted"):
                problems.append(f"The acceptance {number} is still there.")
            with open(state, encoding="utf-8") as file:
                print("  tasks:", [(task["title"], task.get("check")) for task in json.load(file)["tasks"]], flush=True)
    finally:
        process.kill()
    if problems:
        sys.exit("FAILED: " + " ".join(problems))
    print("TESTED: messages disappear.")


main()
