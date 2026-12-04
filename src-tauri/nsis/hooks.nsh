!macro NSIS_HOOK_POSTUNINSTALL
  IfSilent _wslforward_postun_done
  ${If} $UpdateMode != 1
    nsExec::ExecToStack "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command $\"if (Get-NetFirewallRule -Name 'WSLForward-*' -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }$\""
    Pop $0
    Pop $1
    ${If} $0 == "0"
      ${If} $LANGUAGE == 2052
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "检测到由 WSLForward 创建的 Windows 防火墙规则（WSLForward-*）。$\r$\n$\r$\n是否一并删除这些防火墙规则？$\r$\n（选“否”将保留现有防火墙及端口转发规则）" /SD IDNO IDNO _wslforward_postun_done
      ${Else}
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Detected Windows Firewall rules created by WSLForward (WSLForward-*).$\r$\n$\r$\nDo you want to remove these firewall rules as well?$\r$\n(Select No to keep your existing firewall and port forwarding rules.)" /SD IDNO IDNO _wslforward_postun_done
      ${EndIf}
      nsExec::Exec "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command $\"Get-NetFirewallRule -Name 'WSLForward-*' -ErrorAction SilentlyContinue | Remove-NetFirewallRule$\""
      Pop $0
    ${EndIf}
  ${EndIf}
  _wslforward_postun_done:
!macroend
