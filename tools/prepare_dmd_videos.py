"""Prepare a separate browser import ZIP with WebM video for legacy DMD scripts."""

import argparse
import shutil
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path
from zipfile import ZipFile


@contextmanager
def new_archive(path):
    # Refuse to replace a download and discard incomplete output on codec errors.
    stream = path.open("xb")
    try:
        with stream, ZipFile(stream, "w") as archive:
            yield archive
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def convert(source, target, ffmpeg, folder):
    video = folder / "video.webm"
    subprocess.run(
        [ffmpeg, "-nostdin", "-loglevel", "error", "-y", "-protocol_whitelist", "pipe",
         "-f", "asf", "-i", "pipe:0", "-map", "0:v:0", "-an", "-vf",
         "scale=w='min(512,iw)':h='min(512,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
         "-c:v", "libvpx", "-pix_fmt", "yuv420p", "-threads", "4", "-deadline", "realtime",
         "-cpu-used", "5", "-crf", "10", "-b:v", "1M", str(video)],
        input=source.read(), check=True, timeout=120,
    )
    if video.stat().st_size > 32 << 20:
        raise ValueError("Converted DMD clip exceeds the browser import limit")
    with video.open("rb") as clip:
        shutil.copyfileobj(clip, target)


def prepare(archive, output, ffmpeg):
    count = 0
    with tempfile.TemporaryDirectory() as folder, ZipFile(archive) as source:
        names = {entry.filename.lower() for entry in source.infolist()}
        with new_archive(output) as target:
            for entry in source.infolist():
                name = entry.filename
                if entry.is_dir() or "__MACOSX" in name.split("/") or Path(name).name.startswith("._"):
                    continue
                path = name.lower()
                legacy = path.endswith(".wmv") and any(
                    part.endswith((".ultradmd", ".flexdmd")) for part in path.split("/")[:-1]
                )
                if legacy and path + ".webm" in names:
                    continue
                if legacy and entry.file_size > 32 << 20:
                    raise ValueError(f"DMD source clip exceeds 32 MiB: {name}")
                with source.open(entry) as src, target.open(name + ".webm" if legacy else name, "w") as dst:
                    if legacy:
                        convert(src, dst, ffmpeg, Path(folder))
                        count += 1
                    else:
                        shutil.copyfileobj(src, dst)
    print(f"Converted {count} DMD videos into {output}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    args = parser.parse_args()
    prepare(args.archive, args.output, args.ffmpeg)
