param([Parameter(Mandatory)][string]$Executable)

$ErrorActionPreference = 'Stop'
$finder = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$dumpbin = & $finder -latest -products '*' -find 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe' | Select-Object -First 1
if (!$dumpbin) { throw 'The Visual Studio x64 build tools are required to inspect the executable.' }
$imports = & $dumpbin /nologo /dependents (Resolve-Path -LiteralPath $Executable)
if ($LASTEXITCODE -ne 0) { throw 'Could not inspect the Windows executable.' }
$external = $imports | Select-String -Pattern '^\s*(?:vcruntime|msvcp|concrt|steam_api)[\w-]*\.dll\s*$'
if ($external) { throw "The executable imports a redistributable DLL: $($external.Line.Trim() -join ', ')" }
