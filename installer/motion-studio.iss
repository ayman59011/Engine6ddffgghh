; Builds the Windows installer: iscc installer\motion-studio.iss
; It installs for the present user, so that no administrator is needed.
; Projects live in the user's MotionStudio folder, which neither setup nor removal touches.

[Setup]
AppId={{6E0B9E52-4B0D-4C1C-9B1E-5B7C0F3A2D61}
AppName=Motion Studio
AppVersion={#GetVersionNumbersString("..\target\release\motion-studio.exe")}
AppPublisher=Motion Studio
DefaultDirName={localappdata}\Programs\Motion Studio
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\target\installer
OutputBaseFilename=Motion-Studio-Setup
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\motion-studio.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if FileExists(CompilerPath + "\Languages\Arabic.isl")
Name: "arabic"; MessagesFile: "compiler:Languages\Arabic.isl"
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\motion-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\*LICENSE*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\OFL*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Motion Studio"; Filename: "{app}\motion-studio.exe"
Name: "{autodesktop}\Motion Studio"; Filename: "{app}\motion-studio.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\motion-studio.exe"; Description: "{cm:LaunchProgram,Motion Studio}"; Flags: nowait postinstall skipifsilent
