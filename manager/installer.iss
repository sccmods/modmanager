; SCCModManager-Setup.exe: per-user install (no admin), Start menu + optional desktop shortcut.
; The manager keeps its INI and self-updates next to its exe, so it goes in a user-writable folder.
;   ISCC.exe /DExe=<path to SCCModManager.exe> /DVersion=1.0.0 /O<out dir> installer.iss

#ifndef Exe
  #define Exe "target\release\SCCModManager.exe"
#endif
#ifndef Version
  #define Version "1.0.0"
#endif

[Setup]
AppId={{5C3B8E2A-7F41-4D6C-9A1E-2B7D4F0C8E61}
AppName=SCC Mod Manager
AppVersion={#Version}
AppVerName=SCC Mod Manager {#Version}
AppPublisher=sccmods
DefaultDirName={localappdata}\Programs\SCC Mod Manager
DefaultGroupName=SCC Mod Manager
DisableProgramGroupPage=yes
DisableWelcomePage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=SCCModManager-Setup
SetupIconFile=assets\app.ico
UninstallDisplayIcon={app}\SCCModManager.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Tasks]
Name: desktopicon; Description: "Desktop shortcut"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\SCC Mod Manager"; Filename: "{app}\SCCModManager.exe"
Name: "{autodesktop}\SCC Mod Manager"; Filename: "{app}\SCCModManager.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\SCCModManager.exe"; Description: "Start SCC Mod Manager"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\SCCModManager.exe.old"
Type: files; Name: "{app}\SCCModManager.exe.new"
