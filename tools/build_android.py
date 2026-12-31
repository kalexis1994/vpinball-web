"""Build a local, debug-signed ARM64 APK with the Android SDK and Rust."""
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
APP = ROOT / "android"
ABI = "aarch64-linux-android"
WINDOWS = os.name == "nt"


def run(*args):
    subprocess.run(list(map(str, args)), check=True, cwd=ROOT)


def build_engine(ndk):
    host = {"Windows": "windows", "Darwin": "darwin", "Linux": "linux"}[platform.system()]
    tools = ndk / "toolchains/llvm/prebuilt" / f"{host}-x86_64" / "bin"
    compiler = tools / (ABI + "28-clang" + (".cmd" if WINDOWS else ""))
    os.environ["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = str(compiler)
    os.environ["CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS"] = "-C link-arg=-Wl,-z,max-page-size=16384"
    run("cargo", "build", "--locked", "--profile", "android", "--target", ABI,
        "--target-dir", TARGET, "-p", "vpw-android")
    library = TARGET / ABI / "android/libvpw_android.so"
    headers = subprocess.check_output([tools / "llvm-readelf", "-lW", library], text=True)
    segments = [line.split()[-1] for line in headers.splitlines() if line.strip().startswith("LOAD ")]
    if not segments or any(int(alignment, 16) < 16384 for alignment in segments):
        raise RuntimeError("Native library is not aligned for 16 KiB pages")
    return library


def debug_key():
    key = Path.home() / ".android/debug.keystore"
    if not key.exists():
        key.parent.mkdir(parents=True, exist_ok=True)
        run("keytool", "-genkeypair", "-keystore", key, "-storepass", "android",
            "-keypass", "android", "-alias", "androiddebugkey", "-keyalg", "RSA",
            "-validity", "10000", "-dname", "CN=Android Debug,O=Android,C=US")
    return key


def package(work, sdk, library, output):
    tools = sdk / "build-tools/36.0.0"
    android = sdk / "platforms/android-36/android.jar"
    d8 = tools / ("d8.bat" if WINDOWS else "d8")
    signer = tools / ("apksigner.bat" if WINDOWS else "apksigner")
    icon = work / "res/mipmap/icon.png"
    icon.parent.mkdir(parents=True)
    shutil.copyfile(ROOT / "web/public/icon-192.png", icon)
    resources = work / "resources.zip"
    unsigned, aligned = work / "app.apk", work / "aligned.apk"
    run(tools / "aapt2", "compile", "--dir", work / "res", "-o", resources)
    run(tools / "aapt2", "link", "-I", android, "--manifest", APP / "AndroidManifest.xml",
        "-o", unsigned, resources)
    classes = work / "classes"
    classes.mkdir()
    run("javac", "--release", "8", "-Xlint:-options", "-classpath", android,
        "-d", classes, *sorted(APP.rglob("*.java")))
    jar = work / "classes.jar"
    run("jar", "cf", jar, "-C", classes, ".")
    run(d8, "--lib", android, "--min-api", "28", "--output", work, jar)
    scripts = sorted((ROOT / "web/src/scripts").glob("*.vbs"))
    if "core.vbs" not in {p.name.lower() for p in scripts}:
        raise RuntimeError("Missing VPX script library")
    with ZipFile(unsigned, "a") as apk:
        apk.write(work / "classes.dex", "classes.dex")
        apk.write(library, "lib/arm64-v8a/libvpw_android.so")
        for script in scripts:
            apk.write(script, "assets/scripts/" + script.name, ZIP_DEFLATED)
    run(tools / "zipalign", "-P", "16", "-f", "4", unsigned, aligned)
    run(signer, "sign", "--ks", debug_key(), "--ks-key-alias", "androiddebugkey",
        "--ks-pass", "pass:android", "--out", output, aligned)
    run(signer, "verify", "--verbose", output)
    run(tools / "zipalign", "-c", "-P", "16", "4", output)
    print(f"Verified {output} ({output.stat().st_size:,} bytes, {len(scripts)} scripts)")


def main():
    sdk = Path(os.environ.get("ANDROID_HOME", Path.home() / "android-sdk"))
    ndk = Path(os.environ.get("ANDROID_NDK_HOME", Path.home() / "android-ndk-r27d"))
    if "JAVA_HOME" in os.environ:
        os.environ["PATH"] = str(Path(os.environ["JAVA_HOME"]) / "bin") + os.pathsep + os.environ["PATH"]
    library = build_engine(ndk)
    output = TARGET / "android/VPINBALL-android-arm64.apk"
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        package(Path(work), sdk, library, output)


if __name__ == "__main__":
    main()
