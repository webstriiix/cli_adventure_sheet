"""Plays through the app on a running emulator, against `fake_server.py`.

    python3 run.py app.apk pictures/
"""

import re
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).parent
PACKAGE = "com.webstriix.adventuresheet"
PORT = 8099


def adb(*args, **options):
    return subprocess.run(
        ["adb", *args], check=True, capture_output=True, timeout=120, **options
    ).stdout


def shell(*args):
    return adb("shell", *args).decode(errors="replace")


def nodes():
    """(text, class, center) of everything on screen."""
    try:
        shell("uiautomator", "dump", "/sdcard/screen.xml")
        root = ET.fromstring(shell("cat", "/sdcard/screen.xml"))
    except (subprocess.CalledProcessError, ET.ParseError):
        return []  # The screen was still moving.
    found = []
    for node in root.iter("node"):
        x1, y1, x2, y2 = map(int, re.findall(r"-?\d+", node.get("bounds")))
        text = node.get("text") or node.get("content-desc") or ""
        found.append((text, node.get("class"), ((x1 + x2) // 2, (y1 + y2) // 2)))
    return found


def wait_for(text, seconds=60, passing=False):
    """The center of what shows this text, once it has stopped moving.

    A `passing` message is gone after five seconds, so seeing it once is enough.
    """
    end = time.time() + seconds
    seen = []
    before = None
    while time.time() < end:
        seen = nodes()
        now = next((center for shown, _, center in seen if re.search(text, shown)), None)
        if now and (passing or now == before):
            return now
        before = now
        time.sleep(0.5)
    raise SystemExit(f"Never saw {text!r}. On screen: {[t for t, *_ in seen if t]}")


def tap(center):
    shell("input", "tap", *map(str, center))
    time.sleep(0.7)


def wait_for_keyboard(shown):
    """Whether the keyboard got there. Slow emulators need seconds for it."""
    end = time.time() + 30
    while time.time() < end:
        if f"mInputShown={str(shown).lower()}" in shell("dumpsys", "input_method"):
            time.sleep(1)
            return True
        time.sleep(0.5)
    print(f"The keyboard did not {'open' if shown else 'close'}")
    return False


def type_in_field(index, text):
    fields = [center for _, kind, center in nodes() if kind == "android.widget.EditText"]
    tap(fields[index])
    shell("input", "text", text)
    time.sleep(0.7)


def start_app():
    shell(
        "am", "start", "-W",
        "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER",
        "-n", f"{PACKAGE}/dev.dioxus.main.MainActivity",
    )


def download(theme):
    tap(wait_for(f"^{theme}"))
    # Only a theme that is on the phone has no size.
    end = time.time() + 60
    while any("Download" in text and theme in text for text, *_ in nodes()):
        if time.time() > end:
            raise SystemExit(f"The theme {theme} did not arrive")
        time.sleep(1)


def installed_at():
    return re.search(r"lastUpdateTime=.*", shell("dumpsys", "package", PACKAGE))[0]


def play(picture):
    start_app()
    wait_for("Server address")
    picture("server")
    type_in_field(0, f"10.0.2.2:{PORT}")
    shell("input", "keyevent", "ENTER")

    wait_for("Password")
    type_in_field(0, "player@example.com")
    type_in_field(1, "secret")
    picture("login")
    shell("input", "keyevent", "ENTER")

    tap_target = wait_for("Mira Thornwick")
    picture("characters-plain")

    print("A theme is downloaded, and put on")
    tap(wait_for("^Theme$"))
    picture("theme-offered")
    download("Poster")
    picture("theme-downloaded")
    shell("input", "keyevent", "BACK")
    time.sleep(1)
    tap_target = wait_for("Mira Thornwick")
    picture("characters")
    tap(tap_target)

    hp = wait_for("Hit points")
    picture("sheet")
    tap(hp)
    wait_for("Amount")
    keyboard = wait_for_keyboard(shown=True)
    shell("input", "text", "8")
    time.sleep(1)
    picture("hit-points")
    # While it moves, Android can report where a button was before.
    if keyboard:
        shell("input", "keyevent", "BACK")
        wait_for_keyboard(shown=False)
    tap(wait_for("^Damage$"))
    # The message about it can be gone before a slow emulator reports it.
    wait_for("Hit points 49 / 69")
    picture("after-damage")

    print("Every tab opens")
    for tab, content in [
        ("Actions", "Bent Sword"),
        ("Items", "Ring of Tea"),
        ("Spells", "Spell slots"),
        ("Features", "Page Turner"),
        ("More", "Languages"),
    ]:
        tap(wait_for(f"^{tab}$"))
        wait_for(content)
        picture(tab.lower())
    print("A long text stays whole")
    tap(wait_for("^Features$"))
    tap(wait_for("Page Turner"))
    wait_for("^Loose pages:$")
    picture("feature-text")
    tap(wait_for("^More$"))
    print("Another theme, and back")
    tap(wait_for("^Theme$"))
    picture("themes")
    tap(wait_for("^Plain"))
    picture("themes-plain")
    tap(wait_for("^Stats$"))
    wait_for("Hit points")
    picture("sheet-plain")
    tap(wait_for("^More$"))
    tap(wait_for("^Theme$"))
    tap(wait_for("^Poster"))
    print("Every screen in the third theme")
    download("Banner")
    picture("banner-more")
    for tab, content in [
        ("Actions", "Bent Sword"),
        ("Items", "Ring of Tea"),
        ("Spells", "Spell slots"),
        ("Features", "Page Turner"),
        ("Stats", "Hit points"),
    ]:
        tap(wait_for(f"^{tab}$"))
        wait_for(content)
        picture(f"banner-{tab.lower()}")
    shell("input", "swipe", "500", "1700", "500", "700", "600")
    time.sleep(2)
    picture("banner-abilities")
    tap(wait_for("^Actions$"))
    tap(wait_for("^Roll Bent Sword attack"))
    wait_for("^Again$")
    picture("banner-dice")
    shell("input", "keyevent", "BACK")
    time.sleep(1)
    tap(wait_for("^More$"))
    tap(wait_for("^Theme$"))
    tap(wait_for("^Poster"))
    tap(wait_for("^Items$"))
    tap(wait_for("Ring of Tea"))
    tap(wait_for("Equip$"))
    wait_for("● Equipped")
    picture("item")
    shell("input", "keyevent", "BACK")
    time.sleep(1)
    tap(wait_for("^Stats$"))

    print("The dice roll over the screen, and the back button puts them away")
    shell("input", "tap", *map(str, wait_for("^Roll Initiative")))
    start = time.time()
    for i in range(3):
        picture(f"dice-{i}")
    tap(wait_for("^Again$"))
    print(f"The dice took at most {time.time() - start:.0f} s")
    wait_for("^Again$")
    picture("dice-result")
    tap(wait_for("^Advantage$"))
    wait_for("^Disadvantage$")
    wait_for("^Normal$")
    picture("dice-advantage")
    shell("input", "keyevent", "BACK")
    time.sleep(1)
    tap(wait_for("^Actions$"))
    tap(wait_for("^Roll Bent Sword attack"))
    tap(wait_for("^(Damage|Critical)$"))
    wait_for("Bent Sword .*damage")
    wait_for("^Again$")
    picture("dice-damage")
    tap(wait_for("^Close$"))
    tap(wait_for("^Stats$"))

    print("The server falls asleep, and the browser wakes it")
    urllib.request.urlopen(f"http://127.0.0.1:{PORT}/api/v1/sleep").close()
    tap(wait_for("Hit points"))
    wait_for("Amount")
    keyboard = wait_for_keyboard(shown=True)
    shell("input", "text", "3")
    time.sleep(1)
    if keyboard:
        shell("input", "keyevent", "BACK")
        wait_for_keyboard(shown=False)
    tap(wait_for("^Damage$"))
    wait_for("The server is asleep")
    if any(text == "Amount" for text, *_ in nodes()):
        shell("input", "keyevent", "BACK")
        time.sleep(1)
    wait_for("Hit points 49 / 69")
    picture("asleep")
    tap(wait_for("^Wake it up$"))
    time.sleep(8)
    picture("browser")
    front = re.search(r"ResumedActivity.*", shell("dumpsys", "activity", "activities"))
    print(f"In front: {front and front[0]}")
    if not front or PACKAGE in front[0]:
        raise SystemExit("The browser did not open")
    # A new browser may first ask to accept its terms, so open the page here too.
    page = urllib.request.Request(
        f"http://127.0.0.1:{PORT}/api/v1/check_health", headers={"User-Agent": "Mozilla/5.0"}
    )
    urllib.request.urlopen(page).close()
    start_app()
    end = time.time() + 60
    while any("server" in text for text, *_ in nodes()):
        if time.time() > end:
            raise SystemExit("The app did not notice that the server is up")
        time.sleep(1)
    wait_for("Hit points 49 / 69")
    picture("awake")

    print("The back button closes the dialog, then the sheet")
    tap(wait_for("Hit points"))
    wait_for("Amount")
    shell("input", "keyevent", "BACK")  # The keyboard.
    time.sleep(1)
    if any(text == "Amount" for text, *_ in nodes()):
        shell("input", "keyevent", "BACK")
    time.sleep(1)
    wait_for("Hit points")
    shell("input", "keyevent", "BACK")
    wait_for("Tobin")

    print("Death saves can be marked by hand")
    tap(wait_for("Tobin"))
    tap(wait_for("^Successes 2$"))
    wait_for("Death successes: 2", passing=True)
    tap(wait_for("^Failures 1$"))
    wait_for("Death fails: 1", passing=True)
    picture("death-saves")
    shell("input", "keyevent", "BACK")
    wait_for("Mira")

    print("Leaving with the back button and coming back")
    shell("input", "keyevent", "BACK")
    time.sleep(3)
    start_app()
    wait_for("49/69")

    print("The system dark theme changes while the app is open")
    shell("cmd", "uimode", "night", "yes")
    time.sleep(3)
    tap(wait_for("Mira Thornwick"))
    wait_for("Hit points")
    shell("cmd", "uimode", "night", "no")
    time.sleep(3)
    wait_for("Hit points")

    print("Bold text changes while the app is open")
    shell("settings", "put", "secure", "font_weight_adjustment", "300")
    time.sleep(3)
    wait_for("Hit points")
    shell("settings", "put", "secure", "font_weight_adjustment", "0")

    print("The system colors change, which starts the screens again")
    before = shell("pidof", PACKAGE).strip()
    colors = '{"android.theme.customization.system_palette":"00AA55",' \
        '"android.theme.customization.color_source":"preset"}'
    shell("settings", "put", "secure", "theme_customization_overlay_packages", f"'{colors}'")
    time.sleep(8)
    wait_for("Mira Thornwick")
    print(f"Process {before} before, {shell('pidof', PACKAGE).strip()} after")
    picture("new-colors")

    print("Swiped away from the recent apps, and opened again")
    tasks = shell("dumpsys", "activity", "activities")
    task = re.search(rf"Task\{{\w+ #(\d+) .*{re.escape(PACKAGE)}", tasks)
    shell("am", "stack", "remove", task[1])
    time.sleep(3)
    start_app()
    wait_for("49/69")

    print("A new start keeps the login")
    shell("am", "force-stop", PACKAGE)
    start_app()
    wait_for("49/69")
    picture("restarted")

    print("The update button installs a new version")
    before = installed_at()
    shell("appops", "set", PACKAGE, "REQUEST_INSTALL_PACKAGES", "allow")
    # The permission can close the app.
    start_app()
    tap(wait_for("^Update to 99.0.0"))
    # The button of Android's own dialog.
    install = wait_for("^(Update|UPDATE|Install|INSTALL)$", seconds=120)
    picture("update")
    tap(install)
    end = time.time() + 120
    while installed_at() == before:
        if time.time() > end:
            raise SystemExit("The update was not installed")
        time.sleep(2)
    # Android's dialog is in front of the app until the installation has ended.
    opened = wait_for("^(Open|OPEN)$")
    picture("updated")
    tap(opened)
    wait_for("49/69")


def print_app_log(log):
    """What the app itself logged, and why it crashed if it did."""
    pids = set(re.findall(rf"Start proc (\d+):{PACKAGE}", log))
    for line in log.splitlines():
        fields = line.split(maxsplit=5)
        crash = re.search(r" F DEBUG | E AndroidRuntime|RustStdoutStderr", line)
        if "glBind" in line:
            continue
        if crash or (len(fields) > 4 and fields[2] in pids and fields[4] in "WEF"):
            print(line[:300])


def main():
    apk, pictures = sys.argv[1], Path(sys.argv[2])
    pictures.mkdir(parents=True, exist_ok=True)

    def picture(name):
        (pictures / f"{name}.png").write_bytes(adb("exec-out", "screencap", "-p"))

    server = subprocess.Popen([sys.executable, HERE / "fake_server.py", str(PORT), "0", apk])
    try:
        adb("install", "-r", apk)
        adb("logcat", "-c")
        play(picture)
    finally:
        server.terminate()
        picture("last")
        log = adb("logcat", "-d").decode(errors="replace")
        (pictures / "logcat.txt").write_text(log)
        print_app_log(log)


if __name__ == "__main__":
    main()
