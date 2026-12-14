#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# sdkmanager for the SDK in $LMPORT_HOME/android-sdk (default
# ~/.local/share/lmport). Calls the Java entry point directly because the
# stock launcher script breaks on spaces in its path.
#   tools/sdkmanager.sh "platforms;android-34" "build-tools;35.0.0" "ndk;27.3.13750724"
T="${LMPORT_HOME:-$HOME/.local/share/lmport}/android-sdk"
APP="$T/cmdline-tools/latest"
JAVA="${LMPORT_SDK_JAVA:-${LMPORT_JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}}/bin/java"
exec "$JAVA" "-Dcom.android.sdklib.toolsdir=$APP" -classpath "$APP/lib/sdkmanager-classpath.jar" \
  com.android.sdklib.tool.sdkmanager.SdkManagerCli --sdk_root="$T" "$@"
