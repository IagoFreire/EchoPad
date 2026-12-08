; EchoPad installer: VB-Cable (virtual mic) first, then EchoPad, then a restart.
; Build with installer\build.ps1, which stages the files this script expects:
;   stage\EchoPad.exe, stage\EchoPad.ico, stage\vbcable\* (VB-Cable driver pack)
;
; VB-Cable is donationware by VB-Audio (www.vb-cable.com). Its license does not
; allow bundling it in another installer without the author's agreement: this
; setup is for personal use only.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppName "EchoPad"
#define CableSetup "VBCABLE_Setup_x64.exe"

[Setup]
AppId={{6E0C3F1B-2B7A-4C55-9E3B-EC40A0D5B1E7}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=EchoPad
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=Output
OutputBaseFilename=EchoPad-Setup
SetupIconFile=stage\EchoPad.ico
UninstallDisplayIcon={app}\EchoPad.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; The VB-Cable driver needs admin rights.
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
; Recordings folder lives in the user's Documents on purpose.
UsedUserAreasWarning=no

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "vbcable"; Description: "Instalar o VB-Cable (microfone virtual para o Discord) · donationware de www.vb-cable.com"
Name: "desktopicon"; Description: "Criar atalho na Área de Trabalho"

[Files]
; VB-Cable comes first: it is installed before EchoPad's own files.
Source: "stage\vbcable\*"; Excludes: "{#CableSetup}"; DestDir: "{tmp}\vbcable"; Flags: deleteafterinstall; Tasks: vbcable
Source: "stage\vbcable\{#CableSetup}"; DestDir: "{tmp}\vbcable"; Flags: deleteafterinstall; Tasks: vbcable; AfterInstall: InstallCable
Source: "stage\EchoPad.exe"; DestDir: "{app}"; Flags: ignoreversion

[Dirs]
; Where EchoPad saves replays when installed (see config::replays_dir).
Name: "{userdocs}\EchoPad\Gravações"; Flags: uninsneveruninstall

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\EchoPad.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\EchoPad.exe"; Tasks: desktopicon

[Run]
; Only offered when no restart is needed (VB-Cable already installed).
Filename: "{app}\EchoPad.exe"; Description: "Abrir o EchoPad"; Flags: nowait postinstall skipifsilent

[Code]
var
  CableInstalledNow: Boolean;
  TasksPrepared: Boolean;

function CableDriverPresent: Boolean;
begin
  Result :=
    FileExists(ExpandConstant('{sys}\drivers\vbaudio_cable64_win10.sys')) or
    FileExists(ExpandConstant('{sys}\drivers\vbaudio_cable64arm_win10.sys')) or
    FileExists(ExpandConstant('{sys}\drivers\vbaudio_cable64_win7.sys'));
end;

{ VB-Cable already on this PC: leave its task unticked and say so. }
procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and not TasksPrepared then
  begin
    TasksPrepared := True;
    if CableDriverPresent then
    begin
      WizardForm.TasksList.Checked[0] := False;
      WizardForm.TasksList.ItemCaption[0] :=
        'Reinstalar o VB-Cable (já está instalado neste PC) · www.vb-cable.com';
    end;
  end;
end;

procedure InstallCable;
var
  Setup, Dir: String;
  Code: Integer;
begin
  Dir := ExpandConstant('{tmp}\vbcable');
  Setup := Dir + '\{#CableSetup}';
  WizardForm.StatusLabel.Caption :=
    'Instalando o VB-Cable (microfone virtual)… pode levar alguns segundos.';
  WizardForm.Refresh;
  { -i -h: install without VB-Cable's own dialog. }
  if not Exec(Setup, '-i -h', Dir, SW_SHOWNORMAL, ewWaitUntilTerminated, Code)
     or not CableDriverPresent then
  begin
    MsgBox('A instalação automática do VB-Cable não terminou.' + #13#10#13#10 +
      'Vamos abrir o instalador do VB-Cable: clique em "Install Driver" e depois em OK.',
      mbInformation, MB_OK);
    Exec(Setup, '', Dir, SW_SHOWNORMAL, ewWaitUntilTerminated, Code);
  end;
  CableInstalledNow := CableDriverPresent;
  if not CableInstalledNow then
    MsgBox('O VB-Cable não foi instalado.' + #13#10#13#10 +
      'O EchoPad vai funcionar, mas seus amigos só vão ouvir os sons depois que ' +
      'você instalar o VB-Cable (www.vb-cable.com).', mbError, MB_OK);
end;

{ The new virtual audio device only shows up after a restart. }
function NeedRestart(): Boolean;
begin
  Result := CableInstalledNow;
end;
