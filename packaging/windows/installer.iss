; Windows installer (Inno Setup 6): APP_VERSION=1.2.3 ISCC packaging\windows\installer.iss
#define AppVersion GetEnv("APP_VERSION")
#if AppVersion == ""
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{8F3B6C1E-5A2D-4E8B-9C47-1D2E3F4A5B6C}
AppName=Game Library
AppVersion={#AppVersion}
AppPublisher=Rudy DAVID
AppPublisherURL=https://github.com/Rudze/APP-GameLibrary
DefaultDirName={autopf}\Game Library
DefaultGroupName=Game Library
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\game-library.exe
SetupIconFile=..\..\assets\icon.ico
OutputDir=..\..\dist
OutputBaseFilename=game-library-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\game-library.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Game Library"; Filename: "{app}\game-library.exe"
Name: "{autodesktop}\Game Library"; Filename: "{app}\game-library.exe"; Tasks: desktopicon

[Registry]
; "Console mode" start at login: removed on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "GameLibrary"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\game-library.exe"; Description: "{cm:LaunchProgram,Game Library}"; Flags: nowait postinstall skipifsilent
