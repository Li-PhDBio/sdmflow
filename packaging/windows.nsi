Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!ifndef PACKAGE
!error "PACKAGE required"
!endif
!ifndef TARGET
!error "TARGET required"
!endif
Name "Sdmflow"
OutFile "${TARGET}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Sdmflow"
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "安装 Windows x64 离线版。请选择一个空目录，无需管理员权限。安装不会修改 PATH，也不需要额外安装 R、Java 或 Python。$\r$\n$\r$\n项目和输出保存在您选择的数据目录中。卸载时会保留这些资料。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Sdmflow.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${RunningX64}
    SetErrorLevel 3
    MessageBox MB_ICONSTOP "需要 64 位 Windows。" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "Sdmflow"
  IfFileExists "$INSTDIR\*.*" 0 install
  FindFirst $0 $1 "$INSTDIR\*.*"
  loop:
    StrCmp $1 "" done
    StrCmp $1 "." next
    StrCmp $1 ".." next
    FindClose $0
    SetErrorLevel 4
    MessageBox MB_ICONSTOP "安装目录已有文件。请先卸载旧版本或选择新的空目录。" /SD IDOK
    Abort
  next:
    FindNext $0 $1
    Goto loop
  done:
    FindClose $0
  install:
  ClearErrors
  SetOutPath "$INSTDIR"
  SetOverwrite off
  File /r "${PACKAGE}\*.*"
  IfErrors fail
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors fail
  Goto finish
  fail:
  SetErrorLevel 5
  Abort
  finish:
SectionEnd

Section "Uninstall"
  !include "${UNINSTALL_LIST}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
