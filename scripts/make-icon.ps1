# Draws Duetport's icon (two overlapping discs) and writes assets/icon.ico with PNG entries.
# Run from the repo root: powershell -File scripts/make-icon.ps1
Add-Type -AssemblyName System.Drawing
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = foreach ($s in $sizes) {
  $bmp = New-Object System.Drawing.Bitmap $s, $s
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = 'AntiAlias'
  $g.Clear([System.Drawing.Color]::Transparent)
  $r = $s * 0.36; $cy = $s / 2; $c1 = $s * 0.36; $c2 = $s * 0.64
  $blue = [System.Drawing.Color]::FromArgb(255, 0x7c, 0x9c, 0xff)
  $coral = [System.Drawing.Color]::FromArgb(255, 0xff, 0x8a, 0x65)
  $lens = [System.Drawing.Color]::FromArgb(255, 0xf4, 0xf1, 0xee)
  $p1 = New-Object System.Drawing.Drawing2D.GraphicsPath; $p1.AddEllipse($c1 - $r, $cy - $r, 2 * $r, 2 * $r)
  $p2 = New-Object System.Drawing.Drawing2D.GraphicsPath; $p2.AddEllipse($c2 - $r, $cy - $r, 2 * $r, 2 * $r)
  $g.FillPath((New-Object System.Drawing.SolidBrush $blue), $p1)
  $g.FillPath((New-Object System.Drawing.SolidBrush $coral), $p2)
  $region = New-Object System.Drawing.Region $p1
  $region.Intersect($p2)
  $g.FillRegion((New-Object System.Drawing.SolidBrush $lens), $region)
  $g.Dispose()
  $ms = New-Object System.IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  ,$ms.ToArray()
}
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($k = 0; $k -lt $sizes.Count; $k++) {
  $s = $sizes[$k]; $len = $pngs[$k].Length
  $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256)); $w.Write([byte]0); $w.Write([byte]0)
  $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]$len); $w.Write([uint32]$offset)
  $offset += $len
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path (Get-Location) 'assets\icon.ico'), $out.ToArray())
# A 256 px PNG for the README.
[System.IO.File]::WriteAllBytes((Join-Path (Get-Location) 'assets\icon-256.png'), $pngs[-1])
