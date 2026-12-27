#ifndef Version
  #error Version required
#endif
#ifndef Binary
  #error Binary required
#endif
[Setup]
AppId={{D404483B-4DC3-4747-BDB1-A792CCD0B16C}
AppName=RustyManga
AppVersion={#Version}
VersionInfoVersion={#Version}.0
DefaultDirName={localappdata}\Programs\RustyManga
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
WizardStyle=modern
Compression=zip/3
OutputDir=..\..\target\installer
OutputBaseFilename=RustyManga-{#Version}-windows-x64-setup
SetupIconFile=..\..\crates\desktop\assets\rustymanga.ico
UninstallDisplayIcon={app}\rustymanga.exe
CloseApplications=no
RestartApplications=no
[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
[Files]
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Binary}"; DestDir: "{app}"; DestName: "rustymanga.exe"; Flags: ignoreversion
Source: "update-key.der"; DestDir: "{app}"; Flags: ignoreversion
Source: "browser-host.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\browser\*"; DestDir: "{app}\browser"; Flags: ignoreversion
[Registry]
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\org.rustymanga.reader"; ValueType: string; ValueName: ""; ValueData: "{app}\browser-host.json"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\org.rustymanga.reader"; ValueType: string; ValueName: ""; ValueData: "{app}\browser-host.json"; Flags: uninsdeletekey
[InstallDelete]
Type: files; Name: "{app}\update.ps1"
[Icons]
Name: "{autoprograms}\RustyManga"; Filename: "{app}\rustymanga.exe"
Name: "{autodesktop}\RustyManga"; Filename: "{app}\rustymanga.exe"; Tasks: desktopicon
[Run]
Filename: "{app}\rustymanga.exe"; Description: "{cm:LaunchProgram,RustyManga}"; Flags: postinstall nowait skipifsilent
