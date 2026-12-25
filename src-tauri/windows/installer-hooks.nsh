; FUNG NSIS installer hooks (wired through bundle.windows.nsis.installerHooks).
;
; NSIS only overwrites files it installs, so an upgrade used to leave the
; previous version's resources behind - for example a whole Whisper model the
; new version no longer ships. The two runtime directories are FUNG's own and
; are replaced wholesale. `scripts` is a name anyone may already have in the
; folder they install into, so only the files FUNG ships are removed from it.
;
; A folder holding `.git` is a source checkout, where even `.venv-whisper`
; belongs to the developer: the hooks remove nothing there.
;
; When a script is added to the bundle, add it to FUNG_REMOVE_SCRIPTS (a test
; checks this). Keep the entry after a script is retired, so upgrades drop it.
; User data lives in %APPDATA%, not here.

!macro FUNG_REMOVE_PY name
  Delete "$INSTDIR\scripts\${name}.py"
  ; Python writes these at run time, so the installer's own list misses them.
  Delete "$INSTDIR\scripts\__pycache__\${name}.cpython-*.pyc"
!macroend

!macro FUNG_REMOVE_SCRIPTS
  !insertmacro FUNG_REMOVE_PY "diarize"
  !insertmacro FUNG_REMOVE_PY "extract_knowledge"
  !insertmacro FUNG_REMOVE_PY "fetch_media"
  !insertmacro FUNG_REMOVE_PY "openthai_edge"
  !insertmacro FUNG_REMOVE_PY "thai_ctc_alignment"
  !insertmacro FUNG_REMOVE_PY "transcode_audio"
  !insertmacro FUNG_REMOVE_PY "transcribe"
  !insertmacro FUNG_REMOVE_PY "transcribe_live"
  !insertmacro FUNG_REMOVE_PY "transcribe_openthai"
  !insertmacro FUNG_REMOVE_PY "transcribe_openthai_live"
  !insertmacro FUNG_REMOVE_PY "transcribe_qwen_detailed"
  !insertmacro FUNG_REMOVE_PY "transcribe_transformers"
  !insertmacro FUNG_REMOVE_PY "transcribe_transformers_live"
  Delete "$INSTDIR\scripts\knowledge-extraction-requirements.txt"
  ; Without /r these succeed only once the folder is empty.
  RMDir "$INSTDIR\scripts\__pycache__"
  RMDir "$INSTDIR\scripts"
!macroend

!macro FUNG_REMOVE_RESOURCES
  ${IfNot} ${FileExists} "$INSTDIR\.git"
    RMDir /r "$INSTDIR\.venv-whisper"
    RMDir /r "$INSTDIR\knowledge-parser-runtime"
    !insertmacro FUNG_REMOVE_SCRIPTS
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Tauri runs this hook before its own running-app check. Run the check first
  ; so a running FUNG can never leave a half-deleted install behind.
  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; Only clean an existing FUNG install; a fresh install has nothing stale.
  ${If} $INSTDIR != ""
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro FUNG_REMOVE_RESOURCES
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $INSTDIR != ""
    !insertmacro FUNG_REMOVE_RESOURCES
    RMDir "$INSTDIR"
  ${EndIf}
!macroend
