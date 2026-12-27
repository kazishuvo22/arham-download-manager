; Optional Inno Setup 6 script for Arham Download Manager.
; Build locally with: iscc packaging\windows\arham-download-manager.iss

#define MyAppName "Arham Download Manager"
#define MyAppVersion "0.5.0"
#define MyAppPublisher "Kamruzzman Shuvo"
#define MyAppURL "https://github.com/kazishuvo22"
#define MyAppExeName "adm-gui.exe"

[Setup]
AppId={{9F4E2A1D-7B63-4C88-A5D2-6E1C4B8F9012}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
DefaultDirName={localappdata}\ArhamDownloadManager
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=ArhamDownloadManager-{#MyAppVersion}-InnoSetup
SetupIconFile=..\..\assets\adm.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter=*.exe

[Files]
Source: "..\..\target\release\adm-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\adm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\adm-native-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\browser-extension\*"; DestDir: "{app}\browser-extension"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Create a &Desktop shortcut"; GroupDescription: "Additional icons:"

[Run]
Filename: "{app}\adm-native-host.exe"; Parameters: "--install"; Flags: runhidden
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\adm-native-host.exe"; Parameters: "--uninstall"; Flags: runhidden
