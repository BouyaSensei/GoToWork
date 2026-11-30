# Prints "NAME=VALUE" lines for the MSVC environment, by running vcvars64.bat in cmd.
$bat = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
if (-not (Test-Path $bat)) { $bat = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" }
cmd /c "`"$bat`" >nul && set"
