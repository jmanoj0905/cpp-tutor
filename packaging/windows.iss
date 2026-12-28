; The Windows installer, for one user and without administrator rights.
; Built by scripts/package-windows.sh, which sets the variables.
#define Version GetEnv("APP_VERSION")
#define Arch GetEnv("APP_ARCH")
#define Stage GetEnv("APP_STAGE")

[Setup]
AppId={{6B0F6E0C-6D7B-4C57-9A53-0B8C1B6C2E11}
AppName=CPP-TUTOR
AppVersion={#Version}
AppVerName=CPP-TUTOR {#Version}
AppPublisher=CPP-TUTOR
AppPublisherURL=https://github.com/jmanoj0905/cpp-tutor
AppSupportURL=https://github.com/jmanoj0905/cpp-tutor/issues
VersionInfoVersion={#Version}
DefaultDirName={autopf}\cpp-tutor
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
MinVersion=10.0.17763
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
SetupIconFile=..\crates\app\assets\icon\logo.ico
UninstallDisplayIcon={app}\cpp-tutor-app.exe
UninstallDisplayName=CPP-TUTOR
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; An update replaces the program while it runs: close it first.
CloseApplications=yes
RestartApplications=no
OutputDir={#GetEnv("APP_DIST")}
OutputBaseFilename=cpp-tutor-{#Version}-windows-{#Arch}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\CPP-TUTOR"; Filename: "{app}\cpp-tutor-app.exe"
Name: "{autodesktop}\CPP-TUTOR"; Filename: "{app}\cpp-tutor-app.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\cpp-tutor-app.exe"; Description: "{cm:LaunchProgram,CPP-TUTOR}"; Flags: nowait postinstall skipifsilent
