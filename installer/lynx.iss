; Lynx installer (Inno Setup 6)

#define MyAppName "Lynx"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "Lynx"
#define MyAppExeName "Lynx.exe"

[Setup]
AppId={{C513C048-0F44-4BB0-8CF8-F080E7BEFF39}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\Lynx
DefaultGroupName=Lynx
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=Lynx-0.1.0-Setup
SetupIconFile=..\assets\lynx.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
VersionInfoVersion=0.1.0.0
VersionInfoDescription=Lynx Setup
VersionInfoProductName=Lynx
VersionInfoProductVersion=0.1.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\Lynx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\lynx.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "mpv\*"; DestDir: "{app}\mpv"; Flags: ignoreversion

[Icons]
Name: "{group}\Lynx"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\Lynx.ico"
Name: "{group}\{cm:UninstallProgram,Lynx}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Lynx"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\Lynx.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,Lynx}"; Flags: nowait postinstall skipifsilent
