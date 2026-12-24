param(
    [Parameter(Mandatory = $true)] [string] $ExePath,
    [Parameter(Mandatory = $true)] [string] $ArtifactDirectory
)

$ErrorActionPreference = 'Stop'
$exeFullPath = [IO.Path]::GetFullPath($ExePath)
$artifactFullPath = [IO.Path]::GetFullPath($ArtifactDirectory)
if (-not (Test-Path -LiteralPath $exeFullPath -PathType Leaf)) {
    throw "Executable does not exist: $exeFullPath"
}

. (Join-Path $PSScriptRoot 'open-smoke-session.ps1')
$smokeSession = Open-SmokeSession $exeFullPath
try {
$profilePath = Join-Path $artifactFullPath 'profile'
$realProfile = [Environment]::GetFolderPath([Environment+SpecialFolder]::ApplicationData)
if ($profilePath.TrimEnd('\').Equals($realProfile.TrimEnd('\'), [StringComparison]::OrdinalIgnoreCase)) {
    throw 'The test profile must not use the real ApplicationData directory'
}
New-Item -ItemType Directory -Path $artifactFullPath -Force | Out-Null
$settingsDirectory = Join-Path $profilePath 'Trans'
$settingsPath = Join-Path $settingsDirectory 'settings.ini'
$markerPath = Join-Path $profilePath '.trans-smoke-profile'
if ((Test-Path -LiteralPath $profilePath) -and -not (Test-Path -LiteralPath $markerPath -PathType Leaf)) {
    throw "Refusing to reuse an unmarked profile: $profilePath"
}
New-Item -ItemType Directory -Path $settingsDirectory -Force | Out-Null
[IO.File]::WriteAllText($markerPath, 'Dedicated Trans Win32 smoke profile', [Text.UTF8Encoding]::new($false))
$fixture = "; Legacy Trans settings`nclose_to_tray=true`nself_transparency=0`nshow_icons=false`nprivacy_mode=false`nrestore_hotkey=None`npreset_1=0`npreset_2=25`npreset_3=50`npreset_4=75`npreset_5=100`n"
[IO.File]::WriteAllText($settingsPath, $fixture, [Text.UTF8Encoding]::new($false))

if (-not ('TransSmokeNativeV1' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class TransSmokeNativeV1 {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [StructLayout(LayoutKind.Sequential)] public struct RECT {
        public int Left, Top, Right, Bottom;
        public int Width { get { return Right - Left; } }
        public int Height { get { return Bottom - Top; } }
    }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct SIZE { public int Width, Height; }
    [StructLayout(LayoutKind.Sequential, CharSet=System.Runtime.InteropServices.CharSet.Unicode)] public struct LOGFONT {
        public int Height, Width, Escapement, Orientation, Weight;
        public byte Italic, Underline, StrikeOut, CharSet, OutPrecision, ClipPrecision, Quality, PitchAndFamily;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string FaceName;
    }
    public struct TextMeasurement { public int Width, Height, FontHeight; public string FontFace; }
    [StructLayout(LayoutKind.Sequential)] public struct MINMAXINFO {
        public POINT Reserved, MaxSize, MaxPosition, MinTrackSize, MaxTrackSize;
    }
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc callback, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint command);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string windowClass, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll", EntryPoint="GetWindowLongW")] public static extern int GetStyle(IntPtr hwnd, int index);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint key, uint type);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll", SetLastError=true)] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
    [DllImport("gdi32.dll", EntryPoint="GetObjectW", CharSet=CharSet.Unicode)] static extern int GetFontObject(IntPtr font, int size, out LOGFONT value);
    [DllImport("gdi32.dll", CharSet=CharSet.Unicode)] static extern IntPtr CreateFontIndirect(ref LOGFONT value);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr value);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr value);
    [DllImport("gdi32.dll", CharSet=CharSet.Unicode)] static extern bool GetTextExtentPoint32(IntPtr dc, string text, int count, out SIZE size);
    [DllImport("user32.dll", SetLastError=true)] public static extern bool PostMessage(IntPtr hwnd, uint message, UIntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendRaw(IntPtr hwnd, uint message, UIntPtr wp, IntPtr lp, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendTextRaw(IntPtr hwnd, uint message, UIntPtr wp, string lp, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr GetTextRaw(IntPtr hwnd, uint message, UIntPtr wp, StringBuilder lp, uint flags, uint timeout, out UIntPtr result);

    public static long Send(IntPtr hwnd, uint message, ulong wp, long lp) {
        UIntPtr result;
        if (SendRaw(hwnd, message, new UIntPtr(wp), new IntPtr(lp), 2, 2000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("SendMessageTimeout failed: message=" + message + " error=" + Marshal.GetLastWin32Error());
        return unchecked((long)result.ToUInt64());
    }
    public static void SetText(IntPtr hwnd, string value) {
        UIntPtr result;
        if (SendTextRaw(hwnd, 0x000C, UIntPtr.Zero, value, 2, 2000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("WM_SETTEXT failed: " + Marshal.GetLastWin32Error());
    }
    public static string Text(IntPtr hwnd) {
        var text = new StringBuilder(4096);
        UIntPtr result;
        if (GetTextRaw(hwnd, 0x000D, new UIntPtr(4096), text, 2, 2000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("WM_GETTEXT failed: " + Marshal.GetLastWin32Error());
        return text.ToString();
    }
    public static string ComboItemText(IntPtr hwnd, int index) {
        long length = Send(hwnd, 0x0149, (ulong)index, 0);
        if (length < 0) throw new InvalidOperationException("CB_GETLBTEXTLEN failed");
        var text = new StringBuilder((int)length + 1);
        UIntPtr result;
        if (GetTextRaw(hwnd, 0x0148, new UIntPtr((uint)index), text, 2, 2000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("CB_GETLBTEXT failed");
        return text.ToString();
    }
    public static void Key(IntPtr hwnd, uint key) {
        long keyDown = 1L | ((long)MapVirtualKey(key, 0) << 16);
        Send(hwnd, 0x0100, key, keyDown);
        Send(hwnd, 0x0101, key, keyDown | 0xC0000000L);
    }
    public static string Class(IntPtr hwnd) {
        var text = new StringBuilder(256); GetClassName(hwnd, text, text.Capacity); return text.ToString();
    }
    public static IntPtr FindDialog(int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd, IntPtr ignored) {
            uint owner; GetWindowThreadProcessId(hwnd, out owner);
            if (owner == process && IsWindowVisible(hwnd) && Class(hwnd) == "#32770") { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static IntPtr Control(IntPtr parent, int id) {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(parent, delegate(IntPtr hwnd, IntPtr ignored) {
            if (GetDlgCtrlID(hwnd) == id) { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static IntPtr FindClass(IntPtr parent, string name) {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(parent, delegate(IntPtr hwnd, IntPtr ignored) {
            if (Class(hwnd) == name) { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static string[] ChildTexts(IntPtr parent) {
        var texts = new List<string>();
        EnumChildWindows(parent, delegate(IntPtr hwnd, IntPtr ignored) { texts.Add(Text(hwnd)); return true; }, IntPtr.Zero);
        return texts.ToArray();
    }
    public static string Describe(IntPtr hwnd) {
        if (hwnd == IntPtr.Zero) return "No dialog";
        uint process; uint thread = GetWindowThreadProcessId(hwnd, out process);
        IntPtr owner = GetWindow(hwnd, 4);
        uint ownerProcess = 0;
        if (owner != IntPtr.Zero) GetWindowThreadProcessId(owner, out ownerProcess);
        return "hwnd=0x" + hwnd.ToInt64().ToString("X") + "; process=" + process + "; thread=" + thread
            + "; owner=0x" + owner.ToInt64().ToString("X") + "; ownerProcess=" + ownerProcess
            + "; valid=" + IsWindow(hwnd) + "; visible=" + IsWindowVisible(hwnd)
            + "; class=" + Class(hwnd) + "; caption=" + Text(hwnd)
            + "; children=" + String.Join(" | ", ChildTexts(hwnd));
    }
    public static RECT Bounds(IntPtr hwnd) {
        RECT rect; if (!GetWindowRect(hwnd, out rect)) throw new InvalidOperationException("GetWindowRect failed"); return rect;
    }
    public static RECT ClientBounds(IntPtr hwnd) {
        RECT rect; if (!GetClientRect(hwnd, out rect)) throw new InvalidOperationException("GetClientRect failed"); return rect;
    }
    public static MINMAXINFO Minimum(IntPtr hwnd) {
        int size = Marshal.SizeOf(typeof(MINMAXINFO));
        IntPtr memory = Marshal.AllocHGlobal(size);
        try {
            Marshal.StructureToPtr(new MINMAXINFO(), memory, false);
            Send(hwnd, 0x0024, 0, memory.ToInt64());
            return (MINMAXINFO)Marshal.PtrToStructure(memory, typeof(MINMAXINFO));
        } finally { Marshal.FreeHGlobal(memory); }
    }
    public static TextMeasurement MeasureControlText(IntPtr hwnd, string text) {
        IntPtr sourceFont = new IntPtr(Send(hwnd, 0x0031, 0, 0));
        LOGFONT data;
        if (sourceFont == IntPtr.Zero || GetFontObject(sourceFont, Marshal.SizeOf(typeof(LOGFONT)), out data) == 0)
            throw new InvalidOperationException("Could not read the control font returned by WM_GETFONT");
        IntPtr font = CreateFontIndirect(ref data);
        if (font == IntPtr.Zero) throw new InvalidOperationException("Could not clone the control font");
        IntPtr dc = GetDC(hwnd);
        if (dc == IntPtr.Zero) { DeleteObject(font); throw new InvalidOperationException("GetDC failed for font measurement"); }
        IntPtr previous = SelectObject(dc, font);
        try {
            SIZE size;
            if (previous == IntPtr.Zero || previous == new IntPtr(-1) || !GetTextExtentPoint32(dc, text, text.Length, out size))
                throw new InvalidOperationException("GetTextExtentPoint32 failed for the native control font");
            return new TextMeasurement { Width = size.Width, Height = size.Height, FontHeight = data.Height, FontFace = data.FaceName };
        } finally {
            if (previous != IntPtr.Zero && previous != new IntPtr(-1)) SelectObject(dc, previous);
            ReleaseDC(hwnd, dc); DeleteObject(font);
        }
    }
}
'@
}
$previousDpiContext = [IntPtr]::Zero
Add-Type -AssemblyName System.Drawing

$checks = [Collections.Generic.List[object]]::new()
$shots = [Collections.Generic.List[string]]::new()
$dialogDiagnostics = [Collections.Generic.List[object]]::new()
$testProcess = $null
$root = [IntPtr]::Zero
$failure = $null
$cleanupErrors = [Collections.Generic.List[string]]::new()
$backupPath = Join-Path $settingsDirectory 'settings.ini.smoke-backup'
$faultDirectoryCreated = $false

function Assert-Smoke([bool] $Condition, [string] $Name, $Details = $null) {
    $checks.Add([pscustomobject]@{ name = $Name; passed = $Condition; details = $Details })
    if (-not $Condition) { throw "GUI assertion failed: $Name" }
}

function Wait-Smoke([scriptblock] $Predicate, [string] $Name, [int] $TimeoutMs = 7000) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (& $Predicate) { return }
        Start-Sleep -Milliseconds 50
    } while ($timer.ElapsedMilliseconds -lt $TimeoutMs)
    throw "Timed out: $Name"
}

function Record-Dialog([string] $Stage, [IntPtr] $OriginalDialog) {
    $currentDialog = [TransSmokeNativeV1]::FindDialog($testProcess.Id)
    $snapshot = [pscustomobject]@{
        stage = $Stage
        expectedProcess = $testProcess.Id
        originalHandle = ('0x{0:X}' -f $OriginalDialog.ToInt64())
        originalStillValid = [TransSmokeNativeV1]::IsWindow($OriginalDialog)
        originalStillVisible = [TransSmokeNativeV1]::IsWindowVisible($OriginalDialog)
        currentHandle = ('0x{0:X}' -f $currentDialog.ToInt64())
        current = [TransSmokeNativeV1]::Describe($currentDialog)
    }
    $dialogDiagnostics.Add($snapshot)
    $path = Join-Path $artifactFullPath 'dialog-diagnostics.json'
    [IO.File]::WriteAllText($path, ($dialogDiagnostics.ToArray() | ConvertTo-Json -Depth 6), [Text.UTF8Encoding]::new($false))
}

function Get-Control([int] $Id) {
    $control = [TransSmokeNativeV1]::Control($root, $Id)
    if ($control -eq [IntPtr]::Zero) { throw "Control $Id not found" }
    return $control
}

function Get-Caption([int] $Id) { return [TransSmokeNativeV1]::Text((Get-Control $Id)) }

function Click-Control([int] $Id) {
    [void][TransSmokeNativeV1]::Send((Get-Control $Id), 0x00F5, 0, 0)
    Start-Sleep -Milliseconds 120
}

function Test-HorizontalMiniActions {
    Click-Control 133
    $verticalMin = [TransSmokeNativeV1]::Minimum($root).MinTrackSize
    Click-Control 138
    $min = [TransSmokeNativeV1]::Minimum($root).MinTrackSize
    $dpi = [TransSmokeNativeV1]::GetDpiForWindow($root)
    $minimumWidth = [int][Math]::Floor((150 * $dpi + 48) / 96)
    $rightMargin = $null
    foreach ($sample in @(
        @{width=150; ids='122'}, @{width=205; ids='138,122'},
        @{width=260; ids='133,138,122'}, @{width=370; ids='133,138,122,132'},
        @{width=150; ids='122'}, @{width=205; ids='138,122'}
    )) {
        $expectedWidth = [int][Math]::Floor(($sample.width * $dpi + 48) / 96)
        $width = $min.X + $expectedWidth - $minimumWidth
        if (-not [TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $width, $min.Y, 0x0016)) {
            throw 'Could not resize horizontal mini window'
        }
        $client = [TransSmokeNativeV1]::ClientBounds($root)
        $expectedHeight = [int][Math]::Floor((35 * $dpi + 48) / 96)
        $visible = @(133,138,122,132 | Where-Object { [TransSmokeNativeV1]::IsWindowVisible((Get-Control $_)) })
        $positions = @($visible | ForEach-Object { [TransSmokeNativeV1]::Bounds((Get-Control $_)) })
        $picker = [TransSmokeNativeV1]::Bounds((Get-Control 100))
        $list = Get-Control 134
        $listBounds = [TransSmokeNativeV1]::Bounds($list)
        $leftGap = $listBounds.Left - $picker.Right
        $rightGap = $positions[0].Left - $listBounds.Right
        $listWidth = [TransSmokeNativeV1]::ClientBounds($list).Width
        $columnsWidth = [TransSmokeNativeV1]::Send($list, 0x101D, 0, 0) + [TransSmokeNativeV1]::Send($list, 0x101D, 1, 0)
        $outer = [TransSmokeNativeV1]::Bounds($root)
        $margin = $outer.Right - $positions[-1].Right
        if ($null -eq $rightMargin) { $rightMargin = $margin }
        $ordered = $true
        for ($i = 1; $i -lt $positions.Count; $i++) {
            $ordered = $ordered -and $positions[$i-1].Right -lt $positions[$i].Left
        }
        Assert-Smoke ($client.Width -eq $expectedWidth -and $client.Height -eq $expectedHeight -and
            ($visible -join ',') -eq $sample.ids -and $ordered -and $margin -eq $rightMargin -and
            $margin -ge 0 -and $margin -le (8 * $dpi / 96) -and
            $leftGap -eq [int][Math]::Floor((4 * $dpi + 48) / 96) -and $rightGap -eq $leftGap -and
            $columnsWidth -eq ($listWidth - 1)) "horizontal_mini_at_$($sample.width)_dip" @{
            dpi=$dpi; clientWidth=$client.Width; clientHeight=$client.Height; visible=$visible; rightMargin=$margin; bounds=$positions
            leftListGap=$leftGap; rightListGap=$rightGap; listClientWidth=$listWidth; columnsWidth=$columnsWidth
        }
    }
    Click-Control 138
    $restored = [TransSmokeNativeV1]::Minimum($root).MinTrackSize
    Assert-Smoke ($verticalMin.X -eq $restored.X -and $verticalMin.Y -eq $restored.Y -and $restored.X -lt $min.X -and $restored.Y -gt $min.Y) 'vertical_mini_restored_after_switch'
    $before = [TransSmokeNativeV1]::Bounds($root)
    if (-not [TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $restored.X, $restored.Y, 0x0016)) {
        throw 'Could not resize vertical mini window'
    }
    $client = [TransSmokeNativeV1]::ClientBounds($root)
    $dpi = [TransSmokeNativeV1]::GetDpiForWindow($root)
    Assert-Smoke ($client.Width -eq [int][Math]::Floor((35 * $dpi + 48) / 96) -and
        $client.Height -eq [int][Math]::Floor((150 * $dpi + 48) / 96)) 'vertical_mini_minimum_client_size'
    if (-not [TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $before.Width, $before.Height, 0x0016)) {
        throw 'Could not restore vertical mini window size'
    }
    Click-Control 133
}

function Select-Language([int] $Index, [switch] $Async) {
    if ($Index -notin @(0, 1)) { throw "Unknown language index: $Index" }
    $combo = Get-Control 153
    $selected = [TransSmokeNativeV1]::Send($combo, 0x014E, [uint64]$Index, 0)
    if ($selected -ne $Index) { throw 'CB_SETCURSEL failed for the language dropdown' }
    $parent = [TransSmokeNativeV1]::GetParent($combo)
    $notification = ([uint32]9 -shl 16) -bor [uint32]153
    if ($Async) {
        if (-not [TransSmokeNativeV1]::PostMessage($parent, 0x0111, [UIntPtr]::new($notification), $combo)) {
            throw 'Could not post the language selection notification'
        }
    } else {
        [void][TransSmokeNativeV1]::Send($parent, 0x0111, $notification, $combo.ToInt64())
        $caption = if ($Index -eq 0) { '设置' } else { 'Settings' }
        Wait-Smoke { (Get-Caption 140) -eq $caption } 'language selection applied'
    }
}

function Assert-EmptyHotkey([bool] $Enabled, [string] $Name) {
    $hotkey = Get-Control 148
    $text = [TransSmokeNativeV1]::Text($hotkey)
    $length = [TransSmokeNativeV1]::Send($hotkey, 0x000E, 0, 0)
    $value = [TransSmokeNativeV1]::Send($hotkey, 0x0402, 0, 0)
    $controlEnabled = [TransSmokeNativeV1]::IsWindowEnabled($hotkey)
    Assert-Smoke ($text -eq '' -and $length -eq 0 -and $value -eq 0 -and $controlEnabled -eq $Enabled) $Name @{ text = $text; length = $length; hotkeyValue = $value; enabled = $controlEnabled }
}

function Assert-PathButton([string] $Caption, [string] $Name) {
    # 仅检查按钮状态和位置，避免点击后覆盖用户剪贴板
    $button = Get-Control 159
    $bounds = [TransSmokeNativeV1]::Bounds($button)
    $checkbox = [TransSmokeNativeV1]::Bounds((Get-Control 158))
    $rightEdge = [TransSmokeNativeV1]::Bounds((Get-Control 143)).Right
    $gap = $bounds.Left - $checkbox.Right
    $dpi = [TransSmokeNativeV1]::GetDpiForWindow($button)
    Assert-Smoke ((Get-Caption 159) -eq $Caption -and
        [TransSmokeNativeV1]::IsWindowVisible($button) -and [TransSmokeNativeV1]::IsWindowEnabled($button) -and
        ([TransSmokeNativeV1]::GetStyle($button, -16) -band 0x00010000) -ne 0 -and
        $bounds.Top -eq $checkbox.Top -and $bounds.Bottom -eq $checkbox.Bottom -and
        $gap -gt 0 -and $gap -le (4 * $dpi / 96) -and $bounds.Right -le $rightEdge) $Name @{
        button = $bounds; checkbox = $checkbox; gap = $gap; rightEdge = $rightEdge; dpi = $dpi
    }
    return $bounds
}

function Save-Screenshot([string] $Name) {
    $path = Join-Path $artifactFullPath ($Name + '.png')
    $bounds = [TransSmokeNativeV1]::Bounds($root)
    $bitmap = [Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $hdc = $graphics.GetHdc()
    try {
        if (-not [TransSmokeNativeV1]::PrintWindow($root, $hdc, 0)) { throw 'PrintWindow failed' }
    } finally { $graphics.ReleaseHdc($hdc) }
    try { $bitmap.Save($path, [Drawing.Imaging.ImageFormat]::Png) }
    finally { $graphics.Dispose(); $bitmap.Dispose() }
    $shots.Add($path)
}

function Start-TestApplication {
    $script:root = [IntPtr]::Zero
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exeFullPath
    $start.Arguments = '--smoke-test'
    $start.WorkingDirectory = [IO.Path]::GetDirectoryName($exeFullPath)
    $start.UseShellExecute = $false
    $start.EnvironmentVariables['APPDATA'] = $profilePath
    $script:testProcess = [Diagnostics.Process]::Start($start)
    Wait-Smoke {
        if ($testProcess.HasExited) { throw "Trans exited before creating its window (exit code $($testProcess.ExitCode))" }
        $script:root = [TransSmokeWindowV1]::Find($testProcess.Id, $true)
        $root -ne [IntPtr]::Zero
    } 'Trans main window'
    Assert-Smoke (-not $testProcess.HasExited) 'isolated_application_started' @{ processId = $testProcess.Id; profile = $profilePath }
    if ([TransSmokeNativeV1]::FindWindow('Shell_TrayWnd', $null) -eq [IntPtr]::Zero) {
        # 独立桌面没有系统托盘，先确认并关闭预期提示，避免误认成后续保存失败的弹窗
        Wait-Smoke { [TransSmokeNativeV1]::FindDialog($testProcess.Id) -ne [IntPtr]::Zero } 'missing system tray notice'
        $notice = [TransSmokeNativeV1]::FindDialog($testProcess.Id)
        $text = [string]::Join("`n", [TransSmokeNativeV1]::ChildTexts($notice))
        Assert-Smoke (($text -match '无法添加托盘图标|Cannot add the tray icon') -and [TransSmokeNativeV1]::GetParent($notice) -eq $root) 'missing_system_tray_keeps_root_visible' $text
        [void][TransSmokeNativeV1]::PostMessage($notice, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)
        Wait-Smoke { [TransSmokeNativeV1]::FindDialog($testProcess.Id) -eq [IntPtr]::Zero } 'dismiss missing system tray notice'
    }
}

function Stop-TestApplication {
    Stop-SmokeProcess $testProcess {
        $dialog = [TransSmokeNativeV1]::FindDialog($testProcess.Id)
        if ($dialog -ne [IntPtr]::Zero) {
            [void][TransSmokeNativeV1]::PostMessage($dialog, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)
            Start-Sleep -Milliseconds 150
        }
        $root = [TransSmokeWindowV1]::Find($testProcess.Id, $false)
        if ($root -ne [IntPtr]::Zero) {
            $exit = [TransSmokeNativeV1]::Control($root, 146)
            if ($exit -ne [IntPtr]::Zero) {
                [void][TransSmokeNativeV1]::PostMessage($exit, 0x00F5, [UIntPtr]::Zero, [IntPtr]::Zero)
            }
        }
    } -WaitMs 5000 -RequireNormalExit
}

try {
    $previousDpiContext = [TransSmokeNativeV1]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
    if ($previousDpiContext -eq [IntPtr]::Zero) {
        throw 'Could not set PER_MONITOR_AWARE_V2 on the smoke runner thread'
    }
    Start-TestApplication
    Assert-Smoke ((Get-Caption 103) -eq '未选择窗口') 'legacy_profile_starts_chinese'
    Assert-Smoke ((Get-Caption 121) -eq '恢复全部') 'main_restore_caption_chinese'
    $minimumMain = [TransSmokeNativeV1]::Minimum($root)
    Save-Screenshot '01-main-chinese'
    Test-HorizontalMiniActions
    Click-Control 130
    Assert-Smoke ((Get-Caption 140) -eq '设置') 'settings_caption_chinese'
    $autostart = Get-Control 158
    Assert-Smoke ((Get-Caption 158) -eq '开机自启' -and
        -not [TransSmokeNativeV1]::IsWindowEnabled($autostart) -and
        [TransSmokeNativeV1]::Send($autostart, 0x00F0, 0, 0) -eq 0) 'smoke_profile_disables_autostart'
    $minimumSettings = [TransSmokeNativeV1]::Minimum($root)
    Assert-Smoke ($minimumMain.MinTrackSize.X -eq $minimumSettings.MinTrackSize.X -and $minimumMain.MinTrackSize.Y -eq $minimumSettings.MinTrackSize.Y) 'same_minimum_dimensions' @{ width = $minimumSettings.MinTrackSize.X; height = $minimumSettings.MinTrackSize.Y }
    $initialSettingsBounds = [TransSmokeNativeV1]::Bounds($root)
    # 按实际控件位置补足高缩放下快捷键行缺少的高度，保留面板的 4 DIP 焦点留白
    $initialHotkey = Get-Control 148
    $hotkeyBottom = [TransSmokeNativeV1]::Bounds($initialHotkey).Bottom
    $panelBottom = [TransSmokeNativeV1]::Bounds([TransSmokeNativeV1]::GetParent($initialHotkey)).Bottom
    $focusMargin = [int][Math]::Ceiling(4 * [TransSmokeNativeV1]::GetDpiForWindow($root) / 96)
    $missingHeight = [Math]::Max(0, $hotkeyBottom + $focusMargin - $panelBottom)
    $expandedHeight = [Math]::Max($initialSettingsBounds.Height + $missingHeight, 860)
    if (-not [TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $initialSettingsBounds.Width, $expandedHeight, 0x0006)) {
        throw 'Could not expand the settings viewport for the hotkey row'
    }
    Start-Sleep -Milliseconds 180

    $languageCombo = Get-Control 153
    Assert-Smoke ([TransSmokeNativeV1]::Class($languageCombo) -eq 'ComboBox' -and [TransSmokeNativeV1]::Send($languageCombo, 0x0146, 0, 0) -eq 2 -and [TransSmokeNativeV1]::ComboItemText($languageCombo, 0) -eq '中文' -and [TransSmokeNativeV1]::ComboItemText($languageCombo, 1) -eq 'English') 'language_dropdown_has_two_choices'
    $languageBounds = [TransSmokeNativeV1]::Bounds($languageCombo)
    $tray = Get-Control 142
    $trayBounds = [TransSmokeNativeV1]::Bounds($tray)
    $hideTaskbar = Get-Control 162
    $hideBounds = [TransSmokeNativeV1]::Bounds($hideTaskbar)
    $privacyBounds = [TransSmokeNativeV1]::Bounds((Get-Control 144))
    $hotkeyTitle = Get-Control 145
    $hotkeyTitleTop = [TransSmokeNativeV1]::Bounds($hotkeyTitle).Top
    $autostartBounds = [TransSmokeNativeV1]::Bounds($autostart)
    $transparencyTitle = [TransSmokeNativeV1]::Bounds((Get-Control 166))
    $selfSlider = Get-Control 167
    $selfPercent = Get-Control 168
    $selfPanel = [TransSmokeNativeV1]::GetParent($selfSlider)
    $sliderBounds = [TransSmokeNativeV1]::Bounds($selfSlider)
    $percentBounds = [TransSmokeNativeV1]::Bounds($selfPercent)
    Assert-Smoke ((Get-Caption 166) -eq '透明度' -and
        $autostartBounds.Bottom -le $transparencyTitle.Top -and
        $transparencyTitle.Bottom -le $sliderBounds.Top -and $sliderBounds.Bottom -le $hotkeyTitleTop -and
        $sliderBounds.Right -lt $percentBounds.Left -and
        [Math]::Abs(($sliderBounds.Top + $sliderBounds.Bottom) - ($percentBounds.Top + $percentBounds.Bottom)) -le 2) 'transparency_between_general_and_shortcut'
    Assert-Smoke ((Get-Caption 168) -eq '0' -and
        [TransSmokeNativeV1]::Send($selfSlider, 0x0401, 0, 0) -eq 0 -and
        [TransSmokeNativeV1]::Send($selfSlider, 0x0402, 0, 0) -eq 80) 'self_transparency_range'
    [void][TransSmokeNativeV1]::Send($selfSlider, 0x0405, 1, 20)
    [void][TransSmokeNativeV1]::Send($selfPanel, 0x0114, 5, $selfSlider.ToInt64())
    Wait-Smoke { (Get-Caption 168) -eq '20' -and (Get-Caption 131) -eq '20%' } 'self transparency slider preview'
    Assert-Smoke ([IO.File]::ReadAllText($settingsPath) -match '(?m)^self_transparency=0\r?$') 'self_slider_preview_does_not_save'
    [void][TransSmokeNativeV1]::Send($selfPanel, 0x0114, 8, $selfSlider.ToInt64())
    Wait-Smoke { [IO.File]::ReadAllText($settingsPath) -match '(?m)^self_transparency=20\r?$' } 'self transparency slider saved'
    [TransSmokeNativeV1]::SetText($selfPercent, '7')
    Wait-Smoke { [TransSmokeNativeV1]::Send($selfSlider, 0x0400, 0, 0) -eq 7 -and (Get-Caption 131) -eq '7%' } 'self transparency number preview'
    Assert-Smoke ([IO.File]::ReadAllText($settingsPath) -match '(?m)^self_transparency=20\r?$') 'self_percent_preview_does_not_save'
    foreach ($sample in @(@{text='100'; value=80}, @{text=''; value=80}, @{text='0'; value=0})) {
        [TransSmokeNativeV1]::SetText($selfPercent, $sample.text)
        # 发送 EN_KILLFOCUS 走原生输入框提交路径，无需移动桌面焦点
        [void][TransSmokeNativeV1]::Send($selfPanel, 0x0111, ((0x0200 -shl 16) -bor 168), $selfPercent.ToInt64())
        Wait-Smoke {
            (Get-Caption 168) -eq [string]$sample.value -and
            [TransSmokeNativeV1]::Send((Get-Control 132), 0x0400, 0, 0) -eq $sample.value -and
            [IO.File]::ReadAllText($settingsPath) -match ('(?m)^self_transparency=' + $sample.value + '\r?$')
        } "self transparency number commit '$($sample.text)'"
    }
    $iconsBounds = [TransSmokeNativeV1]::Bounds((Get-Control 143))
    Assert-Smoke ($trayBounds.Bottom -le $hideBounds.Top -and
        $hideBounds.Left -eq $trayBounds.Left -and $hideBounds.Left -eq $privacyBounds.Left -and
        $hideBounds.Right -eq $trayBounds.Right -and
        $hideBounds.Bottom -le $privacyBounds.Top -and
        $privacyBounds.Bottom -le $iconsBounds.Top -and
        $iconsBounds.Bottom -le $autostartBounds.Top -and
        $autostartBounds.Left -eq $trayBounds.Left) 'privacy_before_icons_and_autostart_last'
    Assert-Smoke ((Get-Caption 162) -eq '隐藏任务栏' -and
        [TransSmokeNativeV1]::IsWindowVisible($hideTaskbar) -and
        [TransSmokeNativeV1]::IsWindowEnabled($hideTaskbar) -and
        [TransSmokeNativeV1]::Send($hideTaskbar, 0x00F0, 0, 0) -eq 0) 'legacy_profile_keeps_taskbar_button'
    # 独立桌面未提供系统托盘时，只验证父子选项联动
    if ([TransSmokeNativeV1]::FindWindow('Shell_TrayWnd', $null) -ne [IntPtr]::Zero) {
        Click-Control 162
        Wait-Smoke { [IO.File]::ReadAllText($settingsPath) -match '(?m)^hide_from_taskbar=true\r?$' } 'hide Trans taskbar preference saved'
        Assert-Smoke ([TransSmokeNativeV1]::IsWindowVisible($root) -and
            [TransSmokeNativeV1]::Send($hideTaskbar, 0x00F0, 0, 0) -eq 1) 'hiding_taskbar_keeps_window_visible'
    }
    Click-Control 142
    Wait-Smoke { -not [TransSmokeNativeV1]::IsWindowVisible($hideTaskbar) } 'taskbar option collapsed'
    $collapsedPrivacy = [TransSmokeNativeV1]::Bounds((Get-Control 144))
    $headingShift = $hotkeyTitleTop - [TransSmokeNativeV1]::Bounds($hotkeyTitle).Top
    Assert-Smoke (-not [TransSmokeNativeV1]::IsWindowEnabled($hideTaskbar) -and
        $collapsedPrivacy.Top -eq $hideBounds.Top -and
        [Math]::Abs($headingShift - ($privacyBounds.Top - $hideBounds.Top)) -le 1) 'collapsed_taskbar_option_leaves_no_gap'
    $disabledTraySettings = [IO.File]::ReadAllText($settingsPath)
    Assert-Smoke ([TransSmokeNativeV1]::Send($hideTaskbar, 0x00F0, 0, 0) -eq 0 -and
        $disabledTraySettings -match '(?m)^close_to_tray=false\r?$' -and
        $disabledTraySettings -match '(?m)^hide_from_taskbar=false\r?$') 'disabling_tray_clears_taskbar_preference'
    Click-Control 142
    Wait-Smoke { [TransSmokeNativeV1]::IsWindowVisible($hideTaskbar) } 'taskbar option expanded again'
    Assert-Smoke ([TransSmokeNativeV1]::IsWindowEnabled($hideTaskbar) -and
        [TransSmokeNativeV1]::Bounds($hideTaskbar).Equals($hideBounds) -and
        [TransSmokeNativeV1]::Bounds((Get-Control 144)).Equals($privacyBounds) -and
        [TransSmokeNativeV1]::Bounds($hotkeyTitle).Top -eq $hotkeyTitleTop) 'expanded_taskbar_option_restores_layout'
    Assert-Smoke ([TransSmokeNativeV1]::Send($hideTaskbar, 0x00F0, 0, 0) -eq 0) 'reenabling_tray_keeps_taskbar_button'
    $infoBounds = Assert-PathButton '复制当前程序路径' 'path_button_aligned_chinese'
    $expectedLanguageHeight = [int][Math]::Round(32 * [TransSmokeNativeV1]::GetDpiForWindow($languageCombo) / 96)
    Assert-Smoke ($languageBounds.Bottom -le $trayBounds.Top -and [Math]::Abs($languageBounds.Height - $expectedLanguageHeight) -le 1) 'language_dropdown_is_first_configuration_row' @{ languageTop = $languageBounds.Top; languageBottom = $languageBounds.Bottom; trayTop = $trayBounds.Top; actualHeight = $languageBounds.Height; expectedHeight = $expectedLanguageHeight }
    Assert-EmptyHotkey $false 'empty_shortcut_chinese_disabled'
    [void][TransSmokeNativeV1]::Send($languageCombo, 0x014F, 1, 0)
    Assert-Smoke ([TransSmokeNativeV1]::Send($languageCombo, 0x0157, 0, 0) -eq 1) 'language_dropdown_opens'
    Save-Screenshot '01b-settings-language-dropdown'
    [void][TransSmokeNativeV1]::Send($languageCombo, 0x014F, 0, 0)
    [TransSmokeNativeV1]::Key($languageCombo, 0x28)
    Wait-Smoke { (Get-Caption 140) -eq 'Settings' } 'language keyboard selection applied'
    Assert-Smoke ([TransSmokeNativeV1]::Send($languageCombo, 0x0147, 0, 0) -eq 1 -and [TransSmokeNativeV1]::Send($languageCombo, 0x0157, 0, 0) -eq 0) 'language_dropdown_keyboard_commits_english'
    Assert-Smoke ((Get-Caption 140) -eq 'Settings' -and (Get-Caption 151) -eq 'General' -and (Get-Caption 146) -eq 'Exit Trans') 'switch_english_immediately'
    Assert-Smoke ((Get-Caption 158) -eq 'Start with Windows') 'autostart_caption_english'
    Assert-Smoke ((Get-Caption 166) -eq 'Transparency') 'transparency_caption_english'
    Assert-Smoke ((Get-Caption 162) -eq 'Hide from taskbar') 'hide_from_taskbar_caption_english'
    $englishInfo = Assert-PathButton 'Copy current executable path' 'path_button_aligned_english'
    Assert-Smoke ($englishInfo.Left -gt $infoBounds.Left) 'path_button_tracks_english_caption'
    Assert-Smoke (([IO.File]::ReadAllText($settingsPath)) -match '(?m)^language=en\r?$') 'english_language_saved'
    Assert-EmptyHotkey $false 'empty_shortcut_english_disabled'
    $emptyHotkeyBounds = [TransSmokeNativeV1]::Bounds((Get-Control 148))
    $emptyPanel = [TransSmokeNativeV1]::FindClass($root, 'Trans.SettingsPanel.v1')
    $emptyPanelBounds = [TransSmokeNativeV1]::Bounds($emptyPanel)
    Assert-Smoke ($emptyHotkeyBounds.Top -ge $emptyPanelBounds.Top -and $emptyHotkeyBounds.Bottom -le $emptyPanelBounds.Bottom) 'empty_english_shortcut_visible_for_visual_review'
    Save-Screenshot '01c-settings-english-empty-shortcut-disabled'
    [TransSmokeNativeV1]::Key($languageCombo, 0x26)
    Wait-Smoke { (Get-Caption 140) -eq '设置' } 'language keyboard selection back to Chinese'
    Assert-Smoke ([TransSmokeNativeV1]::Send($languageCombo, 0x0147, 0, 0) -eq 0) 'language_dropdown_keyboard_commits_chinese'
    Assert-Smoke ((Get-Caption 140) -eq '设置' -and (Get-Caption 151) -eq '基础配置') 'switch_chinese_immediately'
    Assert-Smoke (([IO.File]::ReadAllText($settingsPath)) -match '(?m)^language=zh-CN\r?$') 'chinese_language_saved'
    Assert-EmptyHotkey $false 'empty_shortcut_switches_back_chinese'

    $restoredInfo = Assert-PathButton '复制当前程序路径' 'path_button_aligned_after_language_reset'
    Assert-Smoke ($infoBounds.Equals($restoredInfo)) 'path_button_returns_to_chinese_position'
    Assert-Smoke ((Get-Caption 158) -eq '开机自启' -and
        [TransSmokeNativeV1]::Send($autostart, 0x00F0, 0, 0) -eq 0 -and
        -not [TransSmokeNativeV1]::IsWindowEnabled($autostart)) 'autostart_stays_disabled_after_language_reset'

    [TransSmokeNativeV1]::SetText((Get-Control 180), '17')
    $initialEnabled = [TransSmokeNativeV1]::Send((Get-Control 150), 0x00F0, 0, 0)
    Assert-Smoke ($initialEnabled -eq 0) 'fixture_shortcut_disabled'
    Click-Control 150
    Assert-EmptyHotkey $true 'empty_shortcut_chinese_enabled'
    Select-Language 1
    Assert-EmptyHotkey $true 'empty_shortcut_english_enabled'
    Save-Screenshot '01d-settings-english-empty-shortcut-enabled'
    Select-Language 0
    Assert-EmptyHotkey $true 'empty_shortcut_enabled_switches_back_chinese'
    [void][TransSmokeNativeV1]::Send((Get-Control 148), 0x0401, 0x0354, 0)
    $draftHotkey = [TransSmokeNativeV1]::Send((Get-Control 148), 0x0402, 0, 0)
    Assert-Smoke ($draftHotkey -eq 0x0354) 'native_hotkey_draft_set'
    Select-Language 1
    Assert-Smoke ((Get-Caption 180) -eq '17') 'language_switch_preserves_preset_draft'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 148), 0x0402, 0, 0) -eq $draftHotkey) 'language_switch_preserves_hotkey_draft'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 150), 0x00F0, 0, 0) -eq 1) 'language_switch_preserves_enabled_draft'
    $beforePresetSave = [IO.File]::ReadAllText($settingsPath)
    Assert-Smoke ($beforePresetSave -match '(?m)^preset_1=0\r?$' -and $beforePresetSave -match '(?m)^restore_hotkey=None\r?$') 'language_switch_does_not_save_uncommitted_drafts'

    $largeBounds = [TransSmokeNativeV1]::Bounds($root)
    [void][TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $largeBounds.Width, [Math]::Max($largeBounds.Height, 780), 0x0006)
    Start-Sleep -Milliseconds 180
    Save-Screenshot '02-settings-english-expanded'
    $enabledBounds = [TransSmokeNativeV1]::Bounds((Get-Control 150))
    $presetsSaveBounds = [TransSmokeNativeV1]::Bounds((Get-Control 161))
    Assert-Smoke ([Math]::Abs($enabledBounds.Right - $presetsSaveBounds.Right) -le 4) 'enabled_checkbox_aligns_with_presets_save' @{ enabledRight = $enabledBounds.Right; presetsSaveRight = $presetsSaveBounds.Right; tolerancePixels = 4; reason = 'The custom button border is inset from its HWND boundary' }
    [void][TransSmokeNativeV1]::SetWindowPos($root, [IntPtr]::Zero, 0, 0, $minimumSettings.MinTrackSize.X, $minimumSettings.MinTrackSize.Y, 0x0006)
    Start-Sleep -Milliseconds 180
    $minimumActualBounds = [TransSmokeNativeV1]::Bounds($root)
    Assert-Smoke ($minimumActualBounds.Width -eq $minimumSettings.MinTrackSize.X -and $minimumActualBounds.Height -eq $minimumSettings.MinTrackSize.Y) 'physical_minimum_dimensions_applied' @{ expectedWidth = $minimumSettings.MinTrackSize.X; expectedHeight = $minimumSettings.MinTrackSize.Y; actualWidth = $minimumActualBounds.Width; actualHeight = $minimumActualBounds.Height }
    $panel = [TransSmokeNativeV1]::FindClass($root, 'Trans.SettingsPanel.v1')
    Assert-Smoke ($panel -ne [IntPtr]::Zero) 'settings_scroll_panel_present'
    $beforeWheel = [TransSmokeNativeV1]::Bounds((Get-Control 151))
    [void][TransSmokeNativeV1]::Send($panel, 0x020A, 4287102976, 0)
    Wait-Smoke { [TransSmokeNativeV1]::Bounds((Get-Control 151)).Top -lt $beforeWheel.Top } 'settings wheel scroll'
    $afterWheel = [TransSmokeNativeV1]::Bounds((Get-Control 151))
    Assert-Smoke ($afterWheel.Top -lt $beforeWheel.Top) 'minimum_settings_wheel_scrolls_content' @{ beforeTop = $beforeWheel.Top; afterTop = $afterWheel.Top }
    Save-Screenshot '03-settings-english-minimum-scrolled'
    Wait-Smoke {
        $viewportBounds = [TransSmokeNativeV1]::Bounds($panel)
        $hotkeyBounds = [TransSmokeNativeV1]::Bounds((Get-Control 148))
        if ($hotkeyBounds.Top -ge $viewportBounds.Top -and $hotkeyBounds.Bottom -le $viewportBounds.Bottom) {
            return $true
        }
        $line = if ($hotkeyBounds.Bottom -gt $viewportBounds.Bottom) { 1 } else { 0 }
        [void][TransSmokeNativeV1]::Send($panel, 0x0115, $line, 0)
        return $false
    } 'hotkey row enters minimum settings viewport'
    $viewportBounds = [TransSmokeNativeV1]::Bounds($panel)
    $hotkeyBounds = [TransSmokeNativeV1]::Bounds((Get-Control 148))
    Assert-Smoke ($hotkeyBounds.Top -ge $viewportBounds.Top -and $hotkeyBounds.Bottom -le $viewportBounds.Bottom) 'minimum_settings_hotkey_input_fully_visible' @{ panelTop = $viewportBounds.Top; panelBottom = $viewportBounds.Bottom; inputTop = $hotkeyBounds.Top; inputBottom = $hotkeyBounds.Bottom }
    $hotkeyRowVisible = $true
    $hotkeyRowBounds = @()
    foreach ($rowControlId in @(147, 148, 149)) {
        $rowControl = Get-Control $rowControlId
        $rowBounds = [TransSmokeNativeV1]::Bounds($rowControl)
        $isFullyVisible = [TransSmokeNativeV1]::IsWindowVisible($rowControl) -and $rowBounds.Left -ge $viewportBounds.Left -and $rowBounds.Right -le $viewportBounds.Right -and $rowBounds.Top -ge $viewportBounds.Top -and $rowBounds.Bottom -le $viewportBounds.Bottom
        $hotkeyRowVisible = $hotkeyRowVisible -and $isFullyVisible
        $hotkeyRowBounds += [pscustomobject]@{ controlId = $rowControlId; fullyVisible = $isFullyVisible; left = $rowBounds.Left; right = $rowBounds.Right; top = $rowBounds.Top; bottom = $rowBounds.Bottom }
    }
    Assert-Smoke $hotkeyRowVisible 'minimum_settings_hotkey_row_fully_visible' $hotkeyRowBounds
    Save-Screenshot '03b-settings-english-minimum-hotkey'
    $hotkeyText = 'Ctrl + Shift + T'
    $hotkeyMeasure = [TransSmokeNativeV1]::MeasureControlText((Get-Control 148), $hotkeyText)
    $hotkeyClient = [TransSmokeNativeV1]::ClientBounds((Get-Control 148))
    Assert-Smoke ($hotkeyClient.Width -ge $hotkeyMeasure.Width + 2) 'minimum_settings_hotkey_text_fits_client_width' @{ text = $hotkeyText; availableWidth = $hotkeyClient.Width; measuredWidth = $hotkeyMeasure.Width; fontFace = $hotkeyMeasure.FontFace; fontHeight = $hotkeyMeasure.FontHeight; caretAllowance = 2 }

    Move-Item -LiteralPath $settingsPath -Destination $backupPath
    New-Item -ItemType Directory -Path $settingsPath | Out-Null
    $faultDirectoryCreated = $true
    Select-Language 0 -Async
    Wait-Smoke { [TransSmokeNativeV1]::FindDialog($testProcess.Id) -ne [IntPtr]::Zero } 'save failure warning dialog'
    $dialog = [TransSmokeNativeV1]::FindDialog($testProcess.Id)
    Record-Dialog 'before-confirmation' $dialog
    $dialogText = [string]::Join("`n", [TransSmokeNativeV1]::ChildTexts($dialog))
    Assert-Smoke ($dialogText.Contains("Could not inspect the existing settings file $settingsPath; saving was cancelled")) 'language_save_failure_reports_error' $dialogText
    Assert-Smoke ((Get-Caption 140) -eq 'Settings' -and (Get-Caption 151) -eq 'General') 'failed_save_keeps_previous_language'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 153), 0x0147, 0, 0) -eq 1) 'failed_language_save_rolls_dropdown_back_to_english'
    [void][TransSmokeNativeV1]::Send($dialog, 0x0111, 1, [TransSmokeNativeV1]::Control($dialog, 1).ToInt64())
    Start-Sleep -Milliseconds 200
    Record-Dialog 'after-WM_COMMAND-IDOK' $dialog
    $remainingDialog = [TransSmokeNativeV1]::FindDialog($testProcess.Id)
    if ($remainingDialog -ne [IntPtr]::Zero) {
        if ($remainingDialog -ne $dialog) {
            throw 'A different warning dialog appeared after IDOK; inspect dialog-diagnostics.json'
        }
        [void][TransSmokeNativeV1]::PostMessage($remainingDialog, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 200
        Record-Dialog 'after-owned-WM_CLOSE' $dialog
    }
    try {
        Wait-Smoke { [TransSmokeNativeV1]::FindDialog($testProcess.Id) -eq [IntPtr]::Zero } 'close owned warning dialog'
    } catch {
        Record-Dialog 'close-timeout' $dialog
        throw
    }
    [IO.Directory]::Delete($settingsPath, $false)
    $faultDirectoryCreated = $false
    Move-Item -LiteralPath $backupPath -Destination $settingsPath
    Assert-Smoke ((Get-Caption 180) -eq '17') 'failed_save_preserves_preset_draft'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 148), 0x0402, 0, 0) -eq $draftHotkey) 'failed_save_preserves_hotkey_draft'
    Click-Control 161
    $saved = [IO.File]::ReadAllText($settingsPath)
    Assert-Smoke ($saved -match '(?m)^preset_1=17\r?$' -and $saved -match '(?m)^language=en\r?$') 'preset_save_persists_with_english'
    Click-Control 141
    Assert-Smoke ((Get-Caption 103) -eq 'No selection' -and (Get-Caption 121) -eq 'Restore all') 'main_page_captions_english'
    Assert-Smoke ((Get-Caption 110) -eq '17%') 'preset_button_updated'
    Save-Screenshot '04-main-english-minimum'
    Click-Control 130
    Stop-TestApplication
    Assert-Smoke ($testProcess.HasExited) 'exit_closes_isolated_process'

    Start-TestApplication
    Assert-Smoke ((Get-Caption 103) -eq 'No selection') 'english_restored_after_restart'
    Assert-Smoke ((Get-Caption 110) -eq '17%') 'preset_restored_after_restart'
    Click-Control 130
    Assert-Smoke ((Get-Caption 140) -eq 'Settings') 'settings_english_restored_after_restart'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 150), 0x00F0, 0, 0) -eq 0) 'unsaved_hotkey_draft_not_persisted'
    Assert-Smoke ([TransSmokeNativeV1]::Send((Get-Control 148), 0x0402, 0, 0) -eq 0) 'shortcut_remains_disabled_after_restart'
    Assert-EmptyHotkey $false 'empty_shortcut_english_after_restart'
    Save-Screenshot '05-settings-english-restarted'
    Stop-TestApplication
}
catch {
    $failure = $_.Exception.ToString()
    Invoke-SmokeCleanup {
        if ($null -ne $testProcess -and -not $testProcess.HasExited -and
            $root -ne [IntPtr]::Zero -and [TransSmokeWindowV1]::Find($testProcess.Id, $false) -eq $root) {
            Save-Screenshot 'failure'
        }
    }
}
finally {
    Invoke-SmokeCleanup {
        if ($faultDirectoryCreated -and (Test-Path -LiteralPath $settingsPath -PathType Container)) {
            [IO.Directory]::Delete($settingsPath, $false)
        }
    }
    Invoke-SmokeCleanup {
        if ((Test-Path -LiteralPath $backupPath -PathType Leaf) -and -not (Test-Path -LiteralPath $settingsPath)) {
            Move-Item -LiteralPath $backupPath -Destination $settingsPath
        }
    }
    Invoke-SmokeCleanup { Stop-TestApplication }
    Invoke-SmokeCleanup {
        if ($previousDpiContext -ne [IntPtr]::Zero -and
            [TransSmokeNativeV1]::SetThreadDpiAwarenessContext($previousDpiContext) -eq [IntPtr]::Zero) {
            throw 'Could not restore the smoke runner thread DPI context'
        }
    }
    $report = [pscustomobject]@{
        executable = $exeFullPath
        profile = $profilePath
        completedAt = [DateTime]::UtcNow.ToString('o')
        passed = ($null -eq $failure)
        checks = $checks.ToArray()
        screenshots = $shots.ToArray()
        dialogDiagnostics = $dialogDiagnostics.ToArray()
        error = $failure
        cleanupErrors = $cleanupErrors.ToArray()
        limits = @('Native message and PrintWindow smoke checks; no physical mouse or keyboard input', 'No test of other applications or real user settings', 'Target-window transparency is outside this script')
    }
    $jsonPath = Join-Path $artifactFullPath 'win32-smoke-results.json'
    Invoke-SmokeCleanup {
        [IO.File]::WriteAllText($jsonPath, ($report | ConvertTo-Json -Depth 8), [Text.UTF8Encoding]::new($false))
    }
    $report.passed = ($null -eq $failure)
    $report.error = $failure
    $report.cleanupErrors = $cleanupErrors.ToArray()
    $report | ConvertTo-Json -Depth 8
}
if ($null -ne $failure) { throw $failure }
} finally {
    $smokeSession.Dispose()
}
