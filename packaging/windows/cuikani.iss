; Instalador de Cuikani para Windows (Inno Setup 6).
; Lo compila el workflow .github/workflows/build.yml:
;   iscc /DAppVersion=<versión> packaging\windows\cuikani.iss
; Se instala por usuario (sin pedir permisos de administrador) en
; %LOCALAPPDATA%\Programs\Cuikani, con acceso en el menú Inicio y desinstalador.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{D2BD3909-D10A-4EFB-8037-F3927806932F}
AppName=Cuikani
AppVersion={#AppVersion}
AppVerName=Cuikani {#AppVersion}
AppPublisher=vgarcias
AppPublisherURL=https://github.com/vgarcias/Cuikani
AppSupportURL=https://github.com/vgarcias/Cuikani/issues
AppUpdatesURL=https://github.com/vgarcias/Cuikani/releases
DefaultDirName={autopf}\Cuikani
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=Cuikani-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\..\app\assets\cuikani.ico
UninstallDisplayIcon={app}\Cuikani.exe
UninstallDisplayName=Cuikani

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\app\target\release\cuikani.exe"; DestDir: "{app}"; DestName: "Cuikani.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Cuikani"; Filename: "{app}\Cuikani.exe"
Name: "{autodesktop}\Cuikani"; Filename: "{app}\Cuikani.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Cuikani.exe"; Description: "{cm:LaunchProgram,Cuikani}"; Flags: nowait postinstall skipifsilent
