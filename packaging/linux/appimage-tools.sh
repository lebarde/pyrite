#!/bin/sh
# Downloads appimagetool (for this machine) and the AppImage runtime (for the package's
# processor) into DIR, at pinned versions checked by their SHA-256, then prints the variables
# `cargo xtask package` reads. Used by .github/workflows/release.yml.
#
#   packaging/linux/appimage-tools.sh TOOL_ARCH RUNTIME_ARCH DIR >> "$GITHUB_ENV"
#
# TOOL_ARCH: x86_64 or aarch64. RUNTIME_ARCH: x86_64, aarch64, armhf or i686.
# To move to newer versions: change the version, download, and replace the sums.
set -eu
tool_version=1.9.1
runtime_version=20251108

tool_sum() {
  case "$1" in
    x86_64) echo ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 ;;
    aarch64) echo f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158 ;;
    *) echo "appimage-tools: no appimagetool for $1" >&2; exit 2 ;;
  esac
}
runtime_sum() {
  case "$1" in
    x86_64) echo 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64) echo 00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
    armhf) echo e9060d37577b8a29914ec12d8740add24e19ff29012fb1fa0f60daf62db0688d ;;
    i686) echo e72ea0b140a0a16e680713238a6f30aad278b62c4ca17919c554864124515498 ;;
    *) echo "appimage-tools: no AppImage runtime for $1" >&2; exit 2 ;;
  esac
}

fetch() { # URL FILE SUM
  curl -fsSL --retry 3 -o "$2" "$1"
  echo "$3  $2" | sha256sum -c - >&2
}

[ $# -eq 3 ] || { echo "usage: $0 TOOL_ARCH RUNTIME_ARCH DIR" >&2; exit 2; }
mkdir -p "$3"
tool="$3/appimagetool-$1.AppImage"
runtime="$3/runtime-$2"
fetch "https://github.com/AppImage/appimagetool/releases/download/$tool_version/appimagetool-$1.AppImage" "$tool" "$(tool_sum "$1")"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_version/runtime-$2" "$runtime" "$(runtime_sum "$2")"
chmod +x "$tool"
echo "APPIMAGETOOL=$tool"
echo "APPIMAGE_RUNTIME=$runtime"
# Containers and CI machines have no FUSE: the tool unpacks itself instead of mounting.
echo "APPIMAGE_EXTRACT_AND_RUN=1"
