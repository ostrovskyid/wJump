# Test window: appends every interaction it receives to $Out.
param([string]$Out, [switch]$Empty, [switch]$Painted, [switch]$Words, [switch]$Page, [switch]$TwoAreas, [switch]$Secret, [switch]$Icon, [string]$Title = 'wJump test target', [string]$First = 'Alpha')
Add-Type -AssemblyName System.Windows.Forms
if ($env:WJUMP_SHARP) { [void][Windows.Forms.Application]::SetHighDpiMode('PerMonitorV2') }
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Windows.Forms.Primitives, System.ComponentModel.Primitives @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
public class CommandLog : IMessageFilter {
    public string Path;
    [DllImport("user32.dll")] public static extern IntPtr CreateMenu();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool AppendMenu(IntPtr menu, uint flags, UIntPtr id, string text);
    [DllImport("user32.dll")] public static extern bool SetMenu(IntPtr window, IntPtr menu);
    public bool PreFilterMessage(ref Message m) {
        if (m.Msg == 0x111) File.AppendAllText(Path, "command:" + m.WParam.ToInt64() + "\r\n");
        return false;
    }
}
'@
function Note($text) { Add-Content -LiteralPath $Out -Value $text }
$form = [Windows.Forms.Form]@{ Text = $Title; Width = 420; Height = 320; StartPosition = 'CenterScreen'; TopMost = $true }
$menu = [Windows.Forms.MenuStrip]::new()
$file = [Windows.Forms.ToolStripMenuItem]::new('FileMenu')
$open = [Windows.Forms.ToolStripMenuItem]::new('OpenItem')
$open.add_Click({ Note 'menu:OpenItem' })
$file.add_DropDownOpened({ Note 'menu:opened' })
[void]$file.DropDownItems.Add($open)
[void]$menu.Items.Add($file)
$text = [Windows.Forms.TextBox]@{ Left = 20; Top = 40; Width = 200; AccessibleName = 'Editor' }
$text.UseSystemPasswordChar = $Secret
$text.add_TextChanged({ Note "text:$($text.Text)" })
$button = [Windows.Forms.Button]@{ Text = $First; Left = 20; Top = 80; Width = 120; Height = 30 }
$button.add_Click({ Note 'click:Alpha' })
$button.add_MouseEnter({ Note 'hover:Alpha' })
$button.add_MouseUp({ if ($_.Button -eq 'Middle') { Note 'middle:Alpha' } })
# A real drag, as from a file manager. It can be dropped on any of these windows.
$parcel = [Windows.Forms.Button]@{ Text = 'Parcel'; Left = 160; Top = 80; Width = 100; Height = 30 }
$parcel.add_MouseDown({ [void]$parcel.DoDragDrop('parcel', 'Copy') })
$form.AllowDrop = $true
$form.add_DragEnter({ $_.Effect = 'Copy' })
$form.add_DragDrop({ Note "dropped:$($_.Data.GetData('Text'))" })
$notes = [Windows.Forms.TextBox]@{ Left = 240; Top = 130; Width = 150; Height = 100; Multiline = $true; ScrollBars = 'Vertical'; ReadOnly = $true; TabStop = $false; Text = (1..60 -join "`r`n") }
$notes.add_MouseWheel({ Note "notes:$([Math]::Sign($_.Delta))" })
$context = [Windows.Forms.ContextMenuStrip]::new()
foreach ($name in 'First', 'Second') { $context.Items.Add($name).add_Click({ Note "context:$($this.Text)" }) }
$button.ContextMenuStrip = $context
if ($Icon) {
    $tray = [Windows.Forms.NotifyIcon]@{ Text = "$Title - 3 new"; Icon = [Drawing.SystemIcons]::Information; Visible = $true; ContextMenuStrip = $context }
    $tray.add_MouseClick({ if ($_.Button -eq 'Left') { Note 'icon' } })
    $form.add_FormClosed({ $tray.Dispose() })
}
$list = [Windows.Forms.ListBox]@{ Left = 20; Top = 130; Width = 200; Height = 100 }
[void]$list.Items.AddRange(@('One', 'Two', 'Three') + (4..40 | ForEach-Object { "Item$_" }))
$list.add_MouseDoubleClick({ Note "double:$($list.Items[$list.IndexFromPoint($_.Location)])" })
$list.add_MouseUp({ if ($_.Button -eq 'Right') { Note "right:$($list.Items[$list.IndexFromPoint($_.Location)])" } })
$list.add_MouseWheel({ Note "wheel:$([Math]::Sign($_.Delta))" })
$button.add_MouseUp({ if ([Math]::Abs($_.Y) -gt 60) { Note 'drag:Alpha' } })
if ($Painted) {
    $form.FormBorderStyle = 'None'
    $form.BackColor = 'White'
    $font = [Drawing.Font]::new('Segoe UI', 22)
    $form.add_Paint({ $_.Graphics.DrawString('Painted words', $font, [Drawing.Brushes]::Black, 60, 120) })
    $form.add_MouseDown({ Note "painted:$($_.X -gt 60 -and $_.Y -gt 100 -and $_.Y -lt 260)" })
} elseif ($Words) {
    $form.FormBorderStyle = 'None'
    $form.Width = 900 # a box that is too narrow for its text can show either end of it
    $form.BackColor = 'White'
    $line = [Windows.Forms.TextBox]@{ Text = 'first second third fourth'; Left = 20; Top = 100; Width = 860; BorderStyle = 'None'; Font = [Drawing.Font]::new('Segoe UI', 20) }
    $line.add_TextChanged({ Note "text:$($line.Text)" })
    $form.Controls.Add($line)
    $form.add_Shown({ $line.DeselectAll() })
} elseif ($Page) {
    $form.FormBorderStyle = 'None'; $form.BackColor = 'White'; $form.Width = 700; $form.Height = 420
    $lines = 'Alpha brown clock delta', 'eagle frost green house', '', 'Island jungle kettle', 'lemon mango north'
    $form.Controls.Add([Windows.Forms.TextBox]@{ Multiline = $true; ReadOnly = $true; BackColor = 'White'; TabStop = $false; Text = $lines -join "`r`n"; Left = 90; Top = 40; Width = 560; Height = 340; BorderStyle = 'None'; Font = [Drawing.Font]::new('Segoe UI', 20) })
} elseif ($Empty) {
    $form.FormBorderStyle = 'None'
} else {
    $form.MainMenuStrip = $menu
    $form.Controls.AddRange(@($text, $button, $parcel, $list, $menu) + $(if ($TwoAreas) { $notes }))
}
$form.add_Load({
    if ($Empty -or $Painted -or $Words -or $Page) { return }
    $bar = [CommandLog]::CreateMenu(); $sub = [CommandLog]::CreateMenu()
    [void][CommandLog]::AppendMenu($sub, 0, [UIntPtr]::new(4242), "&Hidden command`tCtrl+H")
    [void][CommandLog]::AppendMenu($bar, 0x10, [UIntPtr]::new([uint64]$sub.ToInt64()), '&Classic')
    [void][CommandLog]::SetMenu($form.Handle, $bar)
    [Windows.Forms.Application]::AddMessageFilter([CommandLog]@{ Path = $Out })
})
$form.add_Shown({ $form.Activate(); [void]$text.Focus(); Note "hwnd:$($form.Handle)" })
[void]$form.ShowDialog()
