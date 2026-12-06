param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$InstallRoot,
    [string]$PreviousInstaller,
    [switch]$DesktopShortcut
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$appName = 'Steam Achievements Lab'
$appId = '{37003A77-E45C-43A7-B53B-91A2048FA46B}_is1'
$userKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
$machineKey = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
$startShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) "$appName.lnk"
$desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) "$appName.lnk"
$repoRoot = Split-Path -Parent $PSScriptRoot
$manifest = Get-Content -Raw -LiteralPath (Join-Path $repoRoot 'Cargo.toml')
$version = [regex]::Match($manifest, '(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"').Groups[1].Value
$setup = (Resolve-Path -LiteralPath $Installer).Path
$expectedHash = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
$noticesHash = (Get-FileHash -LiteralPath (Join-Path $repoRoot 'THIRD_PARTY_NOTICES.txt') -Algorithm SHA256).Hash
$appDir = Join-Path ([IO.Path]::GetFullPath($InstallRoot)) 'app'
$exe = Join-Path $appDir 'sal.exe'
$traces = @($userKey, $machineKey, $startShortcut, $desktopLink)

function Assert-That([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw "Installer check failed: $Message" }
    Write-Output "ok: $Message"
}

function Invoke-Setup([string]$Path, [string[]]$Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$Path exited with code $($process.ExitCode)" }
}

function Invoke-Installer([string]$Path, [string]$Log, [string[]]$Extra) {
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/LOG=`"$Log`"") + $Extra
    if ($DesktopShortcut) { $arguments += '/TASKS=desktopicon' }
    Invoke-Setup $Path $arguments
}

function Get-IconPixels([string]$Path) {
    $bitmap = [System.Drawing.Icon]::ExtractAssociatedIcon($Path).ToBitmap()
    $stream = New-Object IO.MemoryStream
    $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    [Convert]::ToBase64String($stream.ToArray())
}

function Get-ShortcutTarget([string]$Path) {
    (New-Object -ComObject WScript.Shell).CreateShortcut($Path).TargetPath
}

function Wait-Until([scriptblock]$Condition, [string]$Message) {
    $deadline = (Get-Date).AddSeconds(60)
    while (-not (& $Condition)) {
        if ((Get-Date) -gt $deadline) { throw "Timed out waiting: $Message" }
        Start-Sleep -Milliseconds 250
    }
}

function Assert-Installed([string]$ExpectedVersion) {
    Assert-That ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -eq $expectedHash) 'installed sal.exe matches the packaged binary'
    $notices = Join-Path $appDir 'THIRD_PARTY_NOTICES.txt'
    Assert-That ((Test-Path -LiteralPath $notices) -and (Get-FileHash -LiteralPath $notices -Algorithm SHA256).Hash -eq $noticesHash) 'THIRD_PARTY_NOTICES.txt is installed'
    Assert-That (-not (Test-Path -LiteralPath $machineKey)) 'no machine-wide uninstall entry'
    $entry = Get-ItemProperty -LiteralPath $userKey
    Assert-That ($entry.DisplayName -eq $appName) 'per-user uninstall entry names the app'
    Assert-That ($entry.DisplayVersion -eq $ExpectedVersion) "uninstall entry reports version $ExpectedVersion"
    Assert-That ($entry.InstallLocation.TrimEnd('\') -eq $appDir) 'uninstall entry points at the install directory'
    Assert-That ($entry.DisplayIcon -eq $exe) 'uninstall entry uses the sal.exe icon'
    Assert-That ((Get-ShortcutTarget $startShortcut) -eq $exe) 'Start menu shortcut launches sal.exe'
    Assert-That ((Test-Path -LiteralPath $desktopLink) -eq [bool]$DesktopShortcut) 'desktop shortcut follows the selected task'
    if ($DesktopShortcut) { Assert-That ((Get-ShortcutTarget $desktopLink) -eq $exe) 'desktop shortcut launches sal.exe' }
    $installedIcon = Get-IconPixels $exe
    Assert-That ($installedIcon -eq (Get-IconPixels $setup)) 'setup shows the same brand icon as sal.exe'
    Assert-That ($installedIcon -eq (Get-IconPixels $entry.UninstallString.Trim('"'))) 'uninstaller shows the same brand icon as sal.exe'
}

function Remove-Installation {
    if (Test-Path -LiteralPath $userKey) {
        $uninstaller = (Get-ItemProperty -LiteralPath $userKey).UninstallString.Trim('"')
        Invoke-Setup $uninstaller @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
    }
    Wait-Until { -not (($traces + $appDir) | Where-Object { Test-Path -LiteralPath $_ }) } 'uninstall to remove every trace'
}

foreach ($trace in $traces) {
    if (Test-Path -LiteralPath $trace) { throw "$trace already exists; refusing to modify an existing installation." }
}
if ((Test-Path -LiteralPath $InstallRoot) -and (Get-ChildItem -Force -LiteralPath $InstallRoot)) {
    throw "Install root $InstallRoot must be empty."
}
New-Item -ItemType Directory -Force -Path $InstallRoot | Out-Null
Assert-That ((Get-Item -LiteralPath $setup).VersionInfo.ProductVersion.Trim() -eq $version) "setup reports version $version"

$completed = $false
try {
    if ($PreviousInstaller) {
        $previous = (Resolve-Path -LiteralPath $PreviousInstaller).Path
        $previousVersion = (Get-Item -LiteralPath $previous).VersionInfo.ProductVersion.Trim()
        Invoke-Installer $previous (Join-Path $InstallRoot 'previous.log') @("/DIR=`"$appDir`"")
        Assert-That ((Get-ItemProperty -LiteralPath $userKey).DisplayVersion -eq $previousVersion) "previous version $previousVersion installed"
        Invoke-Installer $setup (Join-Path $InstallRoot 'upgrade.log') @()
        Assert-Installed $version
    } else {
        Invoke-Installer $setup (Join-Path $InstallRoot 'install.log') @("/DIR=`"$appDir`"")
        Assert-Installed $version
        Invoke-Installer $setup (Join-Path $InstallRoot 'reinstall.log') @()
        Assert-Installed $version
    }
    Remove-Installation
    Write-Output 'ok: uninstall removed the files, shortcuts and uninstall entry'
    $completed = $true
} finally {
    if (-not $completed) {
        Write-Warning 'Installer test failed; removing the test installation.'
        Remove-Installation
    }
}
