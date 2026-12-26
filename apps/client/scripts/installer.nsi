; 01Code Windows NSIS 安装脚本
; 双击即可安装（用户级，无需管理员权限），安装前静默卸载旧版安装包并保留用户数据。
;
; 编译：
;   makensis /DAPPVERSION=1.0.0 /DSTAGE_DIR=dist/01Code-1.0.0-windows-x86_64 scripts\installer.nsi
;
; 用户数据保护：data/、plugins/、skills/、workspace/、fai/plugins/*.yml 在卸载旧版前
; 用同卷 Rename 整目录搬移到同级备份目录，安装完成后原样恢复；卸载器本身也默认保留这些数据。

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrLoc

!ifndef APPNAME
  !define APPNAME "01Code"
!endif
!ifndef APPVERSION
  !define APPVERSION "1.0.0"
!endif
!ifndef STAGE_DIR
  !define STAGE_DIR "dist/01Code-${APPVERSION}-windows-x86_64"
!endif
!ifndef OUTFILE
  !define OUTFILE "${__FILEDIR__}\..\dist\01Code-Setup-${APPVERSION}.exe"
!endif

Name "${APPNAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\01Code"
InstallDirRegKey HKCU "Software\01Code" "InstallDir"
RequestExecutionLevel user
Unicode true
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\01Code"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var /GLOBAL BackupDir
Var /GLOBAL OldUninstaller
Var /GLOBAL OldQuiet

; ───────────────────────── 用户数据备份 / 恢复 ─────────────────────────

; 备份目录放在安装目录的同级（同卷），用 Rename 整目录搬移，
; 避免 CopyFiles 不递归复制子目录导致插件/技能/数据嵌套文件丢失。
Function BackupUserData
  StrCpy $BackupDir "$INSTDIR\..\01Code-upgrade-backup"
  IfFileExists "$BackupDir" 0 +2
    RMDir /r "$BackupDir"
  CreateDirectory "$BackupDir"
  IfFileExists "$INSTDIR\data" 0 +2
    Rename "$INSTDIR\data" "$BackupDir\data"
  IfFileExists "$INSTDIR\plugins" 0 +2
    Rename "$INSTDIR\plugins" "$BackupDir\plugins"
  IfFileExists "$INSTDIR\skills" 0 +2
    Rename "$INSTDIR\skills" "$BackupDir\skills"
  IfFileExists "$INSTDIR\workspace" 0 +2
    Rename "$INSTDIR\workspace" "$BackupDir\workspace"
  ${If} ${FileExists} "$INSTDIR\fai\plugins\capy.yml"
    CreateDirectory "$BackupDir\fai\plugins"
    Rename "$INSTDIR\fai\plugins\capy.yml" "$BackupDir\fai\plugins\capy.yml"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\fai\plugins\ptero.yml"
    CreateDirectory "$BackupDir\fai\plugins"
    Rename "$INSTDIR\fai\plugins\ptero.yml" "$BackupDir\fai\plugins\ptero.yml"
  ${EndIf}
FunctionEnd

Function RestoreUserData
  IfFileExists "$BackupDir\data" 0 +2
    Rename "$BackupDir\data" "$INSTDIR\data"
  IfFileExists "$BackupDir\plugins" 0 +2
    Rename "$BackupDir\plugins" "$INSTDIR\plugins"
  IfFileExists "$BackupDir\skills" 0 +2
    Rename "$BackupDir\skills" "$INSTDIR\skills"
  IfFileExists "$BackupDir\workspace" 0 +2
    Rename "$BackupDir\workspace" "$INSTDIR\workspace"
  ${If} ${FileExists} "$BackupDir\fai\plugins\capy.yml"
    CreateDirectory "$INSTDIR\fai\plugins"
    Rename "$BackupDir\fai\plugins\capy.yml" "$INSTDIR\fai\plugins\capy.yml"
  ${EndIf}
  ${If} ${FileExists} "$BackupDir\fai\plugins\ptero.yml"
    CreateDirectory "$INSTDIR\fai\plugins"
    Rename "$BackupDir\fai\plugins\ptero.yml" "$INSTDIR\fai\plugins\ptero.yml"
  ${EndIf}
  IfFileExists "$BackupDir" 0 +2
    RMDir /r "$BackupDir"
FunctionEnd

; ───────────────────── 注册表查找并静默卸载旧版 ─────────────────────

!macro CHECK_UNINST ROOT
  ; 输入：$9 = 完整注册表键路径；若 DisplayName 含 01Code / Coding01，
  ; 输出 $OldUninstaller / $OldQuiet。NSIS 的 ReadRegStr 根键必须是字面量。
  ReadRegStr $1 ${ROOT} "$9" "DisplayName"
  ${If} $1 != ""
    ${StrLoc} $2 $1 "01Code" ">"
    ${If} $2 == ""
      ${StrLoc} $2 $1 "01code" ">"
    ${EndIf}
    ${If} $2 == ""
      ${StrLoc} $2 $1 "Coding01" ">"
    ${EndIf}
    ${If} $2 == ""
      ${StrLoc} $2 $1 "coding01" ">"
    ${EndIf}
    ${If} $2 != ""
      ReadRegStr $OldQuiet ${ROOT} "$9" "QuietUninstallString"
      ReadRegStr $OldUninstaller ${ROOT} "$9" "UninstallString"
      ${If} $OldUninstaller == ""
        StrCpy $OldUninstaller $OldQuiet
      ${EndIf}
      DetailPrint "发现旧版：$1，准备静默卸载"
    ${EndIf}
  ${EndIf}
!macroend

Function RunOldUninstall
  ${If} $OldQuiet != ""
    ExecWait '$OldQuiet' $3
  ${Else}
    ; NSIS 旧版用 /S，Inno 旧版用 /VERYSILENT；UninstallString 自带引号时不要重复包裹
    ${StrLoc} $4 $OldUninstaller "$\"" ">"
    ${If} $4 == "0"
      ExecWait '$OldUninstaller /S' $3
      ${If} $3 != 0
        ExecWait '$OldUninstaller /VERYSILENT /SUPPRESSMSGBOXES /NORESTART' $3
      ${EndIf}
    ${Else}
      ExecWait '"$OldUninstaller" /S' $3
      ${If} $3 != 0
        ExecWait '"$OldUninstaller" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART' $3
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Sleep 300
FunctionEnd

Function UninstallPrevious
  ; 先枚举 HKCU / HKLM 下全部匹配的旧版条目（期间不执行卸载，避免注册表项被删导致枚举跳项），
  ; 枚举完成后逐一静默卸载；无旧版直接返回。
  StrCpy $6 0
  StrCpy $0 0
  _loop_cu:
    EnumRegKey $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall" $0
    StrCmp $2 "" _done_cu
    IntOp $0 $0 + 1
    StrCpy $9 "Software\Microsoft\Windows\CurrentVersion\Uninstall\$2"
    StrCpy $OldUninstaller ""
    StrCpy $OldQuiet ""
    !insertmacro CHECK_UNINST HKCU
    ${If} $OldUninstaller != ""
      Push "$OldQuiet|$OldUninstaller"
      IntOp $6 $6 + 1
    ${EndIf}
    Goto _loop_cu
  _done_cu:
    StrCpy $0 0
    _loop_lm:
      EnumRegKey $2 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall" $0
      StrCmp $2 "" _done_lm
      IntOp $0 $0 + 1
      StrCpy $9 "Software\Microsoft\Windows\CurrentVersion\Uninstall\$2"
      StrCpy $OldUninstaller ""
      StrCpy $OldQuiet ""
      !insertmacro CHECK_UNINST HKLM
      ${If} $OldUninstaller != ""
        Push "$OldQuiet|$OldUninstaller"
        IntOp $6 $6 + 1
      ${EndIf}
      Goto _loop_lm
  _done_lm:
  _run_loop:
    ${If} $6 == 0
      Goto _run_done
    ${EndIf}
    IntOp $6 $6 - 1
    Pop $8
    ${StrLoc} $7 $8 "|" ">"
    StrCpy $OldQuiet $8 $7
    IntOp $7 $7 + 1
    StrCpy $OldUninstaller $8 "" $7
    Call RunOldUninstall
    Goto _run_loop
  _run_done:
FunctionEnd

; ───────────────────────── 安装主段 ─────────────────────────
; 编译期切到打包暂存目录，File 全部使用相对路径（NSIS 对绝对路径的目录前缀解析不稳定）

!cd "${STAGE_DIR}"

Section "安装 01Code" SEC_MAIN
  Call BackupUserData
  Call UninstallPrevious

  SetOutPath "$INSTDIR"
  File "coding01.exe"
  File "README.md"
  File "LICENSE"

  SetOutPath "$INSTDIR\fai"
  File /nonfatal "fai\FreeAIControl.exe"
  File /nonfatal "fai\FAI-README.txt"
  File /nonfatal "fai\capy.yml.example"
  SetOutPath "$INSTDIR\fai\plugins"
  File /nonfatal "fai\plugins\capy2api.dll"
  File /nonfatal "fai\plugins\ptero.dll"

  SetOutPath "$INSTDIR\licenses"
  File /nonfatal "licenses\*.*"

  Call RestoreUserData

  ; 开始菜单与桌面快捷方式
  CreateDirectory "$SMPROGRAMS\01Code"
  CreateShortcut "$SMPROGRAMS\01Code\01Code.lnk" "$INSTDIR\coding01.exe"
  CreateShortcut "$SMPROGRAMS\01Code\卸载 01Code.lnk" "$INSTDIR\uninstall.exe"
  CreateShortcut "$DESKTOP\01Code.lnk" "$INSTDIR\coding01.exe"

  ; 写卸载信息（供下次安装前静默卸载）
  WriteRegStr HKCU "Software\01Code" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "01Code"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APPVERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\coding01.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Cheerimy Studio"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"

  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

; ───────────────────────── 卸载器 ─────────────────────────

Section "Uninstall"
  ; 仅删除程序本体与运行时；用户数据完整保留
  Delete "$INSTDIR\coding01.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\fai\FreeAIControl.exe"
  Delete "$INSTDIR\fai\FAI-README.txt"
  Delete "$INSTDIR\fai\capy.yml.example"
  Delete "$INSTDIR\fai\plugins\capy2api.dll"
  Delete "$INSTDIR\fai\plugins\ptero.dll"
  Delete "$INSTDIR\licenses\OFL-NotoCJK.txt"
  Delete "$INSTDIR\licenses\OFL-JetBrainsMono.txt"
  RMDir "$INSTDIR\licenses"
  RMDir "$INSTDIR\fai\plugins"
  RMDir "$INSTDIR\fai"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\01Code\01Code.lnk"
  Delete "$SMPROGRAMS\01Code\卸载 01Code.lnk"
  RMDir "$SMPROGRAMS\01Code"
  Delete "$DESKTOP\01Code.lnk"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegValue HKCU "Software\01Code" "InstallDir"
  DeleteRegKey /ifempty HKCU "Software\01Code"
SectionEnd
