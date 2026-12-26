; FoidyHub - Inno Setup Script
; Автоматический установщик для Windows (10/11)

#ifndef MyAppVersion
#define MyAppVersion "1.0.0"
#endif

#ifndef MyOutputDir
#define MyOutputDir "dist"
#endif

#define MyAppName "FoidyHub"
#define MyAppPublisher "Foidy Technologies"
#define MyAppURL "https://github.com/foidy/FoidyHub"
#define MyAppExeName "FoidyHub.exe"

[Setup]
; Уникальный GUID приложения
AppId={{9F82A4D1-5C2B-4E38-9A8C-3B48F1F4D201}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes

; Закрывать запущенный процесс при обновлении по его мьютексу
AppMutex=FoidyHub_Rust_SingleInstance
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no

; Настройка прав (позволяет установку как обычному пользователю, так и администратору)
PrivilegesRequiredOverridesAllowed=dialog
PrivilegesRequired=lowest

; Автоматический выбор языка по языку интерфейса Windows
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage

OutputDir={#MyOutputDir}
OutputBaseFilename=FoidyHubSetup
SetupIconFile=icons\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} Setup
VersionInfoVersion={#MyAppVersion}
VersionInfoCopyright=Copyright © 2026 {#MyAppPublisher}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern

; Мультиязычность: Английский (по умолчанию) и Русский
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"; LicenseFile: "installer_license_en.txt"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"; LicenseFile: "installer_license_ru.txt"

[CustomMessages]
english.CreateStartMenuIcon=Add shortcut to Start Menu
russian.CreateStartMenuIcon=Создать ярлык в меню «Пуск»

[Tasks]
Name: "startmenuicon"; Description: "{cm:CreateStartMenuIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MyOutputDir}\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: startmenuicon
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"; Tasks: startmenuicon
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "{#MyAppName}"; Flags: dontcreatekey uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\foidyhub"; ValueType: string; ValueData: "URL:FoidyHub Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\foidyhub"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\foidyhub\DefaultIcon"; ValueType: string; ValueData: "{app}\{#MyAppExeName},0"
Root: HKA; Subkey: "Software\Classes\foidyhub\shell\open\command"; ValueType: string; ValueData: """{app}\{#MyAppExeName}"" ""%1"""

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall runasoriginaluser skipifsilent
Filename: "{app}\{#MyAppExeName}"; Parameters: "--updated"; Flags: nowait runasoriginaluser skipifnotsilent; Check: ShouldAutoRelaunch

[Code]
function ShouldAutoRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Retries: Integer;
  ResultCode: Integer;
begin
  Result := '';
  if WizardSilent then
  begin
    Retries := 0;
    while CheckForMutexes('FoidyHub_Rust_SingleInstance') and (Retries < 25) do
    begin
      Sleep(200);
      Retries := Retries + 1;
    end;
    if CheckForMutexes('FoidyHub_Rust_SingleInstance') then
    begin
      Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      Sleep(400);
    end;
  end;
end;
