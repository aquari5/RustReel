# Report capabilities of the disposable test machine. Never capture the desktop here.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
"Interactive = $([Environment]::UserInteractive), primary surface = $($bounds.Width)x$($bounds.Height)"
Get-Service Audiosrv,AudioEndpointBuilder -ErrorAction SilentlyContinue | Select-Object Name,Status
Get-CimInstance Win32_VideoController | Select-Object Name,CurrentHorizontalResolution,CurrentVerticalResolution
Get-CimInstance Win32_SoundDevice | Select-Object Name,Status
foreach ($file in 'mf.dll','mfplat.dll','mfreadwrite.dll','msmpeg2venc.dll','mfAACEnc.dll','windows.media.dll','d3d11.dll') {
    "$file = $(Test-Path (Join-Path $env:SystemRoot "System32\$file"))"
}
try {
    "Graphics capture = $([Windows.Graphics.Capture.GraphicsCaptureSession, Windows.Graphics.Capture, ContentType = WindowsRuntime]::IsSupported())"
} catch {
    "Graphics capture unavailable ($($_.Exception.Message))"
}
Get-Command ffmpeg,ffprobe -ErrorAction SilentlyContinue | Select-Object Name,Version
exit 0
