# Drives the real exe on Windows: one process, windows opening and closing,
# the tray keeping it alive. Run from the repository root after a release build.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
  delegate bool Proc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Proc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int size);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  // The process's windows a user can actually see.
  public static List<KeyValuePair<IntPtr,string>> Shown(uint pid) {
    var found = new List<KeyValuePair<IntPtr,string>>();
    EnumWindows((h, l) => {
      uint owner; GetWindowThreadProcessId(h, out owner);
      int cloaked; DwmGetWindowAttribute(h, 14, out cloaked, 4);
      var title = new StringBuilder(256); GetWindowText(h, title, 256);
      if (owner == pid && IsWindowVisible(h) && cloaked == 0 && title.Length > 0)
        found.Add(new KeyValuePair<IntPtr,string>(h, title.ToString()));
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@

$exe = Join-Path $PWD 'smoke\fuckwindowsexplorer.exe'
$shots = Join-Path $PWD 'smoke\shots'
New-Item -ItemType Directory -Force $shots, smoke\Alpha, smoke\Beta | Out-Null
Set-Content smoke\Beta\hello.txt 'hi'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$settings = Join-Path $env:APPDATA 'fuckwindowsexplorer\settings.json'
New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null

function Procs { @(Get-Process fuckwindowsexplorer -ErrorAction SilentlyContinue) }
function Titles {
  $p = @(Procs)
  if ($p.Count) { [Win]::Shown($p[0].Id) | ForEach-Object { $_.Value } }
}
function Explorers { @(Titles) | Where-Object { $_ -like '*File Explorer' } }
function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $img = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($img)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $img.Save((Join-Path $shots "$name.png")); $g.Dispose(); $img.Dispose()
}
function Expect($what, [scriptblock]$test) {
  foreach ($i in 1..80) { if (& $test) { Write-Host "ok   $what"; return }; Start-Sleep -Milliseconds 500 }
  Shot 'failure'
  Write-Host "processes: $(@(Procs).Count); windows: $(@(Titles) -join ' | ')"
  throw "FAILED: $what"
}
function CloseAll {
  [Win]::Shown(@(Procs)[0].Id) | Where-Object { $_.Value -like '*File Explorer' } |
    ForEach-Object { [void][Win]::PostMessage($_.Key, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
}
function Open($dir) { Start-Process $exe "`"$((Resolve-Path $dir).Path)`"" }

try {
  # --- with the tray switched on
  Set-Content $settings '{"keepInTray":true}'
  Start-Process $exe '--search'
  Expect 'background start: one process' { @(Procs).Count -eq 1 }
  Start-Sleep 8
  Expect 'and nothing on screen' { @(Titles).Count -eq 0 }
  Open smoke\Alpha
  Expect 'a second start opens a window in the same process' { @(Explorers) -contains 'Alpha - File Explorer' -and @(Procs).Count -eq 1 }
  Open smoke\Beta
  Expect 'two windows, one process' { @(Explorers).Count -eq 2 -and @(Procs).Count -eq 1 }
  Start-Sleep 3; Shot 'two-windows'
  CloseAll
  Expect 'closing every window keeps the tray process' { @(Explorers).Count -eq 0 -and @(Procs).Count -eq 1 }
  Start-Sleep 5
  Open smoke\Alpha
  Expect 'a window opens again from the tray' { @(Explorers) -contains 'Alpha - File Explorer' -and @(Procs).Count -eq 1 }
  CloseAll
  Expect 'closed again' { @(Explorers).Count -eq 0 }
  Start-Sleep 2
  [Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Win]::keybd_event(0x20, 0, 0, [UIntPtr]::Zero)
  [Win]::keybd_event(0x20, 0, 2, [UIntPtr]::Zero); [Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
  Expect 'Alt+Space shows the search' { @(Titles) -contains 'fuckwindowsexplorer search' }
  Start-Sleep 2; Shot 'search'
  Procs | Stop-Process -Force
  Expect 'stopped' { @(Procs).Count -eq 0 }

  if (Get-ItemProperty $run -Name 'fuckwindowsexplorer search' -ErrorAction SilentlyContinue) {
    throw 'FAILED: the app registered its own autostart'
  }
  Write-Host 'ok   no autostart written'

  # --- with the tray switched off
  Set-Content $settings '{"keepInTray":false}'
  Open smoke\Alpha
  Expect 'plain start opens one window' { @(Explorers).Count -eq 1 }
  Start-Sleep 3; Shot 'one-window'
  CloseAll
  Expect 'closing it ends the process' { @(Procs).Count -eq 0 }

  # --- Replace File Explorer: opening a folder through Windows lands here
  $folder = 'HKCU:\Software\Classes\Folder\shell\open\command'
  Start-Process $exe '--set-default' -Wait
  if (-not (Test-Path $folder)) { throw 'FAILED: --set-default wrote nothing' }
  Start-Process (Resolve-Path smoke\Beta).Path
  Expect 'a folder opened by Windows shows in our window' { @(Explorers) -contains 'Beta - File Explorer' }
  CloseAll
  Expect 'closed' { @(Procs).Count -eq 0 }
  Start-Process $exe '--unset-default' -Wait
  if (Test-Path $folder) { throw 'FAILED: --unset-default left the folder verb' }
  Write-Host 'ok   switched off again'
} finally {
  if (Test-Path $exe) { Start-Process $exe '--unset-default' -Wait }
  Procs | Stop-Process -Force
  Remove-Item $settings -ErrorAction SilentlyContinue
}
