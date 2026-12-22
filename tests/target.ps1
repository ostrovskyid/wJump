# Test window: appends every interaction it receives to $Out.
param([string]$Out, [switch]$Empty)
Add-Type -AssemblyName System.Windows.Forms
function Note($text) { Add-Content -LiteralPath $Out -Value $text }
$form = [Windows.Forms.Form]@{ Text = 'wJump test target'; Width = 420; Height = 320; StartPosition = 'CenterScreen'; TopMost = $true }
$menu = [Windows.Forms.MenuStrip]::new()
$file = [Windows.Forms.ToolStripMenuItem]::new('FileMenu')
$open = [Windows.Forms.ToolStripMenuItem]::new('OpenItem')
$open.add_Click({ Note 'menu:OpenItem' })
$file.add_DropDownOpened({ Note 'menu:opened' })
[void]$file.DropDownItems.Add($open)
[void]$menu.Items.Add($file)
$text = [Windows.Forms.TextBox]@{ Left = 20; Top = 40; Width = 200; AccessibleName = 'Editor' }
$text.add_TextChanged({ Note "text:$($text.Text)" })
$button = [Windows.Forms.Button]@{ Text = 'Alpha'; Left = 20; Top = 80; Width = 120; Height = 30 }
$button.add_Click({ Note 'click:Alpha' })
$list = [Windows.Forms.ListBox]@{ Left = 20; Top = 130; Width = 200; Height = 100 }
[void]$list.Items.AddRange(@('One', 'Two', 'Three'))
$list.add_MouseDoubleClick({ Note "double:$($list.Items[$list.IndexFromPoint($_.Location)])" })
$list.add_MouseUp({ if ($_.Button -eq 'Right') { Note "right:$($list.Items[$list.IndexFromPoint($_.Location)])" } })
if ($Empty) {
    $form.FormBorderStyle = 'None'
} else {
    $form.MainMenuStrip = $menu
    $form.Controls.AddRange(@($text, $button, $list, $menu))
}
$form.add_Shown({ $form.Activate(); [void]$text.Focus(); Note "hwnd:$($form.Handle)" })
[void]$form.ShowDialog()
