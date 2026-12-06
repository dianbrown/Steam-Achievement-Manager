param([string]$Destination = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target\inno-setup-7.1.1'))

$ErrorActionPreference = 'Stop'
$version = '7.1.1'
$sha256 = '8A5A6711C3766A6E5FB74F280BA0E3551E719CE94538D901FDBD1F8F9920B3F0'
$url = "https://github.com/jrsoftware/issrc/releases/download/is-$($version.Replace('.', '_'))/innosetup-$version-x64.exe"
$destination = [IO.Path]::GetFullPath($Destination)
$compiler = Join-Path $destination 'ISCC.exe'

if (-not (Test-Path -LiteralPath $compiler)) {
    $staging = "$destination.partial"
    $download = Join-Path ([IO.Path]::GetTempPath()) "innosetup-$version-x64.exe"
    Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $attempt = 0
    while ($true) {
        $attempt++
        try {
            Invoke-WebRequest -Uri $url -OutFile $download -UseBasicParsing
            break
        } catch {
            if ($attempt -ge 4) { throw }
            Start-Sleep -Seconds (5 * $attempt)
        }
    }
    $actual = (Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash
    if ($actual -ne $sha256) { throw "Inno Setup download hash $actual does not match $sha256." }
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', '/CURRENTUSER', '/PORTABLE=1', '/NOICONS', "/DIR=`"$staging`"")
    $process = Start-Process -FilePath $download -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Inno Setup install exited with code $($process.ExitCode)." }
    Remove-Item -LiteralPath $download -Force
    if (-not (Test-Path -LiteralPath (Join-Path $staging 'ISCC.exe'))) { throw 'Inno Setup install did not produce ISCC.exe.' }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
    Move-Item -LiteralPath $staging -Destination $destination
}

Write-Output $compiler
