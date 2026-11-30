# Sets INCLUDE/LIB/PATH so cargo can link the x86_64-pc-windows-msvc target, and
# pins cc-rs to the VS 2022 BuildTools compiler.
#
# vcvars64.bat cannot be driven from this shell (nested quoting breaks its internal
# call to vcvarsall.bat), so the paths come from the installed toolchain. VS 18
# Community is also installed and ships only onecore libs (no desktop x64), so
# rustc/cc-rs must be pointed at BuildTools + Windows SDK 10.0.22621.
# Paths are written with forward slashes: MSVC accepts them, and it keeps this
# file free of backslash-escaping traps.
MSVC="C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Tools/MSVC/14.44.35207"
SDK="C:/Program Files (x86)/Windows Kits/10"
SDKVER="10.0.22621.0"
export INCLUDE="$MSVC/include;$SDK/Include/$SDKVER/ucrt;$SDK/Include/$SDKVER/um;$SDK/Include/$SDKVER/shared"
export LIB="$MSVC/lib/x64;$SDK/Lib/$SDKVER/um/x64;$SDK/Lib/$SDKVER/ucrt/x64"
export PATH="$PATH:$MSVC/bin/Hostx64/x64"
export CC_x86_64_pc_windows_msvc="$MSVC/bin/Hostx64/x64/cl.exe"
