; Chrome keeps the messaging host running, which would lock its file. The extension
; starts it again by itself.
!macro STOP_MESSAGING_HOST
  nsExec::Exec 'taskkill /F /IM eclipse-native-host.exe'
  Pop $0
  Sleep 300
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Otherwise the extension starts the host again within a second, while its file is replaced.
  ; It is registered again below, and by the application each time it starts.
  ${If} ${FileExists} "$INSTDIR\eclipse-native-host.exe"
    nsExec::Exec '"$INSTDIR\eclipse-native-host.exe" --unregister'
    Pop $0
  ${EndIf}
  !insertmacro STOP_MESSAGING_HOST
  ; llama.cpp loads every backend it finds, so none of an earlier version may remain.
  Delete "$INSTDIR\runtime\*.dll"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec '"$INSTDIR\eclipse-native-host.exe" --register'
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec '"$INSTDIR\eclipse-native-host.exe" --unregister'
  Pop $0
  !insertmacro STOP_MESSAGING_HOST
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Project Eclipse"
  ${EndIf}
  ; Only files that Eclipse created, and only if the user chose to delete the data.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    Delete "$LOCALAPPDATA\ProjectEclipse\*.json"
    Delete "$LOCALAPPDATA\ProjectEclipse\ai.log"
    Delete "$LOCALAPPDATA\ProjectEclipse\ipc.key"
    Delete "$LOCALAPPDATA\ProjectEclipse\instance.lock"
    RMDir "$LOCALAPPDATA\ProjectEclipse"
  ${EndIf}
!macroend
