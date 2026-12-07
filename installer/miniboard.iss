; MiniBoard's setup wizard, compiled by package.ps1 with Inno Setup 6. It installs the
; portable package Velopack builds, which lets the installed copy update itself.

#ifndef Version
  #error Build the installer with package.ps1, which passes the version and the files.
#endif

#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{4246E6D1-528C-4C5B-93C6-AD17204DFF54}
AppName=MiniBoard
AppVersion={#Version}
AppVerName=MiniBoard {#Version}
AppPublisher=Mobasity
AppPublisherURL=https://github.com/lsariol/miniboard
AppSupportURL=https://github.com/lsariol/miniboard/issues
AppUpdatesURL=https://github.com/lsariol/miniboard/releases
VersionInfoVersion={#NumericVersion}
; For this user in %LOCALAPPDATA%\Programs, or for all users in Program Files, which
; needs administrator permission, and again for each update.
DefaultDirName={autopf}\MiniBoard
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
; Start with Windows is per user even in an install for all users.
UsedUserAreasWarning=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile=..\assets\miniboard.ico
UninstallDisplayIcon={app}\current\miniboard.exe
UninstallDisplayName=MiniBoard
OutputBaseFilename=MiniBoard-win-Setup
Compression=lzma2/ultra64
SolidCompression=yes
RestartApplications=no

[Tasks]
Name: startmenu; Description: "Add MiniBoard to the &Start menu"
Name: startup; Description: "Start MiniBoard when &Windows starts"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\MiniBoard"; Filename: "{app}\MiniBoard.exe"; IconFilename: "{app}\current\miniboard.exe"; Tasks: startmenu

[Registry]
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "MiniBoard"; ValueData: """{app}\current\miniboard.exe"""; Tasks: startup

[Run]
Filename: "{app}\MiniBoard.exe"; Description: "Start MiniBoard now"; Flags: postinstall nowait skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\current\miniboard.exe"; Parameters: "quit"; Flags: runhidden waituntilterminated; RunOnceId: "QuitMiniBoard"

[UninstallDelete]
; Updates download into packages and swap the current folder.
Type: filesandordirs; Name: "{app}\current"
Type: filesandordirs; Name: "{app}\packages"
Type: dirifempty; Name: "{app}"
; An install for all users can't write to its own folder, so updates download here.
Type: filesandordirs; Name: "{localappdata}\MiniBoard\packages"; Check: IsAdminInstallMode
Type: files; Name: "{localappdata}\MiniBoard\Update.exe"; Check: IsAdminInstallMode
Type: dirifempty; Name: "{localappdata}\MiniBoard"; Check: IsAdminInstallMode

[Code]
// Whether Windows starts this installed copy at sign-in. The tray menu's Start with
// Windows writes the same value.
function StartsThisCopy(): Boolean;
var
  Value: String;
begin
  Result := RegQueryStringValue(HKCU, '{#RunKey}', 'MiniBoard', Value) and
    (CompareText(RemoveQuotes(Value), ExpandConstant('{app}\current\miniboard.exe')) = 0);
end;

// Stops the running copy, so an earlier install's files can be replaced.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe: String;
  Code: Integer;
begin
  Result := '';
  Exe := ExpandConstant('{app}\current\miniboard.exe');
  if FileExists(Exe) then
    Exec(Exe, 'quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

// Whether the Start menu shortcut is this copy's, and not one another copy made.
function HasShortcut(): Boolean;
var
  Shell, Link: Variant;
  Path: String;
begin
  Result := False;
  Path := ExpandConstant('{autoprograms}\MiniBoard.lnk');
  if not FileExists(Path) then
    exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(Path);
    Result := CompareText(Link.TargetPath, ExpandConstant('{app}\MiniBoard.exe')) = 0;
  except
    Result := False;
  end;
end;

var
  TasksShown: Boolean;

// On a reinstall, the boxes start as things are now, which the tray menu may have changed.
procedure CurPageChanged(CurPageID: Integer);
begin
  // A silent install takes its choices from the command line.
  if (CurPageID <> wpSelectTasks) or TasksShown or WizardSilent() then
    exit;
  TasksShown := True;
  if not FileExists(ExpandConstant('{app}\current\miniboard.exe')) then
    exit;
  if HasShortcut() then
    WizardSelectTasks('startmenu')
  else
    WizardSelectTasks('!startmenu');
  if StartsThisCopy() then
    WizardSelectTasks('startup')
  else
    WizardSelectTasks('!startup');
end;

// Unticked options undo what an earlier install did.
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  if not WizardIsTaskSelected('startmenu') and HasShortcut() then
    DeleteFile(ExpandConstant('{autoprograms}\MiniBoard.lnk'));
  if not WizardIsTaskSelected('startup') and StartsThisCopy() then
    RegDeleteValue(HKCU, '{#RunKey}', 'MiniBoard');
end;

// A Run value that starts another copy is left alone.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usUninstall) and StartsThisCopy() then
    RegDeleteValue(HKCU, '{#RunKey}', 'MiniBoard');
end;
