"""Copies a .glb without the animations that the app does not play.

Usage: python3 tools/shrink_glb.py FROM.glb TO.glb CLIP [CLIP ...]

The KayKit characters come with 76 to 95 clips, which are most of their size.
"""

import json
import struct
import sys


def main(source, target, clips):
    data = open(source, "rb").read()
    length = struct.unpack("<I", data[12:16])[0]
    gltf = json.loads(data[20 : 20 + length])
    binary = data[20 + length + 8 :]

    gltf["animations"] = [a for a in gltf["animations"] if a["name"] in clips]
    missing = set(clips) - {a["name"] for a in gltf["animations"]}
    if missing:
        sys.exit(f"{source} has no {', '.join(sorted(missing))}")

    # Every place that names an accessor.
    places = []
    for mesh in gltf["meshes"]:
        for part in mesh["primitives"]:
            places += [(part["attributes"], key) for key in part["attributes"]]
            if "indices" in part:
                places.append((part, "indices"))
    for skin in gltf.get("skins", []):
        places.append((skin, "inverseBindMatrices"))
    for animation in gltf["animations"]:
        for sampler in animation["samplers"]:
            places += [(sampler, "input"), (sampler, "output")]
    used = sorted({owner[key] for owner, key in places})
    new = {old: i for i, old in enumerate(used)}
    for owner, key in places:
        owner[key] = new[owner[key]]
    gltf["accessors"] = [gltf["accessors"][i] for i in used]

    # The same for the pieces of the binary part, which are then packed again.
    places = [(a, "bufferView") for a in gltf["accessors"] if "bufferView" in a]
    places += [(i, "bufferView") for i in gltf.get("images", []) if "bufferView" in i]
    used = sorted({owner[key] for owner, key in places})
    new = {old: i for i, old in enumerate(used)}
    for owner, key in places:
        owner[key] = new[owner[key]]
    views, packed = [], bytearray()
    for i in used:
        view = gltf["bufferViews"][i]
        start = view.get("byteOffset", 0)
        packed += bytes(-len(packed) % 4)
        view["byteOffset"], old = len(packed), start
        packed += binary[old : old + view["byteLength"]]
        views.append(view)
    gltf["bufferViews"] = views
    packed += bytes(-len(packed) % 4)
    gltf["buffers"] = [{"byteLength": len(packed)}]

    text = json.dumps(gltf, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    total = 12 + 8 + len(text) + 8 + len(packed)
    with open(target, "wb") as out:
        out.write(b"glTF" + struct.pack("<II", 2, total))
        out.write(struct.pack("<I", len(text)) + b"JSON" + text)
        out.write(struct.pack("<I", len(packed)) + b"BIN\0" + packed)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
