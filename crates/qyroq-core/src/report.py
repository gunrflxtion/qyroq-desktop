"""Isolated PDF renderer. Accept plain text on stdin only."""
import os
import sys
from io import BytesIO
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen.canvas import Canvas
from reportlab.lib.utils import simpleSplit

font = os.path.join(os.environ["SystemRoot"], "Fonts", "segoeui.ttf") if sys.platform == "win32" else "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
pdfmetrics.registerFont(TTFont("Report", font))
output = BytesIO()
document = Canvas(output, pagesize=(595, 842), pageCompression=1)
document.setTitle("Qyroq")
y = 785


def wrap(paragraph):
    # Long source URLs may have no spaces. Keep every character on the page.
    for line in simpleSplit(paragraph, "Report", 11, 495) or [""]:
        start = 0
        width = 0
        for index, char in enumerate(line):
            advance = pdfmetrics.stringWidth(char, "Report", 11)
            if width + advance > 495:
                yield line[start:index]
                start = index
                width = 0
            width += advance
        yield line[start:]


for paragraph in sys.stdin.buffer.read().decode("utf-8").splitlines():
    for line in wrap(paragraph):
        if y < 55:
            document.showPage()
            y = 785
        document.setFont("Report", 11)
        document.drawString(50, y, line)
        y -= 16
document.save()
sys.stdout.buffer.write(output.getvalue())
