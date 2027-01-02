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
    saved["setup"] = {"finished": True}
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


def session_corner(process):
    """The lower right corner of the box with the task and its time."""
    boxes = [place for place in windows(process) if 30 < place[3] - place[1] < 80 and place[2] - place[0] < 500]
    boxes = [place for place in boxes if abs(place[0] + place[2] - WIDTH) > 60]
    return boxes[0][2:] if boxes else None


def work_corner():
    """Where it belongs: 16 points from the edges of the screen without the taskbar."""
    area = wintypes.RECT()
    user.SystemParametersInfoW(0x30, 0, ctypes.byref(area), 0)
    return area.right - 16, area.bottom - 16


def drag(process, across, down):
    left, top, right, bottom = next(place for place in windows(process) if place[2:] == session_corner(process))
    x, y = left + 20, top + 12
    user.SetCursorPos(x, y)
    time.sleep(0.2)
    user.mouse_event(2, 0, 0, 0, 0)
    for step in range(1, 11):
        user.SetCursorPos(x + across * step // 10, y + down * step // 10)
        time.sleep(0.05)
    time.sleep(0.3)
    user.mouse_event(4, 0, 0, 0, 0)
    time.sleep(0.3)


def many_tasks():
    """A result and the menu of the tray icon change at the same time. They once blocked each other."""
    folder = tempfile.mkdtemp(prefix="eclipse-")
    process = start(folder, alwaysShowChatbar=True)
    rounds = 60
    corners = set()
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
            corners.add(session_corner(process))
        time.sleep(2)
        known = titles(folder)
        print(f"The session was at {corners}, expected at {work_corner()}", flush=True)
        if corners != {work_corner()}:
            sys.exit("FAILED: the session window moved.")
        drag(process, -200, -150)
        wanted = (work_corner()[0] - 200, work_corner()[1] - 150)
        for number in range(10):
            click(process)
            write(f"moved {number} with a longer name")
            press(ENTER)
            time.sleep(0.7)
            if session_corner(process) != wanted:
                sys.exit(f"FAILED: after dragging, it is at {session_corner(process)}, expected at {wanted}.")
        print("TESTED: the session stays in its corner, and where the user puts it.", flush=True)
    finally:
        process.kill()
    # A frozen application shows nothing either, but it does not know the last task.
    if f"report {rounds - 1}" not in known:
        sys.exit(f"FAILED: Eclipse stopped after {len(known)} tasks.")
    print(f"TESTED: {rounds} tasks, one after the other.")


def tray_menu(process, choose=None):
    """Opens the menu of the tray icon. Returns its items and whether they are enabled. Chooses one
    also if it is disabled, as no user could."""
    name, owner, found = ctypes.create_unicode_buffer(64), wintypes.DWORD(), []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def look(window, _):
        user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
        user.GetClassNameW(wintypes.HWND(window), name, 64)
        if owner.value == process.pid and name.value == "tray_icon_app":
            found.append(window)
        return True

    user.EnumWindows(look, 0)
    icon = wintypes.HWND(found[0])
    user.SetCursorPos(WIDTH // 2, HEIGHT // 2)
    user.PostMessageW(icon, 6002, 0, 0x205)  # As tray-icon hears of a right click.
    time.sleep(1.5)
    user.FindWindowW.restype = user.SendMessageW.restype = ctypes.c_void_p
    popup = user.FindWindowW("#32768", None)
    if not popup:
        sys.exit("FAILED: the menu of the tray icon did not open.")
    menu = ctypes.c_void_p(user.SendMessageW(ctypes.c_void_p(popup), 0x1E1, None, None))  # MN_GETHMENU
    items, text = {}, ctypes.create_unicode_buffer(200)
    for index in range(user.GetMenuItemCount(menu)):
        if user.GetMenuStringW(menu, index, text, 200, 0x400):
            items[text.value] = not user.GetMenuState(menu, index, 0x400) & 3
            if choose and text.value.startswith(choose):
                user.PostMessageW(icon, 0x111, user.GetMenuItemID(menu, index), 0)  # WM_COMMAND
    press(0x1B)
    time.sleep(2)
    return items


def tray():
    """Quitting in the menu of the tray icon: not during a session, and at once after it."""
    process = start(tempfile.mkdtemp(prefix="eclipse-"), alwaysShowChatbar=True)
    try:
        before = tray_menu(process)
        click(process)
        write("write a report")
        press(ENTER)
        time.sleep(3)
        during = tray_menu(process, "Quit Eclipse")
        print(f"Before: {before}\nDuring: {during}", flush=True)
        if not before.get("Quit Eclipse") or during.get("Quit Eclipse (after the focus session)") is not False:
            sys.exit("FAILED: the menu does not show whether Eclipse can be quit.")
        if process.poll() is not None:
            sys.exit("FAILED: the menu ended Eclipse during a session.")
        if not message(process):
            sys.exit("FAILED: nothing explains why Eclipse goes on.")
        tray_menu(process, "End session")
        after = tray_menu(process, "Quit Eclipse")
        print(f"After: {after}", flush=True)
        process.wait(10)
    finally:
        process.kill()
    if not after.get("Quit Eclipse"):
        sys.exit("FAILED: quitting is not possible after the session.")
    print("TESTED: the tray icon quits Eclipse only outside of sessions.", flush=True)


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
tray()
only_by_force()
