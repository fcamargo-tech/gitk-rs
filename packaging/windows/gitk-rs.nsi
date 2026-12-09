; The gitk-rs installer for Windows (NSIS 3), built by
; scripts/package-windows.sh:
;
;   makensis -DVERSION=0.6.0 -DVERSION4=0.6.0.0 -DSTAGE=<dir> -DOUTFILE=<setup.exe> gitk-rs.nsi
;
; STAGE holds the files to install. gitk-rs is installed for the current
; user, without administrator rights, in %LOCALAPPDATA%\Programs\gitk-rs:
;
;   bin\gitk-rs.exe  the program, a GUI program, which shortcuts and
;                    Explorer's menu start
;   bin\gitk-rs.com  the same program marked as a console program, which
;                    terminals run (see src/detach/windows.rs)
;
; with a Start menu shortcut, "Open gitk-rs here" in Explorer's menus of
; folders, bin on the user's PATH, and an entry in Settings > Apps to
; uninstall it. The last three are optional, and so is replacing gitk: Git
; for Windows' gitk then starts gitk-rs (see gitk.ps1). The silent install
; (/S, and /D=<dir> for another folder) has all of them but gitk, which /GITK
; adds. An installation selects gitk if the one before had it. Uninstalling
; puts Git's gitk back, and keeps the settings, in %APPDATA%\gitk-rs.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include x64.nsh
!include FileFunc.nsh
!include Sections.nsh
!include WinMessages.nsh

!define NAME "gitk-rs"
!define PUBLISHER "The gitk-rs authors"
!define URL "https://github.com/fcamargo-tech/gitk-rs"
!define GIT_DOWNLOAD "https://git-scm.com/download/win"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\gitk-rs"
; Explorer's menus of a folder, and of a folder's background.
!define MENU_KEY "Software\Classes\Directory\shell\gitk-rs"
!define BACKGROUND_MENU_KEY "Software\Classes\Directory\Background\shell\gitk-rs"
!define MENU_TEXT "Open gitk-rs here"
!define SHORTCUT "$SMPROGRAMS\gitk-rs.lnk"
!define SMTO_ABORTIFHUNG 0x0002

Name "${NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\gitk-rs"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"

VIProductVersion "${VERSION4}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${NAME} setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "2026 ${PUBLISHER}. GPL-2.0-or-later."

!define MUI_ICON "${STAGE}/gitk-rs.ico"
!define MUI_UNICON "${STAGE}/gitk-rs.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC

