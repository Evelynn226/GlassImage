#define Version "0.3.0"
#define Payload "..\dist\GlassReader-" + Version + "-windows-x64\"

[Setup]
AppId={{8380C7DB-03E5-40DA-BC4F-2878F314C865}
AppName=GlassReader
AppVersion={#Version}
AppVerName=GlassReader {#Version}
VersionInfoDescription=GlassReader 安装程序
VersionInfoVersion={#Version}.0
DefaultDirName={userpf}\GlassReader Desktop
DisableDirPage=no
DisableProgramGroupPage=yes
DisableWelcomePage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\GlassReader.exe
OutputDir=..\dist
OutputBaseFilename=GlassReader-{#Version}-Setup-x64
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
AllowNetworkDrive=no
AllowUNCPath=no

[Languages]
Name: "zhcn"; MessagesFile: "ChineseSimplified.isl"

[Messages]
WelcomeLabel1=欢迎安装 GlassReader
WelcomeLabel2=这个向导将为当前账户安装 GlassReader {#Version}。%n%n下一步可选择安装盘符和文件夹。书架、阅读进度和偏好保存在用户数据目录中，卸载时也会保留。%n%n请先关闭正在使用的 GlassReader 窗口。
SelectDirDesc=选择 GlassReader 的安装盘符和文件夹
SelectDirBrowseLabel=直接输入安装路径，或点击“浏览”选择文件夹。请选择当前账户可写的独立目录。

[Tasks]
Name: "integration"; Description: "添加右键菜单、文件缩略图和“打开方式”选项"; GroupDescription: "文件管理器（保留当前默认应用）"
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "快捷方式"; Flags: unchecked

[Files]
Source: "{#Payload}GlassReader.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}reader_thumbnail.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}reader_pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}README.md"; DestDir: "{app}"; DestName: "使用指南.md"; Flags: ignoreversion
Source: "{#Payload}notices\*"; DestDir: "{app}\notices"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\GlassReader"; Filename: "{app}\GlassReader.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\GlassReader"; Filename: "{app}\GlassReader.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\GlassReader.exe"; Description: "启动 GlassReader"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\GlassReader.exe"; Parameters: "--unregister"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "RemoveReaderIntegration"

[Code]
function InitializeSetup(): Boolean;
var
  I: Integer;
  Files: TArrayOfString;
begin
  Result := ExpandConstant('{param:VerifyOnly|0}') <> '1';
  if Result then Exit;
  { Unpack only in Setup's private temporary folder. No tasks or registry changes. }
  Files := ['GlassReader.exe', 'reader_thumbnail.dll', 'reader_pdfium.dll', '使用指南.md'];
  for I := 0 to GetArrayLength(Files)-1 do begin
    ExtractTemporaryFile(Files[I]);
    Log('Verified payload ' + Files[I] + ' ' + GetSHA256OfFile(ExpandConstant('{tmp}\') + Files[I]));
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Folder: String;
begin
  Result := '';
  Folder := AddBackslash(ExpandConstant('{app}'));
  if FileExists(Folder + 'GlassReader.exe') and not FileExists(Folder + 'unins000.dat') then
    Result := '这个目录中已有其他 GlassReader 副本。请返回上一步，选择独立的新目录以保留原有文件。';
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Code: Integer;
  Arg: String;
begin
  if Step <> ssPostInstall then Exit;
  if WizardIsTaskSelected('integration') then Arg := '--register'
  else Arg := '--unregister';
  if not Exec(ExpandConstant('{app}\GlassReader.exe'), Arg, ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    SuppressibleMsgBox('无法更新文件关联。请打开 GlassReader，在“阅读设置”中检查右键菜单与文件缩略图。', mbError, MB_OK, IDOK);
end;
