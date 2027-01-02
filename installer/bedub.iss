; Bedub installer for Inno Setup 6. Built by .github/workflows/release.yml.
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#define AppName "Bedub"
#define AppExeName "bedub.exe"
#define SourceDir "..\target\release"
#define OutputDir "..\dist"

[Setup]
AppId={{8F3F2C1A-5B7E-4F63-9D0A-2C6E4B1A7D91}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=heyleydotdev
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=bedub-{#AppVersion}-windows-x64-setup
SetupIconFile=..\assets\logo.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExeName}
SetupLogging=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#SourceDir}\bedub.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\DirectML.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"

[Run]
Filename: "{app}\{#AppExeName}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#AppExeName}"; Flags: nowait; Check: RestartApp

[Code]
function RestartApp(): Boolean;
begin
  Result := ExpandConstant('{param:RESTARTAPP|0}') = '1';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    if (not UninstallSilent) and
       (MsgBox('Also delete your Bedub projects, models, settings and logs?' + #13#10 +
               'Choose No to keep them for later.',
               mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    begin
      DelTree(ExpandConstant('{userappdata}\com.heyleydotdev.bedub'), True, True, True);
    end;
  end;
end;
