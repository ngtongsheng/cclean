# Opens the yes window for a made-up plan in a temporary home, saves a picture of only that window and closes it. Nobody
# types in it. Fails when a caller that reads the output of cclean has to wait for the window. Rust does not do this here:
# it would need unsafe code.
param(
    [Parameter(Mandatory)] [string] $Picture
)
$ErrorActionPreference = 'Stop'

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class Desktop {
    delegate bool Each(IntPtr window, IntPtr more);
    public struct Box { public int Left, Top, Right, Bottom; }

    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr more);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr target, int flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();

    // By title, because the Windows Terminal owns the windows of its consoles.
    public static IntPtr Find(string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, more) => {
            var text = new StringBuilder(1024);
            GetWindowText(window, text, text.Capacity);
            bool fits = IsWindowVisible(window) && text.ToString().IndexOf(title, StringComparison.OrdinalIgnoreCase) >= 0;
            if (fits) found = window;
            return !fits;
        }, IntPtr.Zero);
        return found;
    }
}
'@
Add-Type -AssemblyName System.Drawing

function Get-Asking {
    Get-CimInstance Win32_Process -Filter "Name = 'cclean.exe'" | Where-Object { $_.ExecutablePath -eq $program }
}

# A relative path means the folder of the caller, which .NET does not know.
$Picture = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Picture)
$repo = Split-Path -Parent $PSScriptRoot
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
# Cargo writes to stderr also when all is well.
$ErrorActionPreference = 'Continue'
& $cargo build --quiet --locked --manifest-path "$repo\Cargo.toml" --bin cclean --example look_window
$ErrorActionPreference = 'Stop'
if ($LASTEXITCODE) { throw 'The build failed.' }

$temp = (Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName
# Short names, so that the whole question fits in the window.
$testHome = Join-Path $temp "cclean-$PID"
# A copy of its own tells this window and this process from any other.
$program = Join-Path $testHome 'cclean.exe'
$folders = @{
    CCLEAN_HOME = $testHome
    USERPROFILE = "$testHome\me"
    LOCALAPPDATA = "$testHome\me\AppData\Local"
    APPDATA = "$testHome\me\AppData\Roaming"
}
try {
    $folders.Values | ForEach-Object { [void](New-Item -ItemType Directory -Force $_) }
    Copy-Item "$repo\target\debug\cclean.exe" $program
    # The virus scanner looks at a new program before its first start. An installed cclean is not new.
    [void](& $program --version)

    $start = New-Object System.Diagnostics.ProcessStartInfo "$repo\target\debug\examples\look_window.exe", "`"$program`""
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $folders.GetEnumerator() | ForEach-Object { $start.EnvironmentVariables[$_.Key] = $_.Value }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $caller = [Diagnostics.Process]::Start($start)
    $reading = $caller.StandardOutput.ReadToEndAsync()
    $ended = $reading.Wait(5000)
    $seconds = $clock.Elapsed.TotalSeconds
    if (-not $ended) { throw 'The output of the caller did not end within 5 s, so an agent would wait for the window.' }
    $caller.WaitForExit()
    if ($caller.ExitCode -or $reading.Result.Trim() -ne 'opened') { throw "No window was opened. $($reading.Result)" }
    if (@(Get-Asking).Count -ne 1) { throw 'The window did not stay open.' }
    Write-Output ('The caller was done after {0:N1} s, and the window is still open.' -f $seconds)

    [void][Desktop]::SetProcessDPIAware()
    # Nothing tells when the text is drawn.
    Start-Sleep -Seconds 2
    $window = [Desktop]::Find($program)
    if ($window -eq [IntPtr]::Zero) { throw 'The window is not on the screen.' }
    $box = New-Object Desktop+Box
    [void][Desktop]::GetWindowRect($window, [ref]$box)
    $image = New-Object System.Drawing.Bitmap ($box.Right - $box.Left), ($box.Bottom - $box.Top)
    $canvas = [System.Drawing.Graphics]::FromImage($image)
    $target = $canvas.GetHdc()
    # 2: also what the graphics card draws, as in the Windows Terminal.
    $drawn = [Desktop]::PrintWindow($window, $target, 2)
    $canvas.ReleaseHdc($target)
    if (-not $drawn) { throw 'Windows gave no picture of the window.' }
    $image.Save($Picture, [System.Drawing.Imaging.ImageFormat]::Png)
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
} finally {
    Get-Asking | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    # Its files are held for a moment after its end.
    for ($try = 0; (Test-Path -LiteralPath $testHome) -and $try -lt 20; $try++) {
        Start-Sleep -Milliseconds 250
        Remove-Item -LiteralPath $testHome -Recurse -Force -ErrorAction SilentlyContinue
    }
}
