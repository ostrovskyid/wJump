# Draws assets/wjump.ico: a dark hint badge with a light "w". Only needed after changing the design.
Add-Type -AssemblyName System.Drawing
$images = foreach ($size in 16, 20, 24, 32, 48, 256) {
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'; $g.PixelOffsetMode = 'HighQuality'
    $line = [single][Math]::Max(1, [Math]::Round($size / 20)) # the border keeps it visible on a dark taskbar
    $r = [single]($size * 0.42); $near = $line / 2; $far = $size - $near - $r
    $shape = [Drawing.Drawing2D.GraphicsPath]::new()
    $shape.AddArc($near, $near, $r, $r, 180, 90); $shape.AddArc($far, $near, $r, $r, 270, 90)
    $shape.AddArc($far, $far, $r, $r, 0, 90); $shape.AddArc($near, $far, $r, $r, 90, 90)
    $shape.CloseFigure()
    $g.FillPath([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(0x2B, 0x30, 0x3B)), $shape)
    $g.DrawPath([Drawing.Pen]::new([Drawing.Color]::FromArgb(0x59, 0x62, 0x73), $line), $shape)
    $pen = [Drawing.Pen]::new([Drawing.Color]::FromArgb(0xD5, 0xDA, 0xE3), [single]($size * 0.11))
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
    $points = foreach ($p in (0.2, 0.31), (0.35, 0.7), (0.5, 0.38), (0.65, 0.7), (0.8, 0.31)) {
        [Drawing.PointF]::new($p[0] * $size, $p[1] * $size)
    }
    $g.DrawLines($pen, [Drawing.PointF[]]$points)
    $png = [IO.MemoryStream]::new(); $bitmap.Save($png, [Drawing.Imaging.ImageFormat]::Png)
    @{ Size = $size; Data = $png.ToArray() }
}
$file = [IO.MemoryStream]::new(); $out = [IO.BinaryWriter]::new($file)
$out.Write([uint16]0); $out.Write([uint16]1); $out.Write([uint16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($i in $images) {
    $side = [byte]($i.Size % 256) # 0 means 256
    $out.Write($side); $out.Write($side); $out.Write([uint16]0); $out.Write([uint16]1); $out.Write([uint16]32)
    $out.Write([uint32]$i.Data.Length); $out.Write([uint32]$offset); $offset += $i.Data.Length
}
foreach ($i in $images) { $out.Write([byte[]]$i.Data) }
[IO.File]::WriteAllBytes("$PSScriptRoot\wjump.ico", $file.ToArray())
