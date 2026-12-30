"""Compare the four browser exports with their original local ZIP archives."""

import hashlib
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import zipfile


ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "target" / "release" / ("vpw-package.exe" if os.name == "nt" else "vpw-package")


def digest(stream):
    result = hashlib.sha256()
    while chunk := stream.read(1 << 20):
        result.update(chunk)
    return result.hexdigest()


def entries(archive):
    for entry in archive.infolist():
        if entry.is_dir() or entry.filename.startswith("__MACOSX/"):
            continue
        with archive.open(entry) as source:
            yield entry.filename, digest(source)


def display_files(data):
    offset = 0
    while offset < len(data):
        length, size = struct.unpack_from("<HI", data, offset)
        offset += 6
        name = data[offset:offset + length].decode()
        offset += length
        yield name, hashlib.sha256(data[offset:offset + size]).hexdigest()
        offset += size
    if offset != len(data):
        raise ValueError("Invalid display payload")


def verify(name):
    path = ROOT / "target" / "media-check" / (name + ".vpb")
    prefix = "VPW_" + name.upper()
    subprocess.run([TOOL, "verify", path], check=True, stdout=subprocess.DEVNULL)
    index = json.loads(subprocess.check_output([TOOL, "list", path]))
    files = {file["path"]: file for file in index["files"]}
    actual = {key: file["sha256"] for key, file in files.items() if file["role"] != "media"}
    with path.open("rb") as bundle:
        def payload(key):
            file = files[key]
            if file["codec"] != "stored":
                raise ValueError(key)
            bundle.seek(file["offset"])
            return bundle.read(file["stored_size"])

        directory = json.loads(payload("media.json"))
        if directory["display"]:
            actual.update(display_files(payload("display.dmdpack")))
        if directory["files"]:
            data = memoryview(payload("companions.bin"))
            for file in directory["files"]:
                key = ("MUSIC/" if file["kind"] == "music" else "") + file["path"]
                actual[key] = hashlib.sha256(data[:file["size"]]).hexdigest()
                data = data[file["size"]:]
            if data:
                raise ValueError("Unexpected companion bytes")
        if name in ("nirvana", "tna"):
            with open(os.environ[prefix + "_PACK"], "rb") as source:
                if digest(source) != files["pinup.pupzip"]["sha256"]:
                    raise ValueError("PuP archive changed")
        elif name == "opm":
            with zipfile.ZipFile(io.BytesIO(payload("pinup.pupzip"))) as pack:
                actual.update(entries(pack))

    with zipfile.ZipFile(os.environ[prefix + "_ZIP"]) as archive:
        expected = {key.removeprefix("Table/"): value for key, value in entries(archive)}
    changed = [key for key in expected if expected[key] != actual.get(key)]
    extras = [key for key in actual if key not in expected and not key.endswith(".webm")]
    if changed or extras:
        raise ValueError((name, changed[:10], extras[:10]))
    print(f"{name}: {len(expected)} source files matched, {len(actual) - len(expected)} playback copies")


if __name__ == "__main__":
    for fixture in ("nirvana", "tna", "opm", "got"):
        verify(fixture)
