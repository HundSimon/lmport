# vnport

vnport runs games made with LiveMaker (LiveNovel) without the original
Windows runtime. It has two parts. A set of Python tools unpacks a game
into a single pack file. A player written in Rust runs that pack through
SDL2 on the desktop (tested on Linux; Windows and macOS should build but
are untested) or on Android as a normal APK.

The player is a reimplementation. It executes the game's own compiled
scripts (the `.lsb` files) and draws its components the way LiveMaker
does, so the game's menus, save screens, CG album and scene replay all
come from the game itself.

It also plays visual novels made with Utage, the novel engine for Unity
(tested with 4.0.x). For those, a second engine (`player/utcore`) reads
the scenario sheets and the game's uGUI screens exported from its Unity
asset bundles, and the same frontend draws them.

vnport is not affiliated with the authors of LiveMaker or Utage, and it
contains none of their code. It contains no game data: you need your own
copy of a game to build a pack from it.

## Status

It has been tested with three commercial LiveNovel games built on the
standard LiveNovel template, on desktop and in the Android emulator. They
play from title to ending, including saving and loading, the system menu,
options, the CG album and scene replay. Games that rely on features those
three don't use will probably hit gaps. Known ones:

- Only one font: every font name renders with the font in the pack.
- No MIDI output, and display mode and full screen settings are ignored.
- The screen size comes from the title menu file
  (`タイトルコントロール.lpm`), with 1024x768 as the fallback. Games that
  don't use the LiveNovel title screen may need a different size.

Bug reports with the game's name and the script involved are welcome.

## Layout

```
player/lmcore   the engine: script VM, components, text, saves, LCM cinema
player/utcore   the Utage engine: scenario commands, uGUI layout, saves
player/vnapp    SDL2 frontend (desktop binary vnplayer, Android libmain.so)
tools/          pack building (Python) and Android build scripts
android/        Gradle project around SDL2's Android Java glue
```

The engine never draws anything itself. Each frame it produces a list of
what to draw where, and the frontend renders it. `lmheadless` uses the
same engine with no window, for automated play testing.

## Making a pack

