; Additions to Tauri's installer template.
;
; Over another version, the wizard's "existing installation" page starts on "install over
; it" instead of "uninstall first": the uninstaller has an option that deletes the data.
; For the same version the first choice (reinstall) stays selected.
;
; Afterwards Explorer is told to read icons anew. It keeps those of the version before
; otherwise, on the desktop and in the start menu.
!define MUI_CUSTOMFUNCTION_GUIINIT YehanGuiInit

; A small update keeps the previous files as *.old for a moment (src-tauri/src/finish.rs).
; Should one be left behind, neither installing nor uninstalling may leave it there.
!macro YehanRemoveUpdateFiles
  Delete "$INSTDIR\yehan.exe.old"
  Delete "$INSTDIR\yehan.exe.new"
  Delete "$INSTDIR\LICENSE.txt.old"
  Delete "$INSTDIR\LICENSE.txt.new"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.md.old"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.md.new"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro YehanRemoveUpdateFiles
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro YehanRemoveUpdateFiles
  ; SHCNE_ASSOCCHANGED
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; The template's variables only exist from here on.
!macro NSIS_HOOK_PREFINISHPAGE
  Function YehanGuiInit
    Push $0
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $0
      ${IfThen} $0 <> 0 ${|} StrCpy $ReinstallPageCheck 2 ${|}
    ${EndIf}
    Pop $0
  FunctionEnd
!macroend
