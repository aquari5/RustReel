# Run the shipping GUI against the isolated Windows Actions desktop. The
# selection is made through its own client controls, never a personal desktop.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne "true") { throw "Use the disposable Windows runner" }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class RR {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, int msg, IntPtr wp, StringBuilder text);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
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
$process = Start-Process -FilePath 'dist\Windows\RustReel.exe' -PassThru
try {
    Wait-RustReel { [RR]::FindWindow('RustReel','RustReel') -ne [IntPtr]::Zero } 'main window'
    $h = [RR]::FindWindow('RustReel','RustReel')
    Wait-RustReel { [RR]::Text($h,9) -match 'Off' } 'system audio off'
    if ([RR]::Text($h,10) -notmatch 'Off') { throw 'Microphone enabled by default' }
    [RR]::Click($h,11)
    Wait-RustReel { [RR]::Text($h,11) -match 'Off' } 'cursor toggle'
    [RR]::Click($h,6)
    Wait-RustReel { [RR]::Text($h,8) -match 'Select' } 'region mode'
    [RR]::Click($h,8)
    Wait-RustReel { [RR]::FindWindow('RustReel.Region','Select a region') -ne [IntPtr]::Zero } 'region overlay'
    Start-Sleep -Milliseconds 200
    [RR]::Drag([RR]::FindWindow('RustReel.Region','Select a region'))
    Wait-RustReel { [RR]::Text($h,22) -match '640.*360' } 'region geometry'
    [RR]::Click($h,1)
    Wait-RustReel { [RR]::Text($h,1) -eq 'Stop' } 'recording'
    Start-Sleep -Milliseconds 2200
    [RR]::Click($h,1)
    Wait-RustReel { [RR]::Text($h,1) -eq 'Record' } 'finalization'
    if (![RR]::IsWindowEnabled([RR]::GetDlgItem($h,16))) { throw 'No clip to copy' }
    $clip = @(Get-ChildItem 'dist\Windows\Recordings' -File -Filter '*.mp4' -Recurse)
    if ($clip.Count -ne 1 -or $clip[0].Name -match 'partial') { throw 'No finalized clip' }
    [RR]::Click($h,16)
    Wait-RustReel { [RR]::Text($h,22) -match 'File copied' } 'manual copy'
    $files = [System.Windows.Forms.Clipboard]::GetFileDropList()
    if ($files.Count -ne 1 -or $files[0] -ne $clip[0].FullName) { throw 'File clipboard mismatch' }
    $prefs = Get-Content -Raw 'dist\Windows\RustReel.json' | ConvertFrom-Json
    if ($prefs.cursor -ne 0 -or $null -ne $prefs.mic) { throw 'Preferences mismatch' }
    "GUI region=640x360 file_bytes=$($clip[0].Length) clipboard=ok preferences=ok"
    [void][RR]::PostMessage($h,273,[IntPtr]21,[IntPtr]::Zero)
    if (!$process.WaitForExit(6000)) { throw 'Quit timed out' }
} finally {
    if (!$process.HasExited) { $process.Kill() }
}
