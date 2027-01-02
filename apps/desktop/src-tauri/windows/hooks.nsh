; Chrome keeps the messaging host running, which would lock its file. The extension
; starts it again by itself.
!macro STOP_MESSAGING_HOST
  nsExec::Exec 'taskkill /F /IM eclipse-native-host.exe'
  Pop $0
  Sleep 300
!macroend

; Until version 0.4.1 the application was called "Project Eclipse" and had its own folder, its own
; entry under "Installed apps" and its own start at sign-in. All of that is replaced. Settings,
; tasks and models are in another folder and stay: the update mode of the uninstaller keeps them.
!macro REPLACE_PROJECT_ECLIPSE
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Project Eclipse" "InstallLocation"
  ; The uninstaller wrote this path in quotation marks.
  StrCpy $R1 $R0 1
  ${If} $R1 == '"'
    StrCpy $R0 $R0 -1 1
  ${EndIf}
  ${If} $R0 != ""
  ${AndIf} $R0 != $INSTDIR
  ${AndIf} ${FileExists} "$R0\uninstall.exe"
    ; Otherwise the old program would keep its files open.
    nsExec::Exec 'taskkill /F /IM eclipse-desktop.exe'
    Pop $0
    !insertmacro STOP_MESSAGING_HOST
    ReadRegStr $R2 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Project Eclipse"
    ExecWait '"$R0\uninstall.exe" /S /UPDATE _?=$R0' $0
    Delete "$R0\uninstall.exe"
    RMDir "$R0"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Project Eclipse"
    Delete "$DESKTOP\Project Eclipse.lnk"
    Delete "$SMPROGRAMS\Project Eclipse.lnk"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Project Eclipse"
    ${If} $R2 != ""
      WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Eclipse" '"$INSTDIR\eclipse-desktop.exe" --hidden'
    ${EndIf}
  ${EndIf}
!macroend

; Which file this installation came from, for `cleanup.rs`. Eclipse offers to delete it, and only if
; its size and time are still the same. The uninstaller deletes this key.
!macro REMEMBER_SETUP_FILE
  ClearErrors
  FileOpen $R0 "$EXEPATH" r
  FileSeek $R0 0 END $R1
  FileClose $R0
  GetFileTime "$EXEPATH" $R2 $R3
  ${IfNot} ${Errors}
    WriteRegStr HKCU "${UNINSTKEY}" "SetupFile" "$EXEPATH"
    WriteRegDWORD HKCU "${UNINSTKEY}" "SetupFileSize" $R1
    WriteRegDWORD HKCU "${UNINSTKEY}" "SetupFileTimeHigh" $R2
    WriteRegDWORD HKCU "${UNINSTKEY}" "SetupFileTimeLow" $R3
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro REPLACE_PROJECT_ECLIPSE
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
  !insertmacro REMEMBER_SETUP_FILE
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec '"$INSTDIR\eclipse-native-host.exe" --unregister'
  Pop $0
  !insertmacro STOP_MESSAGING_HOST
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Eclipse"
  ${EndIf}
  ; Only files that Eclipse created, and only if the user chose to delete the data.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    Delete "$LOCALAPPDATA\ProjectEclipse\*.json"
    Delete "$LOCALAPPDATA\ProjectEclipse\ai.log"
    Delete "$LOCALAPPDATA\ProjectEclipse\ipc.key"
    Delete "$LOCALAPPDATA\ProjectEclipse\instance.lock"
    ; The models on the list of library.rs. Another file in this folder stays.
    Delete "$LOCALAPPDATA\ProjectEclipse\models\*.json"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\*.part"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\Qwen3.5-4B-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\Qwen3.5-9B-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\Qwen3-4B-Instruct-2507-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\granite-4.1-8b-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\granite-4.1-3b-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\Qwen3.5-2B-Q4_K_M.gguf"
    Delete "$LOCALAPPDATA\ProjectEclipse\models\Qwen3.5-0.8B-Q4_K_M.gguf"
    RMDir "$LOCALAPPDATA\ProjectEclipse\models"
    RMDir "$LOCALAPPDATA\ProjectEclipse"
  ${EndIf}
!macroend
