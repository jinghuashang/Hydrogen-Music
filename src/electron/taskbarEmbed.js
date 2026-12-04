// 把任务栏歌词窗口挂到 Windows 任务栏（Shell_TrayWnd）内部，
// 参考 TrafficMonitor 的做法：用 Win32 SetParent 让覆盖层成为任务栏的子窗口，
// 这样它会随任务栏一起显示/隐藏、随任务栏层级走，而不是"压在任务栏上"。
//
// 说明：Electron 没有原生接口，这里通过临时编译一段 C#（PowerShell Add-Type）调用 user32。
// 失败时安全降级为普通覆盖层（调用方根据返回值决定是否继续用置顶策略）。
const { spawn } = require('child_process')
const fs = require('fs')
const os = require('os')
const path = require('path')

const PS_SOURCE = `
param([long]$childHwnd, [int]$offsetLeft, [int]$offsetTop, [double]$widthRatio = 0.6)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class TbEmbed {
  [DllImport("user32.dll", SetLastError=true)] public static extern IntPtr FindWindow(string cls, string win);
  [DllImport("user32.dll", SetLastError=true)] public static extern IntPtr SetParent(IntPtr child, IntPtr parent);
  [DllImport("user32.dll", SetLastError=true)] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
try {
  $tray = [TbEmbed]::FindWindow("Shell_TrayWnd", $null)
  if ($tray -eq [IntPtr]::Zero) { Write-Output "no-taskbar"; exit 0 }
  $r = New-Object TbEmbed+RECT
  [void][TbEmbed]::GetClientRect($tray, [ref]$r)
  $w = $r.Right - $r.Left
  $h = $r.Bottom - $r.Top
  $prev = [TbEmbed]::SetParent([IntPtr]$childHwnd, $tray)
  if ([IntPtr]::Zero -eq $prev -and [System.Runtime.InteropServices.Marshal]::GetLastWin32Error() -ne 0) {
    Write-Output ("setparent-failed:" + [System.Runtime.InteropServices.Marshal]::GetLastWin32Error())
    exit 0
  }
  $cw = [int]([Math]::Round($w * $widthRatio))
  $x = $offsetLeft + [int](($w - $cw) / 2)
  [void][TbEmbed]::MoveWindow([IntPtr]$childHwnd, $x, $offsetTop, $cw, $h, $true)
  Write-Output ("ok:" + $cw + "x" + $h)
} catch {
  Write-Output ("error:" + $_.Exception.Message)
}
`

/**
 * 尝试把窗口挂进任务栏。
 * @param {Buffer|number} handle Electron getNativeWindowHandle() 的返回值
 * @returns {Promise<{ok:boolean, info:string}>}
 */
function embedIntoTaskbar(handle, { offsetLeft = 0, offsetTop = 0, widthRatio = 0.6 } = {}) {
  return new Promise((resolve) => {
    if (process.platform !== 'win32') return resolve({ ok: false, info: 'not-windows' })

    let hwnd = 0
    try {
      if (typeof handle === 'number') hwnd = handle
      else if (Buffer.isBuffer(handle)) {
        // 64 位下 buffer 内是小端 int64；这里只取低 32 位足够（HWND 实际值很小）
        hwnd = handle.length >= 8 ? Number(handle.readBigInt64LE(0)) : handle.readInt32LE(0)
      }
    } catch (_) {
      return resolve({ ok: false, info: 'bad-handle' })
    }
    if (!hwnd) return resolve({ ok: false, info: 'empty-handle' })

    const scriptPath = path.join(os.tmpdir(), 'hydrogen-embed-taskbar.ps1')
    try {
      fs.writeFileSync(scriptPath, PS_SOURCE, 'utf8')
    } catch (_) {
      return resolve({ ok: false, info: 'write-failed' })
    }

    let out = ''
    let child
    try {
      child = spawn('powershell.exe', [
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', scriptPath,
        String(hwnd), String(offsetLeft), String(offsetTop), String(widthRatio),
      ], { windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'] })
    } catch (e) {
      return resolve({ ok: false, info: 'spawn-failed' })
    }

    child.stdout.on('data', (chunk) => { out += chunk.toString() })
    child.on('error', () => resolve({ ok: false, info: 'spawn-error' }))
    child.on('exit', () => {
      const line = out.trim().split('\n').pop() || ''
      resolve({ ok: line.startsWith('ok:'), info: line })
    })
  })
}

module.exports = { embedIntoTaskbar }