; The license is for information: gitk-rs can be used without accepting it.
!define MUI_LICENSEPAGE_TEXT_TOP "gitk-rs is free software, under the GNU General Public License."
!define MUI_LICENSEPAGE_TEXT_BOTTOM "You need not accept this license to use gitk-rs. It sets the terms for changing gitk-rs and for passing it on."
!define MUI_LICENSEPAGE_BUTTON "$(^NextBtn)"
!insertmacro MUI_PAGE_LICENSE "${STAGE}/LICENSE.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "gitk-rs is installed"
!define MUI_FINISHPAGE_TEXT "Start gitk-rs in a git repository:$\r$\n$\r$\n\
  - in a terminal, with gitk-rs (open a new terminal, which has the new PATH),$\r$\n\
  - with ${MENU_TEXT} in a folder's menu in Explorer (under Show more options on Windows 11),$\r$\n\
  - or from the Start menu, which asks for a repository."
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; Adds bin to the user's PATH, or takes it out (ACTION: add or remove), and
; tells the programs that listen (Explorer, which starts new terminals).
!macro Path ACTION
  InitPluginsDir
  File "/oname=$PLUGINSDIR\path.ps1" "${STAGE}/path.ps1"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\path.ps1" ${ACTION} "$INSTDIR\bin"'
  Pop $0
  ${If} $0 != 0
    DetailPrint "The PATH could not be changed ($0)."
  ${EndIf}
  ; SMTO_ABORTIFHUNG: without it, each hung window holds the broadcast up for
  ; the whole timeout (NSIS's SendMessage cannot set the flag).
  System::Call 'user32::SendMessageTimeout(p ${HWND_BROADCAST}, i ${WM_SETTINGCHANGE}, p 0, t "Environment", i ${SMTO_ABORTIFHUNG}, i 5000, *p .r0)'
!macroend

; Makes Git for Windows' gitk start gitk-rs (ACTION: replace), or puts Git's
; gitk back (restore), with gitk.ps1, leaving its exit status in $0. It asks
; for administrator rights (a UAC prompt) when Git for Windows is installed
; for all users, and changes nothing if they are refused.
!macro Gitk ACTION
  InitPluginsDir
  File "/oname=$PLUGINSDIR\gitk.ps1" "${STAGE}/gitk.ps1"
  File "/oname=$PLUGINSDIR\gitk" "${STAGE}/gitk"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\gitk.ps1" ${ACTION} -Program "$INSTDIR\bin\gitk-rs.exe" -Template "$PLUGINSDIR\gitk"'
  Pop $0
!macroend

!macro RemoveMenu
  DeleteRegKey HKCU "${MENU_KEY}"
  DeleteRegKey HKCU "${BACKGROUND_MENU_KEY}"
!macroend

Function .onInit
  SetRegView 64
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "gitk-rs needs Windows 10 or later." /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "gitk-rs needs a 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  SearchPath $0 "git.exe"
  ${If} $0 == ""
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "gitk-rs runs git, which was not found.$\r$\n$\r$\n\
      Install Git for Windows (${GIT_DOWNLOAD}), before or after gitk-rs.$\r$\n$\r$\n\
      Install gitk-rs now?" /SD IDOK IDOK +2
    Abort
  ${EndIf}
  Call SelectGitk
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

Section "gitk-rs" SecProgram
  SectionIn RO
  SetOutPath "$INSTDIR\bin"
  File "${STAGE}/gitk-rs.exe"
  File "${STAGE}/gitk-rs.com"
  SetOutPath "$INSTDIR"
  File "${STAGE}/LICENSE.txt"
  File "${STAGE}/LICENSE-DejaVu.txt"
  File "${STAGE}/README.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Settings > Apps.
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\bin\gitk-rs.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${URL}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLUpdateInfo" "${URL}/releases"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "Start menu shortcut" SecShortcut
  ; Started from the Start menu, gitk-rs asks for a repository, beginning
  ; in the user's folder.
  SetOutPath "$PROFILE"
  CreateShortcut "${SHORTCUT}" "$INSTDIR\bin\gitk-rs.exe"
  SetOutPath "$INSTDIR"
SectionEnd

Section "${MENU_TEXT} (Explorer)" SecMenu
  ; %V. ends in "\." for a drive (C:\.), which "C:\" would not: the
  ; backslash would quote the double quote. Windows drops the final ".".
  WriteRegStr HKCU "${MENU_KEY}" "" "${MENU_TEXT}"
  WriteRegStr HKCU "${MENU_KEY}" "Icon" "$INSTDIR\bin\gitk-rs.exe"
  WriteRegStr HKCU "${MENU_KEY}\command" "" '"$INSTDIR\bin\gitk-rs.exe" "--cd=%1"'
  WriteRegStr HKCU "${BACKGROUND_MENU_KEY}" "" "${MENU_TEXT}"
  WriteRegStr HKCU "${BACKGROUND_MENU_KEY}" "Icon" "$INSTDIR\bin\gitk-rs.exe"
  WriteRegStr HKCU "${BACKGROUND_MENU_KEY}\command" "" '"$INSTDIR\bin\gitk-rs.exe" "--cd=%V."'
SectionEnd

Section "Add gitk-rs to the PATH" SecPath
  !insertmacro Path add
SectionEnd

Section /o "Use gitk-rs as gitk" SecGitk
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "ReplaceGitk" 1
  !insertmacro Gitk replace
  ${If} $0 == 2
    MessageBox MB_OK|MB_ICONEXCLAMATION "gitk was not replaced: Git for Windows was not found.$\r$\n$\r$\n\
      Install it (${GIT_DOWNLOAD}), then run this installer again." /SD IDOK
  ${ElseIf} $0 == 3
    MessageBox MB_OK|MB_ICONEXCLAMATION "gitk was not replaced: Git for Windows is installed for all users, \
      and changing it needs administrator rights." /SD IDOK
  ${ElseIf} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "gitk could not be replaced ($0): Show details says why." /SD IDOK
  ${EndIf}
SectionEnd

; Takes out what an earlier installation added and this one does not.
Section "-Clean up"
  ${IfNot} ${SectionIsSelected} ${SecShortcut}
    Delete "${SHORTCUT}"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SecMenu}
    !insertmacro RemoveMenu
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SecPath}
    !insertmacro Path remove
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SecGitk}
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "ReplaceGitk" 0
    !insertmacro Gitk restore
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "Git's gitk could not be put back ($0): Show details says why." /SD IDOK
    ${EndIf}
  ${EndIf}
SectionEnd

; Selects "Use gitk-rs as gitk" if the installation before had it, or for
; the option /GITK. (After the sections, whose numbers it needs.)
Function SelectGitk
  ReadRegDWORD $0 HKCU "${UNINSTALL_KEY}" "ReplaceGitk"
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/GITK" $2
  ${If} $0 == 1
  ${OrIfNot} ${Errors}
    !insertmacro SelectSection ${SecGitk}
  ${EndIf}
FunctionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecProgram} "gitk-rs itself."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecShortcut} "Start gitk-rs from the Start menu, choosing a repository."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMenu} "Open the repository of a folder from its menu in Explorer."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} "Run gitk-rs in a terminal, by name."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecGitk} "Make gitk, and git gui's history views, open gitk-rs. Git's gitk stays, as gitk-tcl. May ask for administrator rights."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; First: the gitk that replace wrote cannot start gitk-rs once it is gone.
  !insertmacro Gitk restore
  ${If} $0 != 0
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "Git's gitk could not be put back ($0): Show details says why. \
      Without gitk-rs, gitk would not start.$\r$\n$\r$\nUninstall gitk-rs anyway?" /SD IDOK IDOK +2
    Abort
  ${EndIf}
  !insertmacro Path remove
  !insertmacro RemoveMenu
  Delete "${SHORTCUT}"
  Delete "$INSTDIR\bin\gitk-rs.exe"
  Delete "$INSTDIR\bin\gitk-rs.com"
  RMDir "$INSTDIR\bin"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\LICENSE-DejaVu.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