Requirements: [uv](https://docs.astral.sh/uv/) and a CJK font (Noto Sans
CJK by default). `uv` installs the Python dependencies, including
[pylivemaker](https://github.com/pmrowla/pylivemaker), on first run.

```sh
uv run tools/pack.py /path/to/Game.exe out/mygame
```

This extracts the game's archive, compiles its scripts to JSON, converts
its images to PNG, and writes `out/mygame/game.pak`. Pack files contain
the game's data: don't publish them.

For a Utage game, point `tools/utage_pack.py` at the game folder (the
one holding `<Name>_Data`). It reads the Unity data with UnityPy and
TypeTreeGeneratorAPI. `--patch file.zip` (repeatable) lays a patch
archive's files over the game's before packing:

```sh
uv run tools/utage_pack.py /path/to/GameFolder out/mygame
```

The font is subset to the characters the game uses and stored in the
pack. Set `VNPORT_FONT` to use a font other than
`/usr/share/fonts/noto-cjk/NotoSansCJK-Light.ttc`.

## Desktop

Requirements: Rust and the SDL2 development library.

```sh
cd player
cargo run --release --bin vnplayer -- ../out/mygame/game.pak
```

Right click opens the system menu and closes menus, as in the original.
Saves go to SDL's preference directory, for example
`~/.local/share/VNPort/<title>/` on Linux.

## Android

The APK holds the player and one game pack. It runs on Android 5.0
(API 21) and newer, on 32- and 64-bit ARM. A tap is a left click; a long
press or the Back button is a right click.

### One-time setup

Everything goes under `$VNPORT_HOME` (default `~/.local/share/vnport`).
The NDK refuses paths with spaces, so keep it out of such paths.

1. JDK 17. Set `VNPORT_JAVA_HOME` if it isn't at
   `/usr/lib/jvm/java-17-openjdk`.
2. Android command-line tools, unpacked to
   `$VNPORT_HOME/android-sdk/cmdline-tools/latest`. Then install the rest
   (read and accept the SDK licences yourself when asked):

   ```sh
   tools/sdkmanager.sh "platforms;android-34" "build-tools;35.0.0" "ndk;27.3.13750724"
   ```
3. SDL2 2.32.10 source, unpacked to `$VNPORT_HOME/SDL2-2.32.10`.
4. Rust targets and cargo-ndk:

   ```sh
   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
   cargo install cargo-ndk
   ```

### Building

```sh
tools/build_android.sh out/mygame/game.pak mygame "My Game"
```

This writes `dist/mygame.apk` with the package name `io.vnport.mygame`.
The title is optional and defaults to the project name in the pack.
`VNPORT_ICON=icon.png` sets a launcher icon, `VNPORT_VERSION` sets the
version code and `VNPORT_VERSION_NAME` the version shown to users. `VNPORT_ABIS=x86_64` builds an emulator-only APK instead.

### Signing

Without a release key the APK keeps Gradle's debug signature, which is
fine for your own devices. To sign with your own key, create a PKCS12
keystore and put its passphrase in a file:

```sh
mkdir -p ~/.local/share/vnport/signing
keytool -genkeypair -storetype PKCS12 -keyalg RSA -keysize 4096 -validity 10000 \
  -alias key -keystore ~/.local/share/vnport/signing/vnport-release.p12
# then write the passphrase to ~/.local/share/vnport/signing/passphrase
```

`build_android.sh` signs with it automatically. `tools/sign_apk.sh` re-signs
existing APKs. `VNPORT_KS`, `VNPORT_KS_ALIAS` and `VNPORT_KS_PASS_FILE`
point it elsewhere. Keep the keystore and passphrase out of the repository:
Android only installs an update signed with the same key.

## Testing and debugging

`vnplayer` reads a few environment variables for scripted runs:

| Variable | Effect |
| --- | --- |
| `LM_SCRIPT` | timed input, e.g. `2500:click:202:668,5000:rclick,6000:type:text,7000:key:13` |
| `LM_SHOT_AT`, `LM_SHOT_DIR` | screenshots at these times (ms) |
| `LM_EXIT_AT` | quit at this time (ms) |
| `LM_HIT` | log components and hit testing at each screenshot |
| `LM_TRACE` | log every script command executed |

`lmheadless` plays a game with no window, clicking through text and menus:

```sh
cd player
LM_PICK=rand:7 cargo run --release --bin lmheadless -- ../out/mygame/game.pak 3600 300
```

The arguments are simulated seconds and the click interval in ms.
`LM_PICK=rand:SEED` picks menu items at random, and `LM_DUMP` prints the
component tree every ten seconds. Every few seconds it reports how many
lines have been read, which is a quick way to spot a game that stalls.

`tools/export_lsb.py out/mygame/extracted scripts/` writes each script of
an unpacked game as readable JSON (`pack.py` leaves the unpacked game in
`extracted/`). `tools/inventory.py scripts/` then counts the commands,
functions and properties they use, which shows what a new game needs from
the engine.

## Licence

vnport is free software under the GNU General Public License, version 3
or (at your option) any later version. See [LICENSE](LICENSE).

Third-party parts:

- `android/app/src/main/java/org/libsdl/` and the default launcher icons
  come from [SDL](https://www.libsdl.org/) under the zlib licence (see the
  file headers).
- The Gradle wrapper is under the Apache License 2.0.
- The tools use [pylivemaker](https://github.com/pmrowla/pylivemaker)
  (GPLv3 or later) to read LiveMaker archives, scripts and images.
- Packs include a subset of the font you build them with. Noto Sans CJK is
  under the SIL Open Font License 1.1, which allows this.

## Thanks

pylivemaker by Peter Rowlands and contributors made this possible: its
readers for LiveMaker's formats and its copy of the LiveNovel manual
explained how the engine is meant to behave.
