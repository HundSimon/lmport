#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Re-sign APKs in place with the project release key.
#   tools/sign_apk.sh dist/mygame.apk [more.apk ...]
# Key and passphrase file are overridable:
#   VNPORT_KS        PKCS12 keystore (alias: VNPORT_KS_ALIAS, default "key")
#   VNPORT_KS_PASS_FILE  file holding the store/key passphrase
# The passphrase only travels through an env var, never argv or logs.
set -euo pipefail
L="${VNPORT_HOME:-$HOME/.local/share/vnport}"
BT="$L/android-sdk/build-tools/35.0.0"
export JAVA_HOME="${VNPORT_JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}"
KS="${VNPORT_KS:-$L/signing/vnport-release.p12}"
PASS_FILE="${VNPORT_KS_PASS_FILE:-$L/signing/passphrase}"
ALIAS="${VNPORT_KS_ALIAS:-key}"
[ -f "$KS" ] || { echo "keystore not found: $KS" >&2; exit 1; }
[ -f "$PASS_FILE" ] || { echo "passphrase file not found: $PASS_FILE" >&2; exit 1; }
VNPORT_KEY_PASS=$(tr -d '\r\n' < "$PASS_FILE")
export VNPORT_KEY_PASS
trap 'unset VNPORT_KEY_PASS' EXIT
for apk in "$@"; do
  tmp="$apk.aligned"
  "$BT/zipalign" -f -p 4 "$apk" "$tmp"
  # v1 is needed for API 21-23; v4 needs a side file and is not used.
  "$BT/apksigner" sign --ks "$KS" --ks-type PKCS12 --ks-key-alias "$ALIAS" \
    --ks-pass env:VNPORT_KEY_PASS --key-pass env:VNPORT_KEY_PASS \
    --min-sdk-version 21 --v1-signing-enabled true --v2-signing-enabled true \
    --v3-signing-enabled true --v4-signing-enabled false \
    --out "$apk" "$tmp" 2> >(grep -vE "^WARNING: .*(restricted method|Restricted methods|loadLibrary|enable-native-access)|^$" >&2)
  rm -f "$tmp" "$apk.idsig"
  echo "signed $apk"
done
