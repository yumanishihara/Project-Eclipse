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
            data = ImageGrab.grab((left, top, right, bottom)).convert("RGB").tobytes()
            points = list(zip(data[::3], data[1::3], data[2::3]))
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


def start(folder, **settings):
    """Starts Eclipse without the first start and with changed settings."""
    state = os.path.join(folder, "state.json")
    run = lambda: subprocess.Popen([sys.argv[1], "--hidden"], env={**os.environ, "ECLIPSE_DATA_DIR": folder})
    process = run()
    time.sleep(8)
    process.kill()
    process.wait()
    with open(state, encoding="utf-8") as file:
        saved = json.load(file)
    saved["onboarded"] = True
    saved["settings"].update(settings)
    with open(state, "w", encoding="utf-8") as file:
        json.dump(saved, file)
    process = run()
    time.sleep(10)
    print(f"Screen {WIDTH} x {HEIGHT}, windows: {windows(process)}", flush=True)
    return process


def click(process):
    """The chevron or the chatbar is the lowest window in the middle."""
    places = [place for place in windows(process) if abs(place[0] + place[2] - WIDTH) < 60]
    left, top, right, bottom = max(places, key=lambda place: place[3])
    user.SetCursorPos((left + right) // 2, bottom - min(bottom - top, 60) // 2)
    user.mouse_event(2, 0, 0, 0, 0)
    user.mouse_event(4, 0, 0, 0, 0)
    time.sleep(0.3)


def titles(folder):
    with open(os.path.join(folder, "state.json"), encoding="utf-8") as file:
        return [task["title"] for task in json.load(file)["tasks"]]


def results_disappear():
    process = start(tempfile.mkdtemp(prefix="eclipse-"))
    try:
        click(process)
        time.sleep(2)
        write("write a report")
        press(TAB)
        write("0")
        press(ENTER)
        rejected = follow(process, 6, "rejected")
        write("30")
        press(ENTER)
        accepted = follow(process, 4, "accepted")
    finally:
        process.kill()
    if rejected or accepted:
        sys.exit("FAILED: a result is still there.")
    print("TESTED: results disappear.", flush=True)


def many_tasks():
    """A result and the menu of the tray icon change at the same time. They once blocked each other."""
    folder = tempfile.mkdtemp(prefix="eclipse-")
    process = start(folder, alwaysShowChatbar=True)
    rounds = 60
    try:
        for number in range(rounds):
            click(process)
            write(f"report {number}")
            press(ENTER)
            time.sleep(1.2)
            end = time.monotonic() + 5
            while message(process) and time.monotonic() < end:
                time.sleep(0.1)
            if message(process):
                sys.exit(f"FAILED: the result of task {number} is still there: {windows(process)}")
        time.sleep(2)
        known = titles(folder)
    finally:
        process.kill()
    # A frozen application shows nothing either, but it does not know the last task.
    if f"report {rounds - 1}" not in known:
        sys.exit(f"FAILED: Eclipse stopped after {len(known)} tasks.")
    print(f"TESTED: {rounds} tasks, one after the other.")


def only_by_force():
    """During a session, closing every window ends nothing. Signing out and Task Manager still work."""
    folder = tempfile.mkdtemp(prefix="eclipse-")
    process = start(folder, alwaysShowChatbar=True)
    try:
        click(process)
        write("write a report")
        press(ENTER)
        time.sleep(3)
        with open(os.path.join(folder, "state.json"), encoding="utf-8") as file:
            if not json.load(file)["session"]:
                sys.exit("FAILED: the session did not begin.")
        handles = []
        owner = ctypes.c_ulong()

        @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
        def add(handle, _):
            user.GetWindowThreadProcessId(ctypes.c_void_p(handle), ctypes.byref(owner))
            if owner.value == process.pid:
                handles.append(handle)
            return True

        user.EnumWindows(add, None)
        answer = ctypes.c_size_t()
        for handle in handles:
            # WM_QUERYENDSESSION: Windows asks whether it may sign out.
            sent = user.SendMessageTimeoutW(ctypes.c_void_p(handle), 0x11, None, None, 2, 5000, ctypes.byref(answer))
            if not sent or not answer.value:
                sys.exit("FAILED: a window holds up signing out.")
        for handle in handles:
            user.PostMessageW(ctypes.c_void_p(handle), 0x10, None, None)  # WM_CLOSE
        time.sleep(4)
        if process.poll() is not None:
            sys.exit("FAILED: closing the windows ended Eclipse.")
        if not any(bottom - top > 50 for _, top, _, bottom in windows(process)):
            sys.exit("FAILED: the chatbar is gone.")
        print(f"Afterwards, {len(handles)} windows were asked to close: {windows(process)}", flush=True)
    finally:
        process.kill()  # As "End task" in Task Manager.
    process.wait(10)
    time.sleep(5)
    left = subprocess.run(["tasklist"], capture_output=True, text=True).stdout.lower()
    if "eclipse-desktop" in left or "llama-server" in left:
        sys.exit("FAILED: something runs after the end by force.")
    print("TESTED: closing windows does not end a session, and the end by force does.")


results_disappear()
many_tasks()
only_by_force()
