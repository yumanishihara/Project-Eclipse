"""Prints the visible windows of a process that are on the screen: windows-of.py <process id>"""
import ctypes
import json
import sys
from ctypes import wintypes

user = ctypes.windll.user32
user.SetProcessDPIAware()
width, height = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
found = []


@ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
def look(window, _):
    owner, rect = wintypes.DWORD(), wintypes.RECT()
    user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
    user.GetWindowRect(wintypes.HWND(window), ctypes.byref(rect))
    here = rect.left < width and rect.top < height and rect.right > 0 and rect.bottom > 0
    if owner.value == int(sys.argv[1]) and user.IsWindowVisible(wintypes.HWND(window)) and here and rect.right > rect.left:
        centre = (rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2
        middle = abs(centre[0] - width / 2) < 60 and abs(centre[1] - height / 2) < 60
        found.append({"place": [rect.left, rect.top, rect.right, rect.bottom], "middle": middle})
    return True


user.EnumWindows(look, 0)
print(json.dumps(found))
