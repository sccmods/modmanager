; SCCModManager-Setup.exe: per-user install, Start menu + optional desktop shortcut.
; The manager keeps its INI and self-updates next to its exe, so it goes in a user-writable folder.
; Runtimes the game needs and a fresh Windows lacks (VC++ 2005, DirectX June 2010) are downloaded
; from Microsoft and installed (one admin prompt each) only when missing.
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

[Code]
const
  VcUrl = 'https://download.microsoft.com/download/8/B/4/8B42259F-5D70-43F4-AC2E-4B208FD8D66A/vcredist_x86.EXE';
  VcSha = '8648c5fc29c44b9112fe52f9a33f80e7fc42d10f3b5b42b2121542a13e44adfd';
  DxUrl = 'https://download.microsoft.com/download/1/7/1/1718CCC4-6315-4D8E-9543-8E28A4E18C4C/dxwebsetup.exe';
  DxSha = '2cf71d098c608c56e07f4655855a886c3102553f648df88458df616b26fd612f';

var
  DownloadPage: TDownloadWizardPage;
  NeedVc, NeedDx: Boolean;

// The game's MSVCR80/MSVCP80 (VC++ 2005, x86) live in WinSxS.
function VcMissing: Boolean;
var
  F: TFindRec;
begin
  Result := not FindFirst(ExpandConstant('{win}\WinSxS\x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_*'), F);
  if not Result then
    FindClose(F);
end;

// DirectX June 2010 DLLs the game imports (32-bit).
function DxMissing: Boolean;
var
  Sys: String;
begin
  Sys := ExpandConstant('{syswow64}\');
  Result := not (FileExists(Sys + 'd3dx9_41.dll') and FileExists(Sys + 'd3dx10_41.dll') and
    FileExists(Sys + 'xinput1_3.dll') and FileExists(Sys + 'X3DAudio1_6.dll'));
end;

procedure InitializeWizard;
begin
  DownloadPage := CreateDownloadPage('Downloading game runtimes', '', nil);
  NeedVc := VcMissing;
  NeedDx := DxMissing;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID <> wpSelectTasks) or not (NeedVc or NeedDx) then
    Exit;
  DownloadPage.Clear;
  if NeedVc then
    DownloadPage.Add(VcUrl, 'vcredist2005_x86.exe', VcSha);
  if NeedDx then
    DownloadPage.Add(DxUrl, 'dxwebsetup.exe', DxSha);
  DownloadPage.Show;
  try
    try
      DownloadPage.Download;
    except
      if DownloadPage.AbortedByUser then
        Result := False
      else if SuppressibleMsgBox('Could not download the game runtimes:' + #13#10 + GetExceptionMessage + #13#10#13#10 +
          'Install the manager anyway?', mbError, MB_YESNO, IDYES) = IDYES then begin
        NeedVc := False;
        NeedDx := False;
      end else
        Result := False;
    end;
  finally
    DownloadPage.Hide;
  end;
end;

procedure RunRuntime(const Name, Params, Title: String);
var
  Code: Integer;
  F: String;
begin
  F := ExpandConstant('{tmp}\' + Name);
  if not FileExists(F) then
    Exit;
  WizardForm.StatusLabel.Caption := 'Installing ' + Title + '...';
  // Both need admin; ShellExec lets Windows show the prompt.
  if not ShellExec('', F, Params, '', SW_SHOW, ewWaitUntilTerminated, Code) then
    SuppressibleMsgBox(Title + ' was not installed: ' + SysErrorMessage(Code), mbError, MB_OK, IDOK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    Exit;
  if NeedVc then
    RunRuntime('vcredist2005_x86.exe', '/q', 'Visual C++ 2005 runtime');
  if NeedDx then
    RunRuntime('dxwebsetup.exe', '/Q', 'DirectX runtime');
end;
