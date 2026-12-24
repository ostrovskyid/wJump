# Shows a silent notification with two buttons, for e2e.ps1. Needs Windows PowerShell (powershell.exe).
$null=[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]
$null=[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom,ContentType=WindowsRuntime]
$x=[Windows.Data.Xml.Dom.XmlDocument]::new()
$x.LoadXml('<toast duration="long"><visual><binding template="ToastGeneric"><text>wJump test</text><text>Only a test, it goes away by itself</text></binding></visual><actions><action content="Snooze" arguments="a" activationType="background"/><action content="Dismiss" arguments="b" activationType="background"/></actions><audio silent="true"/></toast>')
$t=[Windows.UI.Notifications.ToastNotification]::new($x); $t.Tag='wjump'; $t.Group='wjump'; $t.ExpirationTime=[DateTimeOffset]::Now.AddMinutes(1)
$n=[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe')
$n.Show($t)
