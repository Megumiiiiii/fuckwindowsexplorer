; Per-user installer, no administrator rights. Build: ISCC /DAppVersion=x.y.z installer\setup.iss
#define AppName "fuckwindowsexplorer"
#define AppExe "fuckwindowsexplorer.exe"

[Setup]
AppId={{6B0E2F4A-9C1D-4E57-A8B3-2D7F5C9E1A04}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Megumiiiiii
AppPublisherURL=https://github.com/Megumiiiiii/fuckwindowsexplorer
DefaultDirName={localappdata}\Programs\{#AppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=..\dist
OutputBaseFilename={#AppName}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; The hidden search process ignores a polite close.
CloseApplications=force

[Tasks]
Name: "startup"; Description: "Start with Windows (tray and Alt+Space search)"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--search"; Tasks: startup

[Run]
Filename: "{app}\{#AppExe}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#AppExe}"; Parameters: "--uninstall"; RunOnceId: "RestoreShell"; Flags: waituntilterminated
