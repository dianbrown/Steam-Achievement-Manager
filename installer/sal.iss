#if Ver < EncodeVer(7, 1, 1)
  #error Inno Setup 7.1.1 or later is required
#endif
#ifndef AppVersion
  #error Define AppVersion, FileVersion, SourceExe and ArtDir through tools/package_release.py
#endif

#define AppName "Steam Achievements Lab"
#define AppExeName "sal.exe"
#define AppRepository "https://github.com/dianbrown/Steam-Achievement-Manager"
#define RepoRoot AddBackslash(SourcePath) + ".."

[Setup]
AppId={{37003A77-E45C-43A7-B53B-91A2048FA46B}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=dianbrown
AppPublisherURL={#AppRepository}
AppSupportURL={#AppRepository}/issues
AppUpdatesURL={#AppRepository}/releases
VersionInfoVersion={#FileVersion}
VersionInfoProductVersion={#FileVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} Setup
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
CloseApplications=yes
RestartApplications=no
SetupIconFile={#RepoRoot}\assets\sal.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
WizardStyle=modern dynamic
WizardImageFile={#ArtDir}\large.png
WizardImageFileDynamicDark={#ArtDir}\large.png
WizardSmallImageFile={#ArtDir}\small-64.png,{#ArtDir}\small-256.png
WizardSmallImageFileDynamicDark={#ArtDir}\small-64.png,{#ArtDir}\small-256.png
WizardImageBackColor=#121525
WizardImageBackColorDynamicDark=#121525
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExeName}"; Flags: ignoreversion
Source: "{#RepoRoot}\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
