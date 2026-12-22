; Additions to Tauri's installer template.
;
; Over another version, the wizard's "existing installation" page starts on "install over
; it" instead of "uninstall first": the uninstaller has an option that deletes the data.
; For the same version the first choice (reinstall) stays selected.
!define MUI_CUSTOMFUNCTION_GUIINIT YehanGuiInit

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
