; Inno Setup script. Build: iscc /DAppVersion=0.1.0 packaging\windows\bahi.iss
; The installer is per user, so it needs no administrator rights. The uninstaller keeps the
; data folder (%LOCALAPPDATA%\falseavarn\bahi), because that folder holds the user's own data.
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6C1B7C2E-7A41-4C0A-9E0B-BA41F5A1B001}
AppName=Bahi
AppVersion={#AppVersion}
AppPublisher=FalseAvarn
AppPublisherURL=https://falseavarn.com
AppSupportURL=https://falseavarn.com
DefaultDirName={autopf}\FalseAvarn\Bahi
DefaultGroupName=FalseAvarn
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=bahi-{#AppVersion}-windows-x86_64-setup
SetupIconFile=..\..\crates\bahi-ui\assets\icons\bahi.ico
UninstallDisplayIcon={app}\bahi.exe
LicenseFile=..\..\LICENSE
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Files]
Source: "..\..\target\release\bahi.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Bahi"; Filename: "{app}\bahi.exe"
Name: "{autodesktop}\Bahi"; Filename: "{app}\bahi.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Run]
Filename: "{app}\bahi.exe"; Description: "Start Bahi"; Flags: nowait postinstall skipifsilent
