# Invoked only by test-window-operations.ps1 with its two isolated test processes
if (-not ('TransContainerChecks' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class TransContainerChecks {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [StructLayout(LayoutKind.Sequential)] public struct RECT {
        public int Left, Top, Right, Bottom;
    }
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int w,int h,uint flags);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr hwnd,int command);
    static void AssertOwnedTarget(IntPtr hwnd,int process) {
        uint id;
        if(GetWindowThreadProcessId(hwnd,out id)==0 || id!=(uint)process)
            throw new InvalidOperationException("Refusing to change a window outside the test process");
    }
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd,uint flag);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd,uint flag);
    [DllImport("user32.dll")] public static extern IntPtr GetMenu(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] static extern int MapWindowPoints(IntPtr from, IntPtr to,ref RECT rect,int n);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    public static RECT Client(IntPtr hwnd){
        RECT rect; if(!GetClientRect(hwnd,out rect)) throw new InvalidOperationException("Cannot get client rect");
        MapWindowPoints(hwnd,IntPtr.Zero,ref rect,2); return rect;
    }
    public static void Move(IntPtr hwnd,int process,int x,int y,int w,int h){
        AssertOwnedTarget(hwnd,process);
        if(!SetWindowPos(hwnd,IntPtr.Zero,x,y,w,h,0x14))throw new InvalidOperationException("Cannot change synthetic bounds");
    }
    public static void ShowOwned(IntPtr hwnd,int process,int how){
        AssertOwnedTarget(hwnd,process);ShowWindow(hwnd,how);
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd,StringBuilder name,int max);
    [DllImport("user32.dll")] public static extern int GetMenuItemID(IntPtr menu,int index);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetMenuString(IntPtr menu,int id,StringBuilder name,int max,uint flags);
    public static string Caption(IntPtr menu,int index) {
        StringBuilder name=new StringBuilder(256);
        GetMenuString(menu,index,name,256,0x400);return name.ToString();
    }
    public static IntPtr OwnedMenu(int process){
        IntPtr found=IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd,IntPtr p){
            uint owner; GetWindowThreadProcessId(hwnd,out owner);
            if(owner!=(uint)process || !IsWindowVisible(hwnd))return true;
            var name=new StringBuilder(256);GetClassName(hwnd,name,256);
            if(name.ToString()=="#32768"){found=hwnd;return false;} return true;
        },IntPtr.Zero);
        return found;
    }
    [DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr menu,uint id,uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr prev,string kind,string title);
    public static IntPtr Counter(IntPtr parent) { return FindWindowEx(parent,IntPtr.Zero,null,"Count 0"); }
}
'@
}

function Invoke-ContainerMenu([int]$Command, [string]$Caption) {
    $list = Get-Control 128
    [TransWindowOpsNativeV1]::AssertOwnedTarget($root, $transProcess.Id)
    [void][TransWindowOpsNativeV1]::PostMessage($root, 0x7B, [UIntPtr]::new([uint64]$list.ToInt64()), [IntPtr]::new(-1))
    Wait-Smoke { [TransContainerChecks]::OwnedMenu($transProcess.Id) -ne [IntPtr]::Zero } 'test menu opens'
    $popup = [TransContainerChecks]::OwnedMenu($transProcess.Id)
    [TransWindowOpsNativeV1]::AssertOwnedTarget($popup, $transProcess.Id)
    $menu = [IntPtr]::new([TransWindowOpsNativeV1]::Send($popup, 0x1E1, 0, 0))
    $label = [TransContainerChecks]::Caption($menu, 0)
    Assert-Smoke ($label -ceq $Caption -and [TransContainerChecks]::GetMenuItemID($menu, 0) -eq $Command) $Caption $label
    # Direct messages to the smoke window only, no physical keyboard or mouse input
    if (([TransContainerChecks]::GetMenuState($menu, 0, 0x400) -band 0x80) -eq 0) {
        [void][TransWindowOpsNativeV1]::PostMessage($root, 0x100, [UIntPtr]::new(40), [IntPtr]::Zero)
    }
    Wait-Smoke { ([TransContainerChecks]::GetMenuState($menu, 0, 0x400) -band 0x83) -eq 0x80 } 'first command selected and enabled'
    [TransWindowOpsNativeV1]::AssertOwnedTarget($root, $transProcess.Id)
    [void][TransWindowOpsNativeV1]::PostMessage($root, 0x100, [UIntPtr]::new(13), [IntPtr]::Zero)
    Wait-Smoke { [TransContainerChecks]::OwnedMenu($transProcess.Id) -eq [IntPtr]::Zero } 'test menu closes'
}

