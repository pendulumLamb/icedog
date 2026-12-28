; MUI calls this function only when Run is checked. The per-user installer
; already has the correct user context. Keep elevated install modes on Tauri's
; RunAsUser path. Neither the checkbox nor this callback runs in silent mode.
!macro NSIS_HOOK_PREFINISHPAGE
  !if "${INSTALLMODE}" == "currentUser"
    !define /redef MUI_FINISHPAGE_RUN_FUNCTION IcydogRunAfterInstall
    Function IcydogRunAfterInstall
      SetOutPath "$INSTDIR"
      ClearErrors
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
      IfErrors 0 icydog_launch_done
      ${If} $LANGUAGE = 2052
        MessageBox MB_OK|MB_ICONEXCLAMATION "icydog 已安装，但无法启动。请从开始菜单打开，或检查以下程序是否可用。$\r$\n$INSTDIR\${MAINBINARYNAME}.exe"
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "icydog was installed but could not start. Open it from Start or check the application file below.$\r$\n$INSTDIR\${MAINBINARYNAME}.exe"
      ${EndIf}
      icydog_launch_done:
    FunctionEnd
  !endif
!macroend

; Tauri 2.13 invokes the old uninstaller in place (_?=) for maintenance,
; including a same-version reinstall without /UPDATE. NSIS strips _?= from
; the arguments. Standalone uninstallers run from an NSIS temporary folder.
!macro NSIS_HOOK_PREUNINSTALL
  StrCmp $UpdateMode "1" icydog_uninstall_done
  StrCmp $EXEDIR $INSTDIR icydog_uninstall_done
  StrCmp $EXEFILE "uninstall.exe" icydog_uninstall_done

  ; /S and /P by themselves are real standalone uninstalls without prompts.
  IfSilent icydog_uninstall_cleanup
  StrCmp $PassiveMode "1" icydog_uninstall_cleanup
  ${If} $LANGUAGE = ${LANG_SIMPCHINESE}
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "卸载前请退出所有 Agent。$\r$\n$\r$\nicydog 会还原可核实来源的原有配置，并移除分发项。旧版接管记录不全时，部分配置可能无法还原。本版本通过 icydog 切换过的原生插件会恢复原启停状态，不会删除插件。清理成功后，当前包、配置、项目记录和绑定都会清空。包快照、配置和已有备份会存入配置中心的备份目录，不再自动加载。$\r$\n$\r$\n分发的 Skill 和 MCP 将失效，仍需使用请在各客户端自行配置。再次使用 icydog 需手动注册 MCP 并重新配置。继续卸载吗？" IDYES icydog_uninstall_cleanup
  ${Else}
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "Quit all agents before continuing.$\r$\n$\r$\nicydog will restore original settings it can verify and remove distributed items. Older versions may lack records for a full restore. Native plugins toggled through this version of icydog will return to their original on/off state without being removed. Successful cleanup clears active packages, configs, project records and bindings. Package snapshots, configs and existing backups are archived in the configuration directory and will no longer load automatically.$\r$\n$\r$\nDistributed skills and MCP servers will stop working. To keep using them, configure them in each client. To use icydog again, register MCP manually and set up your configs again. Continue?" IDYES icydog_uninstall_cleanup
  ${EndIf}
  SetErrorLevel 1
  Abort

  icydog_uninstall_cleanup:
    ; The template checks running processes *after* this hook. Check first,
    ; too, so the app and its MCP workers cannot write during restoration.
    !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --prepare-uninstall' $0
    IfErrors icydog_uninstall_failed
    StrCmp $0 "0" icydog_uninstall_done

  icydog_uninstall_failed:
    IfSilent icydog_uninstall_abort
    StrCmp $PassiveMode "1" icydog_uninstall_abort
    ${If} $LANGUAGE = ${LANG_SIMPCHINESE}
      MessageBox MB_OK|MB_ICONSTOP "卸载前清理未完成，已保留 icydog。请退出相关 Agent，检查配置文件是否可写，再重试卸载。可在 icydog 设置中重新执行卸载前清理并查看错误。"
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "Cleanup did not finish. icydog is still installed. Quit agents, check write access to their configurations, and retry. Run uninstall cleanup in icydog Settings to see the error."
    ${EndIf}
  icydog_uninstall_abort:
    SetErrorLevel 2
    Abort
  icydog_uninstall_done:
!macroend
