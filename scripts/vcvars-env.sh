# Import the MSVC environment (LIB/INCLUDE/PATH) into the current shell so cargo
# can link the x86_64-pc-windows-msvc target. Usage: `source scripts/vcvars-env.sh`.
VCVARS="/c/Program Files/Microsoft Visual Studio/18/Community/VC/Auxiliary/Build/vcvars64.bat"
if [ ! -f "$VCVARS" ]; then
  VCVARS="/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Auxiliary/Build/vcvars64.bat"
fi
"/c/Windows/System32/cmd.exe" /c "\"$VCVARS\" >nul && set" \
  | grep -E '^(PATH|INCLUDE|LIB|LIBPATH|Platform|UCRT|WindowsSdkDir|VS[0-9]+COMTOOLS)=' \
  | while IFS= read -r line; do
      name=${line%%=*}; value=${line#*=}
      printf 'export %s=%s\n' "$name" "$value"
    done > /tmp/vcvars.env
source /tmp/vcvars.env
