#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# sdkmanager for the SDK in $VNPORT_HOME/android-sdk (default
# ~/.local/share/vnport). Calls the Java entry point directly because the
# stock launcher script breaks on spaces in its path.
#   tools/sdkmanager.sh "platforms;android-34" "build-tools;35.0.0" "ndk;27.3.13750724"
T="${VNPORT_HOME:-$HOME/.local/share/vnport}/android-sdk"
APP="$T/cmdline-tools/latest"
JAVA="${VNPORT_SDK_JAVA:-${VNPORT_JAVA_HOME:-/usr/lib/jvm/java-17-openjdk}}/bin/java"
exec "$JAVA" "-Dcom.android.sdklib.toolsdir=$APP" -classpath "$APP/lib/sdkmanager-classpath.jar" \
  com.android.sdklib.tool.sdkmanager.SdkManagerCli --sdk_root="$T" "$@"
