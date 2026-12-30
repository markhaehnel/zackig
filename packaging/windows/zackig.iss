[Setup]
AppId=io.github.markhaehnel.zackig
AppName=Zackig
AppVersion={#ZackigVersion}
DefaultDirName={userpf}\Zackig
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\zackig.exe
Compression=lzma2
SolidCompression=yes

[Files]
Source: "{#ZackigExecutable}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Zackig"; Filename: "{app}\zackig.exe"; WorkingDir: "{app}"
