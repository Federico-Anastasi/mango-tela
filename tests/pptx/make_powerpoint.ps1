# Writes tests/pptx/powerpoint.pptx with PowerPoint itself, driven through COM and without a window: a master and a
# layout with decorations, placeholders, bullets in three levels, notes, a table, a group, a freeform and a picture.
# Names, texts and figures are invented. Run: pwsh -File tests/pptx/make_powerpoint.ps1

param([string]$Out = (Join-Path $PSScriptRoot 'powerpoint.pptx'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Rgb([int]$r, [int]$g, [int]$b) { return $r + 256 * $g + 65536 * $b }

$picture = Join-Path ([System.IO.Path]::GetTempPath()) 'tela-fixture-picture.png'
$bitmap = New-Object System.Drawing.Bitmap 240, 160
$g = [System.Drawing.Graphics]::FromImage($bitmap)
$g.Clear([System.Drawing.Color]::FromArgb(244, 232, 210))
$g.FillEllipse((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(200, 80, 40))), 20, 20, 120, 120)
$g.FillRectangle((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(40, 90, 120))), 150, 30, 70, 100)
$g.Dispose()
$bitmap.Save($picture, [System.Drawing.Imaging.ImageFormat]::Png)
$bitmap.Dispose()

$before = @(Get-Process POWERPNT -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
$app = New-Object -ComObject PowerPoint.Application
$mine = @(Get-Process POWERPNT -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.Id } | ForEach-Object { $_.Id })
try {
    $pres = $app.Presentations.Add(0)
    $pres.PageSetup.SlideWidth = 960
    $pres.PageSetup.SlideHeight = 540

    $master = $pres.SlideMaster
    $scheme = $master.Theme.ThemeColorScheme
    $scheme.Colors(5).RGB = Rgb 0x1B 0x6A 0x6F
    $scheme.Colors(6).RGB = Rgb 0xD9 0x7B 0x29
    $scheme.Colors(2).RGB = Rgb 0xFA 0xF6 0xEE
    $master.Theme.ThemeFontScheme.MajorFont(1).Name = 'Georgia'
    $master.Theme.ThemeFontScheme.MinorFont(1).Name = 'Segoe UI'
    $master.Background.Fill.Solid()
    $master.Background.Fill.ForeColor.ObjectThemeColor = 14

    $bar = $master.Shapes.AddShape(1, 0, 500, 960, 40)
    $bar.Fill.ForeColor.ObjectThemeColor = 5
    $bar.Line.Visible = 0
    $bar.Name = 'Footer bar'
    $logo = $master.Shapes.AddTextbox(1, 40, 506, 300, 28)
    $logo.TextFrame.TextRange.Text = 'Harbour Lights'
    $logo.TextFrame.TextRange.Font.Size = 14
    $logo.TextFrame.TextRange.Font.Bold = -1
    $logo.TextFrame.TextRange.Font.Color.RGB = Rgb 255 255 255

    $content = $master.CustomLayouts.Item(2)
    $stripe = $content.Shapes.AddShape(1, 0, 0, 14, 500)
    $stripe.Fill.ForeColor.ObjectThemeColor = 6
    $stripe.Line.Visible = 0

    $s1 = $pres.Slides.AddSlide(1, $master.CustomLayouts.Item(1))
    $s1.Shapes.Item(1).TextFrame.TextRange.Text = 'Harbour Lights Quarterly'
    $s1.Shapes.Item(2).TextFrame.TextRange.Text = 'Operations review, third quarter'
    $s1.NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text = "Welcome everyone.`rStart with the fleet numbers."

    $s2 = $pres.Slides.AddSlide(2, $content)
    $s2.Shapes.Item(1).TextFrame.TextRange.Text = 'What changed'
    $body = $s2.Shapes.Item(2).TextFrame.TextRange
    $body.Text = "Ferries run every ten minutes`rNew timetable from March`rLate trips fell to one in fifty`rTwo harbours added"
    $body.Paragraphs(2).IndentLevel = 2
    $body.Paragraphs(3).IndentLevel = 3
    $body.Paragraphs(4).ParagraphFormat.Bullet.Type = 2
    $s2.NotesPage.Shapes.Placeholders.Item(2).TextFrame.TextRange.Text = 'Mention the second harbour.'
    $s2.HeadersFooters.SlideNumber.Visible = -1

    $s3 = $pres.Slides.AddSlide(3, $master.CustomLayouts.Item(7))
    $t = $s3.Shapes.AddTable(3, 3, 40, 40, 480, 130)
    $rows = @(@('Route', 'Trips', 'Late'), @('North pier', '120', '4'), @('Old town', '96', '1'))
    for ($r = 1; $r -le 3; $r++) { for ($c = 1; $c -le 3; $c++) { $t.Table.Cell($r, $c).Shape.TextFrame.TextRange.Text = $rows[$r - 1][$c - 1] } }
    $t.Table.Columns.Item(1).Width = 240
    $t.Table.Columns.Item(2).Width = 120
    $t.Table.Columns.Item(3).Width = 120
    $a = $s3.Shapes.AddShape(1, 600, 60, 90, 90)
    $a.Fill.ForeColor.RGB = Rgb 0xD9 0x53 0x4F
    $b = $s3.Shapes.AddShape(9, 650, 110, 90, 90)
    $b.Fill.ForeColor.RGB = Rgb 0x5B 0xC0 0xDE
    $group = $s3.Shapes.Range(@($a.Name, $b.Name)).Group()
    $group.Rotation = 10
    $s3.Shapes.AddPicture($picture, 0, -1, 40, 220, 180, 120) | Out-Null
    $f = $s3.Shapes.BuildFreeform(0, 300, 340)
    $f.AddNodes(0, 0, 400, 220)
    $f.AddNodes(0, 0, 480, 340)
    $free = $f.ConvertToShape()
    $free.Fill.ForeColor.RGB = Rgb 0xF4 0xB1 0x83
    $free.Line.ForeColor.RGB = Rgb 0x7F 0x3B 0x08
    $free.Line.Weight = 3
    $box = $s3.Shapes.AddTextbox(1, 520, 260, 380, 120)
    $box.TextFrame.TextRange.Text = "Boarding opens thirty minutes before departure.`rTickets are checked at the pier."
    $box.TextFrame.TextRange.Font.Size = 20
    $box.TextFrame.TextRange.ParagraphFormat.SpaceAfter = 12
    $box.TextFrame.TextRange.Paragraphs(1).Font.Bold = -1
    $box.Line.ForeColor.RGB = Rgb 0x1B 0x6A 0x6F
    $box.Line.DashStyle = 4

    if (Test-Path $Out) { Remove-Item $Out }
    $pres.SaveAs($Out, 24)
    $pres.Close()
    # PowerPoint writes the Office user's name as author on every save: the file keeps an invented one instead.
    Add-Type -AssemblyName System.IO.Compression
    $zip = [System.IO.Compression.ZipFile]::Open($Out, 'Update')
    $entry = $zip.GetEntry('docProps/core.xml')
    $reader = New-Object System.IO.StreamReader $entry.Open()
    $xml = $reader.ReadToEnd()
    $reader.Close()
    $xml = $xml -replace '<dc:creator>[^<]*</dc:creator>', '<dc:creator>Tela tests</dc:creator>' -replace '<cp:lastModifiedBy>[^<]*</cp:lastModifiedBy>', '<cp:lastModifiedBy>Tela tests</cp:lastModifiedBy>'
    $entry.Delete()
    $writer = New-Object System.IO.StreamWriter ($zip.CreateEntry('docProps/core.xml').Open())
    $writer.Write($xml)
    $writer.Close()
    $zip.Dispose()
}
finally {
    # PowerPoint may already be running for someone else: quit it only when this script started it.
    if ($mine.Count -gt 0) {
        try { $app.Quit() } catch {}
        Start-Sleep -Seconds 2
        foreach ($id in $mine) { if (Get-Process -Id $id -ErrorAction SilentlyContinue) { Stop-Process -Id $id -Force } }
    }
    Remove-Item $picture -ErrorAction SilentlyContinue
}
