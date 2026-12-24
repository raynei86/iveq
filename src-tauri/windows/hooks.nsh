; "Open with iveq" for novels. Tauri's own file associations would make iveq the
; default app for them, so tauri.windows.conf.json has only .iveq, and the rest is here.
; OpenWithProgids adds an app to the "Open with" menu and leaves the default alone.

!macro IVEQ_OFFER EXT
  WriteRegStr SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "iveq.Novel" ""
!macroend

; Takes out only iveq's own value: other apps use the same keys.
!macro IVEQ_WITHDRAW EXT
  DeleteRegValue SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "iveq.Novel"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\iveq.Novel" "" "Novel"
  WriteRegStr SHCTX "Software\Classes\iveq.Novel\DefaultIcon" "" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr SHCTX "Software\Classes\iveq.Novel\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !insertmacro IVEQ_OFFER "epub"
  !insertmacro IVEQ_OFFER "txt"
  !insertmacro IVEQ_OFFER "html"
  !insertmacro IVEQ_OFFER "htm"
  !insertmacro IVEQ_OFFER "xhtml"
  !insertmacro UPDATEFILEASSOC
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro IVEQ_WITHDRAW "epub"
  !insertmacro IVEQ_WITHDRAW "txt"
  !insertmacro IVEQ_WITHDRAW "html"
  !insertmacro IVEQ_WITHDRAW "htm"
  !insertmacro IVEQ_WITHDRAW "xhtml"
  DeleteRegKey SHCTX "Software\Classes\iveq.Novel"
  ; After an update, Tauri's backup of the earlier app for .iveq is iveq itself.
  DeleteRegKey SHCTX "Software\Classes\.iveq"
  !insertmacro UPDATEFILEASSOC
!macroend
