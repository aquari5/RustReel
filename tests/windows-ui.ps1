# Run the shipping GUI against the isolated Windows Actions desktop. The
# selection is made through its own client controls, never a personal desktop.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne "true") { throw "Use the disposable Windows runner" }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Text;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
public static class RR {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, int msg, IntPtr wp, StringBuilder text);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int l, t, r, b; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint options);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    public static int Render(IntPtr h, string path) {
        Rect r;
        if(!GetClientRect(h, out r) || r.r <= 0 || r.b <= 0)
            throw new Exception("Invalid control panel bounds");
        using(var image = new Bitmap(r.r,r.b,PixelFormat.Format24bppRgb)) {
            using(var g = Graphics.FromImage(image)) {
                var dc = g.GetHdc();
                try {
                    if(!PrintWindow(h, dc, 1)) throw new Exception("Window render failed");
                } finally { g.ReleaseHdc(dc); }
            }
            image.Save(path,ImageFormat.Png);
        }
        Console.WriteLine("Layout {0} {1} {2}",Path.GetFileName(path),r.r,r.b);
        return (int)Math.Round(r.b * 96.0 / GetDpiForWindow(h));
    }
    public static string Text(IntPtr parent, int id) {
        var s = new StringBuilder(512);
        SendMessage(GetDlgItem(parent,id), 13, (IntPtr)512, s);
        return s.ToString();
    }
    public static void Click(IntPtr parent, int id) {
        if(!PostMessage(GetDlgItem(parent,id), 245, IntPtr.Zero, IntPtr.Zero))
            throw new Exception("Missing button " + id);
    }
    public static void Drag(IntPtr hwnd) {
        PostMessage(hwnd, 513, (IntPtr)1, (IntPtr)((80<<16)+100));
        PostMessage(hwnd, 512, (IntPtr)1, (IntPtr)((440<<16)+740));
        PostMessage(hwnd, 514, (IntPtr)0, (IntPtr)((440<<16)+740));
    }
}
'@
function Wait-RustReel([scriptblock]$Predicate, [string]$Label) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(& $Predicate)) {
        if ($process.HasExited) { throw "Client exited during $Label ($($process.ExitCode))" }
        if ($clock.Elapsed.TotalSeconds -gt 20) { throw "Timeout at $Label. $([RR]::Text($h,22))" }
        Start-Sleep -Milliseconds 70
    }
}
$renders = New-Item -ItemType Directory -Force -Path '.local\toolbar'
$process = Start-Process -FilePath 'dist\Windows\RustReel.exe' -PassThru
try {
    Wait-RustReel { [RR]::FindWindow('RustReel','RustReel') -ne [IntPtr]::Zero } 'main window'
    $h = [RR]::FindWindow('RustReel','RustReel')
    Wait-RustReel { [RR]::Text($h,9) -match 'Off' } 'system audio off'
    if ([RR]::Text($h,10) -notmatch 'Off') { throw 'Microphone enabled by default' }
    Start-Sleep -Milliseconds 300
    $height = [RR]::Render($h, (Join-Path $renders.FullName 'windows.png'))
    if ($height -ne 64) { throw "Idle toolbar height $height" }
    if ([RR]::IsWindowVisible([RR]::GetDlgItem($h,16))) { throw 'Unexpected clip tools' }
    [RR]::Click($h,9)
    [RR]::Click($h,10)
    Wait-RustReel { [RR]::Text($h,9) -match 'On' -and [RR]::Text($h,10) -match 'On' } 'audio enabled'
    [void][RR]::Render($h, (Join-Path $renders.FullName 'windows-audio.png'))
    [RR]::Click($h,9)
    [RR]::Click($h,10)
    Wait-RustReel { [RR]::Text($h,9) -match 'Off' -and [RR]::Text($h,10) -match 'Off' } 'audio disabled'
    [RR]::Click($h,3)
    Wait-RustReel { [RR]::FindWindow('#32768',$null) -ne [IntPtr]::Zero } 'options menu'
    # S is the menu mnemonic for Show cursor.
    [void][RR]::PostMessage($h,258,[IntPtr]115,[IntPtr]1)
    Wait-RustReel { Test-Path 'dist\Windows\RustReel.json' } 'cursor toggle'
    [RR]::Click($h,6)
    Wait-RustReel { [RR]::Text($h,7) -match 'Select' } 'region mode'
    [RR]::Click($h,7)
    Wait-RustReel { [RR]::FindWindow('RustReel.Region','Select a region') -ne [IntPtr]::Zero } 'region overlay'
    Start-Sleep -Milliseconds 200
    [RR]::Drag([RR]::FindWindow('RustReel.Region','Select a region'))
    Wait-RustReel { [RR]::Text($h,7) -match '640.*360' } 'region geometry'
    [RR]::Click($h,1)
    Wait-RustReel { [RR]::Text($h,1) -eq 'Stop' } 'recording'
    Start-Sleep -Milliseconds 2200
    [RR]::Click($h,1)
    Wait-RustReel { [RR]::Text($h,1) -eq 'Record' } 'finalization'
    Wait-RustReel { [RR]::IsWindowVisible([RR]::GetDlgItem($h,16)) } 'clip tools'
    Start-Sleep -Milliseconds 240
    $done = [RR]::Render($h, (Join-Path $renders.FullName 'windows-done.png'))
    if ($done -ne 122) { throw "Result toolbar height $done" }
    if (![RR]::IsWindowEnabled([RR]::GetDlgItem($h,16))) { throw 'No clip to copy' }
    $clip = @(Get-ChildItem 'dist\Windows\Recordings' -File -Filter '*.mp4' -Recurse)
    if ($clip.Count -ne 1 -or $clip[0].Name -match 'partial') { throw 'No finalized clip' }
    [RR]::Click($h,16)
    Wait-RustReel { [RR]::Text($h,22) -match 'File copied' } 'manual copy'
    $files = [System.Windows.Forms.Clipboard]::GetFileDropList()
    if ($files.Count -ne 1 -or $files[0] -ne $clip[0].FullName) { throw 'File clipboard mismatch' }
    $prefs = Get-Content -Raw 'dist\Windows\RustReel.json' | ConvertFrom-Json
    if ($prefs.cursor -ne 0 -or $null -ne $prefs.mic) { throw 'Preferences mismatch' }
    [RR]::Click($h,8)
    Wait-RustReel { ![RR]::IsWindowVisible([RR]::GetDlgItem($h,16)) } 'dismiss'
    "GUI region=640x360 file_bytes=$($clip[0].Length) clipboard=ok preferences=ok"
    [void][RR]::PostMessage($h,273,[IntPtr]21,[IntPtr]::Zero)
    if (!$process.WaitForExit(6000)) { throw 'Quit timed out' }
} finally {
    if (!$process.HasExited) { $process.Kill() }
}
