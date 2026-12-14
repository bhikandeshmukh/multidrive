; MultiDrive installer (Inno Setup 6). Built by CI:
;   iscc /DAppVersion=0.2.0 /DDistDir=..\dist\MultiDrive installer\multidrive.iss
; Per-user install, no admin needed. The WinFsp driver is installed by the
; app itself on first start (one UAC prompt).
;
; Copyright (C) 2026 Bhikan Deshmukh. GPL-3.0-or-later.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef DistDir
  #define DistDir "..\dist\MultiDrive"
#endif

[Setup]
AppId={{6F1C2B9E-5D7A-4E8B-9C21-3A4D5E6F7081}
AppName=MultiDrive
AppVersion={#AppVersion}
AppVerName=MultiDrive {#AppVersion}
AppPublisher=Bhikan Deshmukh
AppPublisherURL=https://github.com/bhikandeshmukh
AppSupportURL=https://github.com/bhikandeshmukh/multidrive/issues
AppUpdatesURL=https://github.com/bhikandeshmukh/multidrive/releases/latest
AppCopyright=Copyright (C) 2026 Bhikan Deshmukh
DefaultDirName={localappdata}\Programs\MultiDrive
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=MultiDrive-Setup-x64
SetupIconFile=..\crates\app\res\multidrive.ico
UninstallDisplayIcon={app}\multidrive.exe
UninstallDisplayName=MultiDrive
LicenseFile=..\LICENSE
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no
VersionInfoVersion={#AppVersion}
VersionInfoCompany=Bhikan Deshmukh
VersionInfoDescription=MultiDrive Setup

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "{#DistDir}\multidrive.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DistDir}\multidrive-explorer.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#DistDir}\LICENSE-rustyfiles.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#DistDir}\winfsp.msi"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DistDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DistDir}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#DistDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MultiDrive"; Filename: "{app}\multidrive.exe"; Comment: "Hugging Face and Telegram storage as Windows drives"
Name: "{autodesktop}\MultiDrive"; Filename: "{app}\multidrive.exe"; Tasks: desktopicon
Name: "{autoprograms}\MultiDrive Explorer"; Filename: "{app}\multidrive-explorer.exe"; Comment: "Browse your MultiDrive drives"; Check: ExplorerInstalled

[Run]
Filename: "{app}\multidrive.exe"; Description: "Start MultiDrive"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\*.log"

[Code]
function ExplorerInstalled(): Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\multidrive-explorer.exe'));
end;

// Close the running app and stop the drives (pending uploads finish first)
// before files are replaced or removed.
procedure StopMultiDrive(Arg: String);
var
  Exe: String;
  Code: Integer;
begin
  Exe := ExpandConstant('{app}\multidrive.exe');
  if FileExists(Exe) then
    Exec(Exe, Arg, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopMultiDrive('shutdown');
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopMultiDrive('uninstall');
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    Data := ExpandConstant('{localappdata}\MultiDrive');
    if DirExists(Data) then
      if MsgBox('Also delete MultiDrive settings, logins and the local cache?' + #13#10 +
                'Files in your buckets and channels are not touched.',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(Data, True, True, True);
  end;
end;
