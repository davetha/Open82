; Open82 Inno Setup Installer Script (Windows x64)
; Clean-room engine only — NO copyrighted Interstate '82 game files are bundled.

#define MyAppName "Open82"
#define MyAppVersion "0.3.0"
#define MyAppPublisher "Open82 Contributors"
#define MyAppURL "https://github.com/davetha/Open82"

[Setup]
AppId={{82D1F9C2-4E7A-4F82-9A82-001999198200}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=..\..\LICENSE-MIT
OutputDir=..\..\dist
OutputBaseFilename=Open82-Setup-windows-x64
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\dist\Open82-windows-x64\open82.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\Open82-windows-x64\open82-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\Open82-windows-x64\QUICKSTART.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\Open82-windows-x64\web\*"; DestDir: "{app}\web"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Open82 (Native Desktop — Classic 1999)"; Filename: "{app}\open82.exe"; WorkingDir: "{app}"; Comment: "Launch Open82 with unified Rust DynaDyne 8200 menus, Garage, and Multiplayer"
Name: "{group}\Open82 (Native Desktop — Enhanced Graphics v5 Photoreal)"; Filename: "{app}\open82.exe"; Parameters: "--photoreal-graphics"; WorkingDir: "{app}"
Name: "{group}\Open82 (Native Desktop — Hardware Ray Tracing)"; Filename: "{app}\open82.exe"; Parameters: "--ray-tracing"; WorkingDir: "{app}"
Name: "{group}\Open82 Web & Multiplayer Server"; Filename: "{app}\open82-server.exe"; WorkingDir: "{app}"; Comment: "Host Open82 WebAssembly + Cross-Play Multiplayer Server"
Name: "{group}\Choose Interstate '82 Game Folder..."; Filename: "{app}\open82.exe"; Parameters: "--pick-dir"; WorkingDir: "{app}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Open82"; Filename: "{app}\open82.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\open82.exe"; Description: "Launch Open82 now (select your Interstate '82 folder if not auto-detected)"; Flags: nowait postinstall skipifsilent
