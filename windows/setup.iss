; Squire's Windows installer (Inno Setup 6.7), compiled by windows/build-installer.ps1, which passes:
;   FullVersion     0.10.0 or 0.10.0+<build id>: the name of the file and what Windows' app list shows
;   NumericVersion  0.10.0: the exe's version resource takes numbers only
;   Source          the folder with the files of the zip
;   Icon            the .ico the exes carry
; Per user, no admin rights: everything Squire writes is the user's own too (HKCU, %LOCALAPPDATA%, %APPDATA%).
; Setup looks for the Windows App Runtime before it installs anything. It never downloads: it opens Microsoft's page.

#ifndef FullVersion
  #error Run windows/build-installer.ps1
#endif
; What windows-reactor asks for (RUNTIME_VERSION in its src/native/bootstrap.rs): update both together
#ifndef RuntimeMajor
  #define RuntimeMajor 2
  #define RuntimeMinor 6
  #define RuntimeBuild 4
#endif

[Setup]
AppId=io.github.phifogg.Squire
AppName=Squire
AppVersion={#FullVersion}
AppVerName=Squire {#FullVersion}
AppPublisher=Daniel Draes
AppPublisherURL=https://github.com/phifogg/squire-gear
AppSupportURL=https://github.com/phifogg/squire-gear/issues
VersionInfoVersion={#NumericVersion}
VersionInfoProductTextVersion={#FullVersion}
VersionInfoDescription=Squire Setup
PrivilegesRequired=lowest
DefaultDirName={autopf}\Squire
DisableDirPage=auto
DisableProgramGroupPage=yes
; the tray runs on Windows 10 too, the settings window on Windows 11 only
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#Source}\LICENSE.txt
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\squire-tray.exe
WizardStyle=modern
SolidCompression=yes
OutputBaseFilename=Squire-{#FullVersion}-windows-x64-setup
; An open settings window may be writing to a device: setup and uninstaller ask to close it (squire-winui's mutex).
; The tray only reads, so it is ended with `squire-tray --quit` below. No Restart Manager.
AppMutex=Local\io.github.phifogg.Squire.settings
CloseApplications=no
; "Launch at login" is also a switch in the tray's menu: never bring an earlier answer back on an update
UsePreviousTasks=no

[Tasks]
Name: login; Description: "Launch Squire at login"; Flags: unchecked; Check: not LaunchesAtLogin

[Files]
Source: "{#Source}\squire-tray.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\squire-settings.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\squire.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Squire"; Filename: "{app}\squire-tray.exe"; Comment: "Battery levels of ROG keyboards and mice"
Name: "{autoprograms}\Squire Settings"; Filename: "{app}\squire-settings.exe"; Comment: "Lights and settings of ROG keyboards and mice"; MinVersion: 10.0.22000

[Registry]
; the same value the tray's "Launch at login" writes (squire-win, win.rs)
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Squire"; ValueData: """{app}\squire-tray.exe"""; Tasks: login
; the notifications' name, written by the tray itself
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\io.github.phifogg.Squire"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\squire-tray.exe"; Description: "Start Squire"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\squire-tray.exe"; Parameters: "--quit"; Flags: waituntilterminated; RunOnceId: "QuitTray"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RuntimePage = 'https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads';
  RuntimeFamily = 'Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe';
  ArchNeutral = 1;
  ArchX64 = 4;

{ Windows 11 only, hence delayload. The dependency's lifetime is this process (kind 0): nothing stays behind. }
function TryCreatePackageDependency(User: Cardinal; Family: String; MinVersion: Int64; Architectures: Integer;
  LifetimeKind: Integer; LifetimeArtifact: Cardinal; Options: Integer; var DependencyId: Cardinal): Integer;
  external 'TryCreatePackageDependency@kernelbase.dll stdcall delayload';

{ The question the settings window asks Windows when it starts (windows-reactor's bootstrap) }
function RuntimeInstalled: Boolean;
var
  Version: Int64;
  Id: Cardinal;
begin
  Version := {#RuntimeMajor};
  Version := Version * 65536 + {#RuntimeMinor};
  Version := Version * 65536 + {#RuntimeBuild};
  Version := Version * 65536;
  Id := 0;
  try
    Result := TryCreatePackageDependency(0, RuntimeFamily, Version, ArchNeutral or ArchX64, 0, 0, 0, Id) = 0;
  except
    Log('Runtime check failed: ' + GetExceptionMessage);
    Result := False;
  end;
  if Result then
    Log('Windows App Runtime: found')
  else
    Log('Windows App Runtime: missing');
end;

function IsWindows11: Boolean;
var
  Version: TWindowsVersion;
begin
  GetWindowsVersionEx(Version);
  Result := (Version.Major > 10) or ((Version.Major = 10) and (Version.Build >= 22000));
end;

{ Before anything is installed. A silent setup goes on without the runtime: the tray and squire.exe do not need it,
  and the settings window says itself what is missing. }
function InitializeSetup: Boolean;
var
  Error: Integer;
begin
  Result := True;
  if not IsWindows11 then
  begin
    SuppressibleMsgBox('Squire''s settings window needs Windows 11. On this PC you get the tray with the battery ' +
      'levels and the command line tool.', mbInformation, MB_OK, IDOK);
    Exit;
  end;
  while not RuntimeInstalled do
  begin
    case SuppressibleMsgBox('Squire''s settings window needs Microsoft''s Windows App Runtime {#RuntimeMajor} ' +
      '({#RuntimeMajor}.{#RuntimeMinor}.{#RuntimeBuild} or newer, x64), which is not installed on this PC.' + #13#10#13#10 +
      'Open Microsoft''s download page now?' + #13#10#13#10 +
      'Yes: open the page; setup waits until you have installed it.' + #13#10 +
      'No: install Squire without it. The battery levels in the tray work, the settings window does not.',
      mbConfirmation, MB_YESNOCANCEL, IDNO) of
      IDYES:
        begin
          if not ShellExec('open', RuntimePage, '', '', SW_SHOWNORMAL, ewNoWait, Error) then
            MsgBox('The page could not be opened:' + #13#10 + RuntimePage, mbError, MB_OK);
          if MsgBox('Install the Windows App Runtime (x64), then click OK to go on.', mbInformation,
            MB_OKCANCEL) <> IDOK then
          begin
            Result := False;
            Exit;
          end;
        end;
      IDNO:
        Exit;
    else
      begin
        Result := False;
        Exit;
      end;
    end;
  end;
end;

function LaunchesAtLogin: Boolean;
begin
  Result := RegValueExists(HKCU, RunKey, 'Squire');
end;

{ End a running tray, also one started from an unzipped folder: the new program asks it to quit }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  ExtractTemporaryFile('squire-tray.exe');
  if not Exec(ExpandConstant('{tmp}\squire-tray.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) or
    (Code <> 0) then
    Result := 'Squire is still running. Choose Quit in its tray menu, then try again.';
end;

{ Remove the Run entry only if it starts this copy. The settings in %LOCALAPPDATA% and %APPDATA% stay. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  if (CurUninstallStep = usUninstall) and RegQueryStringValue(HKCU, RunKey, 'Squire', Command) and
    (CompareText(Command, '"' + ExpandConstant('{app}\squire-tray.exe') + '"') = 0) then
    RegDeleteValue(HKCU, RunKey, 'Squire');
end;
