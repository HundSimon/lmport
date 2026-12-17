#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build an Android APK for one game pack.
#   tools/build_android.sh <game.pak> <id> [title]
#
#   game.pak  made by tools/pack.py
#   id        short lowercase id; the package becomes io.vnport.<id>
#   title     launcher label (default: the project name stored in the pack)
#
# Output: dist/<id>.apk
#
# Environment:
#   VNPORT_HOME       SDK, SDL source and build scratch (default
#                     ~/.local/share/vnport). The NDK refuses paths with
#                     spaces, so keep this outside such paths.
#   VNPORT_JAVA_HOME  JDK 17 (default /usr/lib/jvm/java-17-openjdk)
#   VNPORT_ABIS       ABIs to build (default "armeabi-v7a arm64-v8a");
#                     "x86_64" makes an emulator-only test APK
#   VNPORT_ICON       square PNG for the launcher icon (default: icon.png
#                     next to the pak, if there is one)
#   VNPORT_VERSION    integer versionCode (default 1)
#   VNPORT_VERSION_NAME  version shown to users (default 1.0.<versionCode>)
#   VNPORT_NO_SIGN=1  skip release signing (see tools/sign_apk.sh)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [ $# -lt 2 ]; then
  sed -n '3,11p' "$0" | sed 's/^# \{0,1\}//'
  exit 2
fi
pak="$(realpath "$1")"; id="$2"; title="${3:-}"
[ -f "$pak" ] || { echo "missing $pak (run tools/pack.py first)" >&2; exit 1; }
[[ "$id" =~ ^[a-z][a-z0-9_]*$ ]] || { echo "id must be lowercase letters, digits or _: $id" >&2; exit 1; }

L="${VNPORT_HOME:-$HOME/.local/share/vnport}"
SDL_VER=2.32.10
export ANDROID_HOME="$L/android-sdk" ANDROID_SDK_ROOT="$L/android-sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.3.13750724"
export ANDROID_USER_HOME="$L/android-user"
export GRADLE_USER_HOME="$L/gradle"
export JAVA_HOME="${VNPORT_JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
read -r -a ABIS <<< "${VNPORT_ABIS:-armeabi-v7a arm64-v8a}"

for need in "$ANDROID_NDK_HOME/ndk-build" "$L/SDL2-$SDL_VER/Android.mk"; do
  [ -e "$need" ] || { echo "missing $need (see README.md, Android build)" >&2; exit 1; }
done

# 1. SDL2 (once).
need_sdl=0
for abi in "${ABIS[@]}"; do [ -f "$L/sdl-build/libs/$abi/libSDL2.so" ] || need_sdl=1; done
if [ $need_sdl = 1 ]; then
  mkdir -p "$L/sdl-build/jni"
  printf 'APP_ABI := %s\nAPP_PLATFORM := android-21\nAPP_STL := c++_shared\nAPP_OPTIM := release\n' "armeabi-v7a arm64-v8a x86_64" > "$L/sdl-build/jni/Application.mk"
  echo "include \$(call my-dir)/../../SDL2-$SDL_VER/Android.mk" > "$L/sdl-build/jni/Android.mk"
  (cd "$L/sdl-build" && "$ANDROID_NDK_HOME/ndk-build" NDK_PROJECT_PATH=. -j"$(nproc)")
fi

# 2. The player (libmain.so) and the native libs the APK ships.
LIBS="$ROOT/android/app/libs"
mkdir -p "$LIBS"
find "$LIBS" -name "*.so" -delete
for abi in "${ABIS[@]}"; do
  (cd "$ROOT/player" && RUSTFLAGS="-L $L/sdl-build/libs/$abi" \
    cargo ndk -t "$abi" -P 21 -o "$L/jnilibs" build --release -p vnapp --lib)
  mkdir -p "$LIBS/$abi"
  cp "$L/sdl-build/libs/$abi/libSDL2.so" "$L/sdl-build/libs/$abi/libc++_shared.so" \
     "$L/jnilibs/$abi/libmain.so" "$LIBS/$abi/"
done
echo "sdk.dir=$ANDROID_HOME" > "$ROOT/android/local.properties"

# 3. Stage the pack (and icon) and build the APK.
if [ -z "$title" ]; then
  title="$(cd "$ROOT" && uv run python -c "
import sys, json; sys.path.insert(0, 'tools')
from pack import read_pak
print(json.loads(read_pak(sys.argv[1])['game.json'])['title'])" "$pak")"
fi
stage="$L/stage/$id"
rm -rf "$stage"
mkdir -p "$stage/assets"
ln -f "$pak" "$stage/assets/game.pak" 2>/dev/null || cp --reflink=auto "$pak" "$stage/assets/game.pak"
# Launcher icon: VNPORT_ICON, else the icon.png the packer left next to
# the pak; scaled once per density and shipped as mipmap/game_icon.
icon="${VNPORT_ICON:-$(dirname "$pak")/icon.png}"
rm -rf "$stage/res"
if [ -f "$icon" ]; then
  (cd "$ROOT" && uv run python - "$icon" "$stage/res" <<'PY'
import sys
from pathlib import Path
from PIL import Image
src = Image.open(sys.argv[1]).convert("RGBA")
for d, px in [("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)]:
    out = Path(sys.argv[2]) / f"mipmap-{d}"
    out.mkdir(parents=True, exist_ok=True)
    src.resize((px, px), Image.LANCZOS).save(out / "game_icon.png")
PY
  )
fi
echo "== $id: $title"
(cd "$ROOT/android" && ./gradlew --no-daemon -q assembleRelease \
   -PgameId="$id" -PgameTitle="$title" -PgameDir="$stage" -Pabis="${ABIS[*]}" \
   -PgameVersion="${VNPORT_VERSION:-1}" -PgameVersionName="${VNPORT_VERSION_NAME:-1.0.${VNPORT_VERSION:-1}}")
mkdir -p "$ROOT/dist"
suffix=""; [ "${ABIS[*]}" = "armeabi-v7a arm64-v8a" ] || suffix="-${ABIS[*]// /-}"
out="$ROOT/dist/$id$suffix.apk"
cp "$ROOT/android/app/build/outputs/apk/release/app-release.apk" "$out"
# Release APKs get your key when one is set up; otherwise they keep the
# debug key Gradle used, which installs fine for testing.
if [ -z "$suffix" ] && [ "${VNPORT_NO_SIGN:-}" != 1 ]; then
  if [ -f "${VNPORT_KS:-$L/signing/vnport-release.p12}" ]; then
    "$ROOT/tools/sign_apk.sh" "$out"
  else
    echo "no release keystore; $out is signed with the debug key"
  fi
fi
ls -la "$out"
