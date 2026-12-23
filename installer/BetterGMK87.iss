; Installer (Inno Setup 6). After `cargo build --release -p gmk87-app`, run
; `ISCC installer\BetterGMK87.iss`; the result is target\installer\BetterGMK87-setup.exe.
; This file and the terms are UTF-8 with BOM, which the accents need.

#define Exe "..\target\release\BetterGMK87.exe"
#define AppGuid "{BB231C51-7126-4658-9C6A-560BAB6DC0BF}"
#define Repository "https://github.com/caiobasf/BetterGMK87"

[Setup]
AppId={{#AppGuid}
AppName=BetterGMK87
AppVersion={#GetStringFileInfo(Exe, "ProductVersion")}
AppPublisher=BetterGMK87
AppPublisherURL={#Repository}
AppSupportURL={#Repository}/issues
AppUpdatesURL={#Repository}/releases
VersionInfoVersion={#GetVersionNumbersString(Exe)}
; Per user, without administrator rights. The path has no spaces of its own: the Claude Code hooks
; do not work with them.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\BetterGMK87
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Asks the user to close the app and never closes it: it may be flashing the keyboard.
AppMutex=BetterGMK87-running
CloseApplications=no
; The language is picked in the app's own screen.
ShowLanguageDialog=no
WizardStyle=modern
WizardSmallImageFile=..\assets\icon\BetterGMK87.png
SetupIconFile=..\assets\icon\BetterGMK87.ico
UninstallDisplayIcon={app}\BetterGMK87.exe
OutputDir=..\target\installer
OutputBaseFilename=BetterGMK87-setup
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"; LicenseFile: "terms-en.txt"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"; LicenseFile: "terms-pt.txt"

[Messages]
en.WizardLicense=Terms of use and privacy
pt.WizardLicense=Termos de uso e privacidade

[CustomMessages]
en.Preparing=Getting ready…
pt.Preparing=Preparando…
en.CrashTitle=Crash reports
pt.CrashTitle=Relatórios de falha
en.CrashNote=Optional: the app works the same either way.
pt.CrashNote=Opcional: o app funciona do mesmo jeito nos dois casos.
en.CrashText=If the app crashes, it can keep a report with its version, the system, the time and the error. The report stays on this computer. The next time the app opens, it shows you the text and you decide whether to publish it on GitHub.%n%nYou can change this in Settings > General > Privacy.
pt.CrashText=Se o app travar, ele pode guardar um relatório com a versão, o sistema, a hora e o erro. O relatório fica neste computador. Na próxima vez que o app abrir, ele mostra o texto e você decide se quer publicar no GitHub.%n%nVocê pode mudar isto em Configurações > Geral > Privacidade.
en.CrashAgree=I agree to keep a report when the app crashes
pt.CrashAgree=Concordo em guardar um relatório quando o app travar
en.CrashFailed=Your choice about crash reports could not be saved. Please check it in Settings > General > Privacy.
pt.CrashFailed=Não foi possível salvar sua escolha sobre os relatórios de falha. Confira em Configurações > Geral > Privacidade.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "terms-en.txt"; DestDir: "{app}"; DestName: "terms.txt"; Languages: en; Flags: ignoreversion
Source: "terms-pt.txt"; DestDir: "{app}"; DestName: "terms.txt"; Languages: pt; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\BetterGMK87"; Filename: "{app}\BetterGMK87.exe"
Name: "{autodesktop}\BetterGMK87"; Filename: "{app}\BetterGMK87.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\BetterGMK87.exe"; Description: "{cm:LaunchProgram,BetterGMK87}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\BetterGMK87.exe"; Parameters: "uninstall"; RunOnceId: "Hooks"; Flags: runhidden

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\BetterGMK87\crashes"

[Code]
var
  Crash: TInputOptionWizardPage;

{ The choice made before, here or in the app, so that updating does not undo it. }
function AgreedBefore: Boolean;
var
  Settings: AnsiString;
begin
  Result := LoadStringFromFile(ExpandConstant('{userappdata}\BetterGMK87\settings.json'), Settings)
    and (Pos('"crash_reports": true', String(Settings)) > 0);
end;

{ On screen while the antivirus checks the app, which takes seconds the first time it runs. }
function ShowPreparing: TSetupForm;
var
  Stripes: array of Integer;
  Stripe: TPanel;
  Text: TNewStaticText;
  I: Integer;
begin
#if Ver >= 0x06060000
  Result := CreateCustomForm(ScaleX(360), ScaleY(130), False, False);
#else
  Result := CreateCustomForm;
  Result.ClientWidth := ScaleX(360);
  Result.ClientHeight := ScaleY(130);
#endif
  Result.BorderStyle := bsNone;
  Result.Position := poScreenCenter;
  Result.Color := $100F0F;
  { theme::STRIPES, as BGR. }
  Stripes := [$47BB62, $27B8FD, $1F82F6, $3E3AE0, $973D96, $DC9D00];
  for I := 0 to 5 do
  begin
    Stripe := TPanel.Create(Result);
    Stripe.Parent := Result;
    Stripe.BevelOuter := bvNone;
    Stripe.ParentBackground := False;
    Stripe.Color := Stripes[I];
    Stripe.SetBounds(0, ScaleY(18 + I * 6), Result.ClientWidth, ScaleY(6));
  end;
  Text := TNewStaticText.Create(Result);
  Text.Parent := Result;
  Text.Font.Size := 14;
  Text.Font.Color := $F0FFFF;
  Text.Color := Result.Color;
  Text.Caption := CustomMessage('Preparing');
  Text.Left := ScaleX(24);
  Text.Top := ScaleY(76);
  Result.Show;
  Result.Refresh;
end;

{ The window people see is the app's (setup_screen.rs), which runs this same installer silently with
  the answers. The wizard below only shows if that window cannot open. }
function InitializeSetup: Boolean;
var
  Params, Dir: String;
  Code: Integer;
  Preparing: TSetupForm;
begin
  Result := True;
  if WizardSilent then
    Exit;
  try
    Preparing := ShowPreparing;
    try
      ExtractTemporaryFile('BetterGMK87.exe');
      { Without arguments it only ends: this is the slow first run. }
      Exec(ExpandConstant('{tmp}\BetterGMK87.exe'), 'setup-screen', '', SW_HIDE, ewWaitUntilTerminated, Code);
    finally
      Preparing.Free;
    end;
    Params := 'setup-screen --setup "' + ExpandConstant('{srcexe}') + '" --lang ' + ActiveLanguage;
    if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppGuid}_is1',
      'InstallLocation', Dir) and (Dir <> '') then
      Params := Params + ' --dir "' + RemoveBackslashUnlessRoot(Dir) + '"';
    if FileExists(ExpandConstant('{autodesktop}\BetterGMK87.lnk')) then
      Params := Params + ' --desktop';
    Result := not Exec(ExpandConstant('{tmp}\BetterGMK87.exe'), Params, '', SW_SHOW,
      ewWaitUntilTerminated, Code) or (Code <> 0);
  except
    Log(GetExceptionMessage);
  end;
end;

procedure InitializeWizard;
begin
  Crash := CreateInputOptionPage(wpLicense, CustomMessage('CrashTitle'), CustomMessage('CrashNote'),
    CustomMessage('CrashText'), False, False);
  Crash.Add(CustomMessage('CrashAgree'));
  Crash.Values[0] := AgreedBefore;
end;

{ The app's last screen opens after everything else, from a copy made before the files go away. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Copy: String;
  Code: Integer;
begin
  if UninstallSilent then
    Exit;
  Copy := ExpandConstant('{tmp}\BetterGMK87.exe');
  if CurUninstallStep = usUninstall then
    CopyFile(ExpandConstant('{app}\BetterGMK87.exe'), Copy, False)
  else if (CurUninstallStep = usDone) and FileExists(Copy) then
    Exec(Copy, 'goodbye ' + ActiveLanguage, '', SW_SHOW, ewWaitUntilTerminated, Code);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Choice: String;
  Code: Integer;
begin
  { A silent install asks nothing, so it changes nothing. }
  if (CurStep <> ssPostInstall) or WizardSilent then
    Exit;
  if Crash.Values[0] then
    Choice := 'on'
  else
    Choice := 'off';
  if not Exec(ExpandConstant('{app}\BetterGMK87.exe'), 'crash-reports ' + Choice, '', SW_HIDE,
    ewWaitUntilTerminated, Code) or (Code <> 0) then
    MsgBox(CustomMessage('CrashFailed'), mbError, MB_OK);
end;
