# Draws assets/wjump.ico: a yellow hint badge with a "w". Only needed after changing the design.
Add-Type -AssemblyName System.Drawing
$images = foreach ($size in 16, 20, 24, 32, 48, 256) {
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'
    $r = [single]($size * 0.36); $w = $size - 1; $top = [single]($size * 0.06); $h = $w - 2 * $top
    $shape = [Drawing.Drawing2D.GraphicsPath]::new()
    $shape.AddArc(0, $top, $r, $r, 180, 90); $shape.AddArc($w - $r, $top, $r, $r, 270, 90)
    $shape.AddArc($w - $r, $top + $h - $r, $r, $r, 0, 90); $shape.AddArc(0, $top + $h - $r, $r, $r, 90, 90)
    $shape.CloseFigure()
    $g.FillPath([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(0xFF, 0xDD, 0x57)), $shape)
    $font = [Drawing.Font]::new('Segoe UI', [single]($size * 0.82), [Drawing.FontStyle]::Bold, [Drawing.GraphicsUnit]::Pixel)
    $format = [Drawing.StringFormat]@{ Alignment = 'Center'; LineAlignment = 'Center'; FormatFlags = 'NoWrap, NoClip' }
    $area = [Drawing.RectangleF]::new(-$size, -$size * 0.09, 3 * $size, $size)
    $g.DrawString('w', $font, [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(0x14, 0x14, 0x14)), $area, $format)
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
