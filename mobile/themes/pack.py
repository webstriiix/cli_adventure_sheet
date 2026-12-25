"""Packs the themes of this folder into files that the app downloads.

    python3 pack.py output/

Every theme becomes one JSON file with its style sheet, fonts, and the licenses of
the fonts. `themes-<format>.json` lists them for the app.
"""

import base64
import hashlib
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).parent
# Raise it, here and in src/theme.rs, when a change of the layout breaks themes that
# were packed before. Apps from before the change keep using the older list.
FORMAT = 1


def styled(folder):
    """The style sheet of a theme, with its pictures in it."""

    def inside(link):
        picture = base64.b64encode((folder / "images" / link[1]).read_bytes()).decode()
        return f"url(data:image/webp;base64,{picture})"

    return re.sub(r"url\(images/([\w-]+\.webp)\)", inside, (folder / "style.css").read_text())


def packed(folder):
    about = json.loads((folder / "theme.json").read_text())
    fonts = folder / "fonts"
    licenses = {font["license"] for font in about["fonts"]}
    return {
        **about,
        "format": FORMAT,
        "id": folder.name,
        "style": styled(folder),
        "fonts": [
            {
                "family": font["family"],
                "weight": font["weight"],
                "italic": font.get("italic", False),
                "woff2": base64.b64encode((fonts / font["file"]).read_bytes()).decode(),
            }
            for font in about["fonts"]
        ],
        "licenses": [(fonts / name).read_text() for name in sorted(licenses)],
    }


def main():
    output = Path(sys.argv[1])
    output.mkdir(parents=True, exist_ok=True)
    listed = []
    for about in sorted(HERE.glob("*/theme.json")):
        theme = packed(about.parent)
        if not re.fullmatch(r"[a-z][a-z0-9-]*", theme["id"]):
            raise SystemExit(f"{theme['id']}: only small letters, digits and -")
        content = json.dumps(theme, ensure_ascii=False).encode()
        sha256 = hashlib.sha256(content).hexdigest()
        # A name of its own for every content, so that a list never points at a file
        # that was replaced since.
        file = f"theme-{theme['id']}-{sha256[:12]}.json"
        (output / file).write_bytes(content)
        listed.append(
            {key: theme[key] for key in ("id", "name", "about")}
            | {"file": file, "size": len(content), "sha256": sha256}
        )
    catalog = json.dumps({"themes": listed}, indent=2, ensure_ascii=False)
    (output / f"themes-{FORMAT}.json").write_text(catalog + "\n")


if __name__ == "__main__":
    main()
