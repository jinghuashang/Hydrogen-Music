// 前台窗口全屏检测：用于在全屏游戏/视频时临时隐藏任务栏歌词覆盖层
// 实现方式：一个常驻 PowerShell 子进程，1s 轮询 GetForegroundWindow，
// 判断前台窗口是否覆盖其所在显示器（排除本进程自己的窗口）。
const { spawn } = require('child_process')
const fs = require('fs')
const os = require('os')
const path = require('path')

const PS_SOURCE = `
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class FgWin {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern bool GetMonitorInfo(IntPtr m, ref MONITORINFO mi);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }
}
"@
$selfPid = [int]$args[0]
while ($true) {
  try {
    $h = [FgWin]::GetForegroundWindow()
    if ($h -eq [IntPtr]::Zero) { Write-Output "0"; Start-Sleep -Milliseconds 1000; continue }
    $pid2 = 0
    [void][FgWin]::GetWindowThreadProcessId($h, [ref]$pid2)
    if ($pid2 -eq $selfPid) { Write-Output "0"; Start-Sleep -Milliseconds 1000; continue }
    $r = New-Object FgWin+RECT
    [void][FgWin]::GetWindowRect($h, [ref]$r)
    $mon = [FgWin]::MonitorFromWindow($h, 2)
    $mi = New-Object FgWin+MONITORINFO
    $mi.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf($mi)
    [void][FgWin]::GetMonitorInfo($mon, [ref]$mi)
    $w = $r.Right - $r.Left
    $h2 = $r.Bottom - $r.Top
    $mw = $mi.rcMonitor.Right - $mi.rcMonitor.Left
    $mh = $mi.rcMonitor.Bottom - $mi.rcMonitor.Top
    $full = ($r.Left -le $mi.rcMonitor.Left -and $r.Top -le $mi.rcMonitor.Top -and $w -ge ($mw - 2) -and $h2 -ge ($mh - 2))
    if ($full) { Write-Output "1" } else { Write-Output "0" }
  } catch { Write-Output "0" }
  Start-Sleep -Milliseconds 1000
}
`

/**
 * 监听「前台窗口是否全屏」。
 * @param {(fullscreen:boolean)=>void} onchange 仅在状态切换时回调
 * @returns {() => void} 停止监听
 */
function watchFullscreenOtherApp(onchange) {
  if (process.platform !== 'win32') return () => {}

  const scriptPath = path.join(os.tmpdir(), 'hydrogen-fg-fullscreen.ps1')
  try {
    fs.writeFileSync(scriptPath, PS_SOURCE, 'utf8')
  } catch (_) {
    return () => {}
  }

  let child = null
  let last = false
  let stopped = false

  try {
    child = spawn('powershell.exe',
      ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath, String(process.pid)],
      { windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] })
  } catch (_) {
    return () => {}
  }

  let buffer = ''
  child.stdout.on('data', (chunk) => {
    buffer += chunk.toString()
    let index = buffer.indexOf('\n')
    while (index >= 0) {
      const line = buffer.slice(0, index).trim()
      buffer = buffer.slice(index + 1)
      if (line === '1' || line === '0') {
        const full = line === '1'
        if (full !== last) {
          last = full
          onchange(full)
        }
      }
      index = buffer.indexOf('\n')
    }
  })

  child.on('exit', () => { child = null })

  return () => {
    stopped = true
    try { if (child) child.kill() } catch (_) {}
    try { fs.unlinkSync(scriptPath) } catch (_) {}
    child = null
    return stopped
  }
}

module.exports = { watchFullscreenOtherApp }