function Test-ContentFit {
    $inner = [TransContainerChecks]::Client($target)
    $frame = [TransContainerChecks]::Client($outer)
    foreach ($edge in 'Left','Top','Right','Bottom') {
        if ([Math]::Abs($inner.$edge - $frame.$edge) -gt 1) { return $false }
    }
    return $true
}

function Test-HostAlpha([int]$Expected) {
    $layer = [TransWindowOpsNativeV1]::Layered($outer)
    return $layer.Layered -and $layer.HasAttributes -and ($layer.Flags -band 2) -ne 0 -and $layer.Alpha -eq $Expected
}

function Test-Counter([int]$Expected) {
    [TransWindowOpsNativeV1]::AssertOwnedTarget($counter, $hostProcess.Id)
    [void][TransWindowOpsNativeV1]::Send($counter, 0xF5, 0, 0)
    Wait-Smoke { [TransWindowOpsNativeV1]::Text($counter) -eq "Count $Expected" } 'counter responds'
    Assert-Smoke $true "native child control responds ($Expected)"
}

function Test-WindowContainer {
    $linked = $Scenario -in 'NativeMenu', 'LinkedClose', 'NoRedirection'
    $counter = [TransContainerChecks]::Counter($target)
    Assert-Smoke ($counter -ne [IntPtr]::Zero) 'counter fixture available'
    $original = [TransWindowOpsNativeV1]::Bounds($target)
    $originalClient = [TransContainerChecks]::Client($target)
    $minimized = $Scenario -eq 'Minimized'
    $maximized = $Scenario -eq 'Maximized'
    if ($minimized -or $maximized) {
        $show = if ($minimized) { 7 } else { 3 }
        [TransContainerChecks]::ShowOwned($target, $hostProcess.Id, $show)
        Wait-Smoke { [TransContainerChecks]::IsIconic($target) -eq $minimized -and [TransContainerChecks]::IsZoomed($target) -eq $maximized } 'target starting state'
    }
    if ($Scenario -eq 'Layered') {
        [TransWindowOpsNativeV1]::SetTargetLayer($target, $hostProcess.Id, 159, 0x123456, 3)
    } elseif ($Scenario -eq 'NoRedirection') {
        Assert-Smoke (($initialSnapshot.ExtendedStyle -band 0x00200000) -ne 0) 'target created with WS_EX_NOREDIRECTIONBITMAP'
    }
    $before = [TransWindowOpsNativeV1]::Layered($target)
    $menu = [TransContainerChecks]::GetMenu($target)
    Select-TestWindow
    if ($linked) {
        if ($Scenario -ne 'NoRedirection') {
            Assert-Smoke ($menu -ne [IntPtr]::Zero -and [TransContainerChecks]::GetMenuItemCount($menu) -eq 2) 'two native menu items'
        }
        Assert-Smoke ([TransContainerChecks]::GetWindow($target, 4) -eq [IntPtr]::Zero -and [TransContainerChecks]::GetAncestor($target, 2) -eq $target) 'default mode skips windows requiring linked mode'
        Invoke-ContainerMenu 207 'Enable linked mode'
        Wait-Smoke { [TransContainerChecks]::GetWindow($target, 4) -ne [IntPtr]::Zero } 'linked host ready'
        $outer = [TransContainerChecks]::GetWindow($target, 4)
    } else {
        Wait-Smoke { [TransContainerChecks]::GetAncestor($target, 2) -ne $target } 'auto embed'
        $outer = [TransContainerChecks]::GetAncestor($target, 2)
    }
    [TransWindowOpsNativeV1]::AssertOwnedTarget($outer, $transProcess.Id)
    if ($Scenario -in 'Embedded', 'Layered') {
        $initialAlpha = if ($before.Layered) { $before.Alpha } else { 255 }
        Wait-Smoke { (Test-HostAlpha $initialAlpha) -and [TransWindowOpsNativeV1]::Layered($target).Opaque } 'native opacity transferred once'
        if ($before.Layered) {
            $inside = [TransWindowOpsNativeV1]::Layered($target)
            Assert-Smoke ($inside.Flags -eq 3 -and $inside.ColorKey -eq 0x123456) 'content keeps its color key' $inside
        }
        Invoke-ContainerMenu 208 'Disable independent container'
        Wait-Smoke { ![TransWindowOpsNativeV1]::IsWindow($outer) } 'untouched host released'
        $untouched = [TransWindowOpsNativeV1]::Layered($target)
        Assert-Smoke ($untouched.ExtendedStyle -eq $before.ExtendedStyle -and (!$before.Layered -or
            ($untouched.Alpha -eq $before.Alpha -and $untouched.ColorKey -eq $before.ColorKey -and $untouched.Flags -eq $before.Flags))) 'no style or opacity change on untouched detach' $untouched
        Invoke-ContainerMenu 207 'Enable independent container'
        Wait-Smoke { [TransContainerChecks]::GetAncestor($target, 2) -ne $target } 'reattached'
        $outer = [TransContainerChecks]::GetAncestor($target, 2)
        [TransWindowOpsNativeV1]::AssertOwnedTarget($outer, $transProcess.Id)
        Wait-Smoke { Test-HostAlpha $initialAlpha } 'exact opacity on reentry'
    }
    Click-Control 112
    Wait-Smoke { Test-HostAlpha 128 } 'outer alpha 50 percent'
    if ($minimized -or $maximized) {
        Wait-Smoke { [TransContainerChecks]::IsIconic($outer) -eq $minimized -and [TransContainerChecks]::IsZoomed($outer) -eq $maximized } 'host inherits starting state'
        [TransContainerChecks]::ShowOwned($outer, $transProcess.Id, 9)
        Wait-Smoke { ![TransContainerChecks]::IsIconic($outer) -and ![TransContainerChecks]::IsZoomed($outer) -and (Test-ContentFit) } 'restore initial host'
        $visible = [TransContainerChecks]::Client($target)
        Assert-Smoke ([Math]::Abs(($visible.Right - $visible.Left) - ($originalClient.Right - $originalClient.Left)) -le 1 -and
            [Math]::Abs(($visible.Bottom - $visible.Top) - ($originalClient.Bottom - $originalClient.Top)) -le 1) 'original client dimensions when restored from icon or maximized' $visible
        Test-Counter 1
        [TransWindowOpsNativeV1]::AssertOwnedTarget($root, $transProcess.Id)
        [void][TransWindowOpsNativeV1]::PostMessage($root, 0x0111, [UIntPtr]::new(146), [IntPtr]::Zero)
        Wait-Smoke { $transProcess.HasExited } 'normal exit with original placement'
        Assert-Smoke ([TransContainerChecks]::IsIconic($target) -eq $minimized -and [TransContainerChecks]::IsZoomed($target) -eq $maximized) 'original show state restored'
        [TransContainerChecks]::ShowOwned($target, $hostProcess.Id, 9)
        Wait-Smoke { $original.Equals([TransWindowOpsNativeV1]::Bounds($target)) } 'original normal bounds after exit'
        Assert-Smoke (![TransWindowOpsNativeV1]::Layered($target).Layered) 'exit restores original opacity'
        Test-Counter 2
        return
    }
    Test-Counter 1
    if ($Scenario -in 'TargetClose', 'LinkedClose') {
        [TransWindowOpsNativeV1]::AssertOwnedTarget($target, $hostProcess.Id)
        [void][TransWindowOpsNativeV1]::PostMessage($target, 0x10, [UIntPtr]::Zero, [IntPtr]::Zero)
        Wait-Smoke { $hostProcess.HasExited -and ![TransWindowOpsNativeV1]::IsWindow($outer) -and (Get-RowCount) -eq 0 } 'target exit removes host and list entry'
        Assert-Smoke (!$transProcess.HasExited) 'closing target releases only its own host and row'
        return
    }
    [TransContainerChecks]::ShowOwned($target, $hostProcess.Id, 0)
    Wait-Smoke { ![TransContainerChecks]::IsWindowVisible($outer) } 'content hides host'
    [TransContainerChecks]::ShowOwned($target, $hostProcess.Id, 4)
    Wait-Smoke { [TransContainerChecks]::IsWindowVisible($outer) -and [TransContainerChecks]::IsWindowVisible($target) -and (Test-HostAlpha 128) } 'content reopens without a separate move'
    Assert-Smoke ((Get-RowCount) -eq 1) 'hide and reopen preserves the original entry'
    [TransContainerChecks]::ShowOwned($outer, $transProcess.Id, 3)
    Wait-Smoke { [TransContainerChecks]::IsZoomed($outer) -and ($linked -or (Test-ContentFit)) -and (Test-HostAlpha 128) } 'maximize outer'
    [TransContainerChecks]::ShowOwned($outer, $transProcess.Id, 9)
    Wait-Smoke { ![TransContainerChecks]::IsZoomed($outer) -and ($linked -or (Test-ContentFit)) -and (Test-HostAlpha 128) } 'undo maximize'
    Assert-Smoke $true 'maximize and restore preserve host opacity'
    if ($linked) {
        Wait-Alpha 128
        Assert-Smoke ([TransContainerChecks]::GetAncestor($target, 2) -eq $target -and [TransContainerChecks]::GetMenu($target) -eq $menu) 'linked mode keeps menu and top-level content'
        Invoke-ContainerMenu 208 'Disable linked mode'
        Wait-Smoke { [TransContainerChecks]::GetWindow($target, 4) -eq [IntPtr]::Zero } 'linked mode detached'
    } else {
        Wait-Smoke { (Test-ContentFit) -and [TransWindowOpsNativeV1]::Layered($target).Opaque } 'client fits without duplicate caption or doubled alpha'
        Assert-Smoke $true 'content alignment' @{client=[TransContainerChecks]::Client($target);frame=[TransContainerChecks]::Client($outer)}
        [TransContainerChecks]::Move($outer, $transProcess.Id, 110, 80, 525, 352)
        Wait-Smoke { Test-ContentFit } 'resize fits'
        [TransContainerChecks]::Move($target, $hostProcess.Id, 20, 24, 310, 210)
        Wait-Smoke { Test-ContentFit } 'content drift corrected'
        Assert-Smoke $true 'external resize corrected' @{client=[TransContainerChecks]::Client($target);frame=[TransContainerChecks]::Client($outer)}
        for ($n = 0; $n -lt 10; $n++) {
            [TransWindowOpsNativeV1]::SetTargetAlpha($target, $hostProcess.Id, 255)
            [TransWindowOpsNativeV1]::ClearTargetLayered($target, $hostProcess.Id)
            if (!(Test-HostAlpha 128)) { throw 'Content reset changed container alpha' }
        }
        [TransWindowOpsNativeV1]::ClearTargetLayered($outer, $transProcess.Id)
        Observe-Smoke { (Test-HostAlpha 128) -and ![TransWindowOpsNativeV1]::Layered($target).Layered } 'host protected and content left alone' 500
        Assert-Smoke $true 'ten content resets and root style clear leave host at 50 percent' ([TransWindowOpsNativeV1]::Layered($outer))
        [TransContainerChecks]::ShowOwned($outer, $transProcess.Id, 7)
        Wait-Smoke { [TransContainerChecks]::IsIconic($outer) } 'minimize outer'
        [TransContainerChecks]::ShowOwned($outer, $transProcess.Id, 4)
        Wait-Smoke { ![TransContainerChecks]::IsIconic($outer) -and (Test-ContentFit) -and (Test-HostAlpha 128) } 'restore outer preserves alpha and layout'
        foreach ($level in @(@(110,255),@(111,191),@(113,64),@(114,0),@(112,128))) {
            Click-Control $level[0]
            Wait-Smoke { (Test-HostAlpha $level[1]) -and [TransWindowOpsNativeV1]::Layered($target).Opaque } "preset $($level[0])"
        }
        Assert-Smoke $true 'all five presets affect only the outer window'
        Invoke-ContainerMenu 208 'Disable independent container'
        Wait-Smoke { [TransContainerChecks]::GetAncestor($target, 2) -eq $target } 'container detached'
    }
    Wait-Alpha 128
    Test-Counter 2
    $caption = if ($linked) { 'Enable linked mode' } else { 'Enable independent container' }
    Invoke-ContainerMenu 207 $caption
    Wait-Smoke { [TransContainerChecks]::GetAncestor($target, 2) -ne $target -or [TransContainerChecks]::GetWindow($target, 4) -ne [IntPtr]::Zero } 'second attachment'
    if (!$linked) {
        $outer = [TransContainerChecks]::GetAncestor($target, 2)
        Wait-Smoke { (Test-HostAlpha 128) -and [TransWindowOpsNativeV1]::Layered($target).Opaque } 'no opacity stacking on reentry'
    }
    [void][TransWindowOpsNativeV1]::PostMessage($root, 0x0111, [UIntPtr]::new(146), [IntPtr]::Zero)
    Wait-Smoke { $transProcess.HasExited } 'normal exit'
    $after = [TransWindowOpsNativeV1]::Layered($target)
    $bounds = [TransWindowOpsNativeV1]::Bounds($target)
    Assert-Smoke ([TransContainerChecks]::GetAncestor($target, 2) -eq $target -and [TransContainerChecks]::GetWindow($target, 4) -eq [IntPtr]::Zero) 'exit detaches target'
    Assert-Smoke ($before.ExtendedStyle -eq $after.ExtendedStyle -and $before.Opaque -eq $after.Opaque -and (!$before.Layered -or
        ($before.Alpha -eq $after.Alpha -and $before.ColorKey -eq $after.ColorKey -and $before.Flags -eq $after.Flags))) 'original layer restored' $after
    Assert-Smoke ($original.Equals($bounds)) 'original placement restored' $bounds
    Assert-Smoke ([TransContainerChecks]::GetMenu($target) -eq $menu) 'original menu handle preserved'
    Test-Counter 3
}
