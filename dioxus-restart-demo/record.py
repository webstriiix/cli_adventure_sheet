"""Films the app while Android ends its screens: record.py app.apk output/"""

import re
import subprocess
import sys
import time
from pathlib import Path

PACKAGE = "com.example.restartdemo"


def adb(*args, check=True):
    done = subprocess.run(["adb", *args], capture_output=True, timeout=120, check=check)
    return done.stdout.decode(errors="replace")


def center_of(text):
    for _ in range(60):
        adb("shell", "uiautomator", "dump", "/sdcard/s.xml", check=False)
        screen = adb("shell", "cat", "/sdcard/s.xml", check=False)
        found = re.search(rf'text="{text}"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', screen)
        if found:
            x1, y1, x2, y2 = map(int, found.groups())
            return str((x1 + x2) // 2), str((y1 + y2) // 2)
        time.sleep(1)
    raise SystemExit(f"Never saw {text!r}: {screen}")


def film(name, output, trigger):
    adb("shell", "am", "force-stop", PACKAGE)
    adb("shell", "cmd", "uimode", "night", "no")
    time.sleep(4)
    adb("logcat", "-c")
    launch = ["shell", "monkey", "-p", PACKAGE, "-c", "android.intent.category.LAUNCHER", "1"]
    adb(*launch)
    button = center_of("Add one")

    started = time.time()
    video = subprocess.Popen(["adb", "shell", "screenrecord", "--time-limit", "40", f"/sdcard/{name}.mp4"])
    events = []

    def note(what):
        pid = adb("shell", "pidof", PACKAGE, check=False).strip() or "none"
        events.append(f"{time.time() - started:.1f}s {what} (process: {pid})")

    time.sleep(4)
    for number in range(1, 4):
        adb("shell", "input", "tap", *button)
        note(f"tap {number}")
        time.sleep(1.5)
    note("before the trigger")
    trigger()
    note("trigger sent")
    for _ in range(8):
        time.sleep(1)
        note("waiting")
    adb(*launch)
    note("opened again from the launcher")
    video.wait(timeout=60)
    note("end")
    adb("pull", f"/sdcard/{name}.mp4", str(output))
    (output / f"{name}.txt").write_text("\n".join(events) + "\n")
    (output / f"{name}.log").write_text(adb("logcat", "-d"))
    (output / f"{name}-crash.log").write_text(adb("logcat", "-b", "crash", "-d"))
    print(name, *events, sep="\n  ")


def main():
    apk, output = sys.argv[1], Path(sys.argv[2])
    output.mkdir(parents=True, exist_ok=True)
    adb("install", "-r", apk)
    film("dark-theme", output, lambda: adb("shell", "cmd", "uimode", "night", "yes"))
    film("back-button", output, lambda: adb("shell", "input", "keyevent", "KEYCODE_BACK"))


main()
