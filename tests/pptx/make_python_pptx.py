"""Writes tests/pptx/python-pptx.pptx: a small foreign deck made with python-pptx, for the importer's tests.

Run with `python -I tests/pptx/make_python_pptx.py`. Names, texts and figures are invented.
"""

import io
import pathlib

from lxml import etree
from PIL import Image, ImageDraw
from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.enum.dml import MSO_THEME_COLOR
from pptx.chart.data import CategoryChartData
from pptx.enum.chart import XL_CHART_TYPE
from pptx.enum.shapes import MSO_CONNECTOR, MSO_SHAPE
from pptx.enum.text import MSO_ANCHOR, PP_ALIGN
from pptx.util import Inches, Pt

HERE = pathlib.Path(__file__).parent
NS = {"a": "http://schemas.openxmlformats.org/drawingml/2006/main"}


def picture() -> io.BytesIO:
    image = Image.new("RGB", (240, 160), (244, 232, 210))
    draw = ImageDraw.Draw(image)
    draw.ellipse((20, 20, 140, 140), fill=(200, 80, 40))
    draw.rectangle((150, 30, 220, 130), fill=(40, 90, 120))
    out = io.BytesIO()
    image.save(out, "PNG")
    out.seek(0)
    return out


def run(paragraph, text, size=None, bold=None, italic=None, color=None, underline=None):
    r = paragraph.add_run()
    r.text = text
    if size:
        r.font.size = Pt(size)
    if bold is not None:
        r.font.bold = bold
    if italic is not None:
        r.font.italic = italic
    if underline is not None:
        r.font.underline = underline
    if color:
        r.font.color.rgb = RGBColor.from_string(color)
    return r


prs = Presentation()

# 1: title slide with placeholders and notes.
s = prs.slides.add_slide(prs.slide_layouts[0])
s.shapes.title.text = "Harbour Lights Quarterly"
s.placeholders[1].text = "Operations review, third quarter"
s.notes_slide.notes_text_frame.text = "Welcome everyone.\nStart with the fleet numbers."

# 2: title and content with bullets in two levels, plus a text box with runs.
s = prs.slides.add_slide(prs.slide_layouts[1])
s.shapes.title.text = "What changed"
body = s.placeholders[1].text_frame
body.text = "Ferries run every ten minutes"
p = body.add_paragraph()
p.text = "New timetable from March"
p.level = 1
p = body.add_paragraph()
p.text = "Two harbours added"
box = s.shapes.add_textbox(Inches(1), Inches(5.5), Inches(8), Inches(1.2))
tf = box.text_frame
tf.word_wrap = True
p = tf.paragraphs[0]
run(p, "Passengers rose ", size=24)
run(p, "twelve percent", size=24, bold=True, color="C0392B")
run(p, " over last year, ", size=24)
run(p, "a record.", size=24, italic=True, underline=True)
s.notes_slide.notes_text_frame.text = "Mention the second harbour."

# 3: blank slide with shapes: fill, rounded corners, ellipse, line, rotation, gradient, shadow, a rotated text box.
s = prs.slides.add_slide(prs.slide_layouts[6])
r = s.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(0.5), Inches(0.5), Inches(3), Inches(1.5))
r.fill.solid()
r.fill.fore_color.rgb = RGBColor(0x1F, 0x4E, 0x79)
r.line.fill.background()
r.text_frame.text = "Blue box"
rr = s.shapes.add_shape(MSO_SHAPE.ROUNDED_RECTANGLE, Inches(4), Inches(0.5), Inches(3), Inches(1.5))
rr.fill.solid()
rr.fill.fore_color.rgb = RGBColor(0xF4, 0xB1, 0x83)
rr.line.color.rgb = RGBColor(0x7F, 0x3B, 0x08)
rr.line.width = Pt(3)
rr.text_frame.text = "Rounded"
rr.text_frame.paragraphs[0].alignment = PP_ALIGN.CENTER
rr.text_frame.vertical_anchor = MSO_ANCHOR.MIDDLE
rr.text_frame.paragraphs[0].runs[0].font.color.rgb = RGBColor(0, 0, 0)
e = s.shapes.add_shape(MSO_SHAPE.OVAL, Inches(0.5), Inches(2.5), Inches(2), Inches(2))
e.fill.solid()
e.fill.fore_color.theme_color = MSO_THEME_COLOR.ACCENT_2
e.line.fill.background()
ln = s.shapes.add_connector(MSO_CONNECTOR.STRAIGHT, Inches(3), Inches(3), Inches(7), Inches(4))
ln.line.color.rgb = RGBColor(0x33, 0x33, 0x33)
ln.line.width = Pt(4)
rot = s.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(7.5), Inches(2.5), Inches(1.5), Inches(1))
rot.rotation = 30
rot.fill.solid()
rot.fill.fore_color.rgb = RGBColor(0x2E, 0x8B, 0x57)
rot.line.fill.background()
g = s.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(0.5), Inches(5), Inches(4), Inches(1.5))
g.line.fill.background()
spPr = g._element.spPr
for child in spPr.findall("a:solidFill", NS):
    spPr.remove(child)
