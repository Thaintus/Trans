param(
    [Parameter(Mandatory = $true)] [string] $Title,
    [switch] $Counter,
    [switch] $NativeMenu,
    [switch] $NoRedirection
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
if ($NoRedirection) {
    Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System.Windows.Forms;
public sealed class TransNoRedirectionForm : Form {
    protected override CreateParams CreateParams {
        get {
            var cp = base.CreateParams;
            cp.ExStyle |= 0x00200000;
            return cp;
        }
    }
}
'@
    $form = [TransNoRedirectionForm]::new()
} else {
    $form = [Windows.Forms.Form]::new()
}
$form.Text = $Title
$form.ClientSize = [Drawing.Size]::new(320, 180)
$form.StartPosition = [Windows.Forms.FormStartPosition]::Manual
$form.Location = [Drawing.Point]::new(80, 80)
$form.BackColor = [Drawing.Color]::White
$form.ShowInTaskbar = $true
$form.TopMost = $false
$label = [Windows.Forms.Label]::new()
$label.Dock = [Windows.Forms.DockStyle]::Fill
$label.TextAlign = [Drawing.ContentAlignment]::MiddleCenter
$label.Text = 'Synthetic Trans transparency test window'
$form.Controls.Add($label)
if ($Counter) {
    $button = [Windows.Forms.Button]::new()
    $button.Text = 'Count 0'
    $button.Dock = [Windows.Forms.DockStyle]::Bottom
    $button.Tag = 0
    $button.Add_Click({
        $this.Tag = [int]$this.Tag + 1
        $this.Text = 'Count ' + $this.Tag
    })
    $form.Controls.Add($button)
}
if ($NativeMenu) {
    $menu = [Windows.Forms.MainMenu]::new()
    [void]$menu.MenuItems.Add('File')
    [void]$menu.MenuItems.Add('Edit')
    $form.Menu = $menu
}
try { [Windows.Forms.Application]::Run($form) }
finally { $form.Dispose() }