grad = etree.fromstring(
    '<a:gradFill xmlns:a="%s" rotWithShape="1"><a:gsLst>'
    '<a:gs pos="0"><a:srgbClr val="FF8800"/></a:gs><a:gs pos="100000"><a:srgbClr val="880088"/></a:gs>'
    '</a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>' % NS["a"]
)
spPr.insert(list(spPr).index(spPr.find("a:prstGeom", NS)) + 1, grad)
shadow = etree.fromstring(
    '<a:effectLst xmlns:a="%s"><a:outerShdw blurRad="190500" dist="76200" dir="5400000" algn="t" rotWithShape="0">'
    '<a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>' % NS["a"]
)
spPr.append(shadow)
t = s.shapes.add_textbox(Inches(5), Inches(5), Inches(3.5), Inches(0.8))
t.rotation = -15
t.text_frame.text = "Tilted note"
t.text_frame.paragraphs[0].runs[0].font.size = Pt(28)

# 4: a table, a picture and a group.
s = prs.slides.add_slide(prs.slide_layouts[6])
gf = s.shapes.add_table(3, 3, Inches(0.5), Inches(0.5), Inches(6), Inches(2))
tbl = gf.table
tbl.columns[0].width = Inches(3)
tbl.columns[1].width = Inches(1.5)
tbl.columns[2].width = Inches(1.5)
for i, row in enumerate([["Route", "Trips", "Late"], ["North pier", "120", "4"], ["Old town", "96", "1"]]):
    for j, text in enumerate(row):
        tbl.cell(i, j).text = text
        tbl.cell(i, j).text_frame.paragraphs[0].runs[0].font.size = Pt(18)
        if j > 0:
            tbl.cell(i, j).text_frame.paragraphs[0].alignment = PP_ALIGN.RIGHT
pic = s.shapes.add_picture(picture(), Inches(0.5), Inches(3.5), Inches(3), Inches(2))
cropped = s.shapes.add_picture(picture(), Inches(4), Inches(3.5), Inches(2), Inches(2))
cropped.crop_left = 0.1
cropped.crop_right = 0.3
grp = s.shapes.add_group_shape()
a = grp.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(7), Inches(3.5), Inches(1.2), Inches(1.2))
a.fill.solid()
a.fill.fore_color.rgb = RGBColor(0xD9, 0x53, 0x4F)
b = grp.shapes.add_shape(MSO_SHAPE.OVAL, Inches(7.8), Inches(4.3), Inches(1.2), Inches(1.2))
b.fill.solid()
b.fill.fore_color.rgb = RGBColor(0x5B, 0xC0, 0xDE)

# 5: shapes in theme colours with brightness, and a slide background.
s = prs.slides.add_slide(prs.slide_layouts[6])
s.background.fill.solid()
s.background.fill.fore_color.rgb = RGBColor(0xF7, 0xF3, 0xEA)
for i, (theme, brightness) in enumerate([(MSO_THEME_COLOR.ACCENT_1, 0), (MSO_THEME_COLOR.ACCENT_1, 0.6), (MSO_THEME_COLOR.ACCENT_3, -0.25)]):
    sw = s.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(0.5 + 2.5 * i), Inches(1), Inches(2), Inches(2))
    sw.fill.solid()
    sw.fill.fore_color.theme_color = theme
    sw.fill.fore_color.brightness = brightness
    sw.line.fill.background()
    sw.text_frame.text = "Swatch %d" % (i + 1)

# 6: a chart, text anchored at the bottom, centred text that does not wrap, mixed sizes, rules and a numbered list.
s = prs.slides.add_slide(prs.slide_layouts[6])
data = CategoryChartData()
data.categories = ["North", "Old town", "Quay"]
data.add_series("Trips", (120, 96, 64))
s.shapes.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, Inches(0.5), Inches(0.5), Inches(4.5), Inches(3), data)
low = s.shapes.add_textbox(Inches(5.5), Inches(0.5), Inches(4), Inches(3))
low.fill.solid()
low.fill.fore_color.rgb = RGBColor(0xEE, 0xE8, 0xDD)
low.text_frame.word_wrap = True
low.text_frame.vertical_anchor = MSO_ANCHOR.BOTTOM
low.text_frame.text = "Bottom anchored"
run(low.text_frame.add_paragraph(), "Right aligned, 14 pt", size=14).font.bold = True
low.text_frame.paragraphs[1].alignment = PP_ALIGN.RIGHT
label = s.shapes.add_textbox(Inches(0.5), Inches(4), Inches(4), Inches(0.6))
label.text_frame.word_wrap = False
label.text_frame.paragraphs[0].alignment = PP_ALIGN.CENTER
run(label.text_frame.paragraphs[0], "Centred label", size=22)
steps = s.shapes.add_textbox(Inches(5.5), Inches(4), Inches(4), Inches(2))
steps.text_frame.word_wrap = True
for i, step in enumerate(["Board at the pier", "Show the ticket", "Find a seat"]):
    p = steps.text_frame.paragraphs[0] if i == 0 else steps.text_frame.add_paragraph()
    run(p, step, size=20)
    pPr = p._p.get_or_add_pPr()
    pPr.set("marL", "342900")
    pPr.set("indent", "-342900")
    pPr.append(etree.fromstring('<a:buFont xmlns:a="%s" typeface="+mj-lt"/>' % NS["a"]))
    pPr.append(etree.fromstring('<a:buAutoNum xmlns:a="%s" type="arabicPeriod"/>' % NS["a"]))
for kind, args in [(MSO_CONNECTOR.STRAIGHT, (0.5, 5.2, 4.5, 5.2)), (MSO_CONNECTOR.STRAIGHT, (0.5, 5.4, 0.5, 6.8))]:
    c = s.shapes.add_connector(kind, *[Inches(v) for v in args])
    c.line.color.rgb = RGBColor(0x1F, 0x4E, 0x79)
    c.line.width = Pt(2)

prs.save(HERE / "python-pptx.pptx")
