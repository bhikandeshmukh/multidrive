"""MultiDrive logo: an orange tile (the app's accent family) with a white
drive whose two lights are Hugging Face yellow and Telegram blue.

Writes every icon from one drawing:
    assets/logo.svg, assets/logo-256.png, assets/logo-1024.png
    crates/app/res/multidrive.ico                  (desktop app, tray, installer)
    explorer/crates/rf-app/assets/rustyfiles.ico   (MultiDrive Explorer window)
    explorer/crates/rf-app/assets/rustyfiles.svg, rustyfiles-small.svg
    explorer/crates/rf-app/assets/rustyfiles-wordmark.svg ("MultiDrive", letters as outlines)
    apps/mobile/android/... launcher icons (legacy + adaptive), apps/mobile/assets/logo.png

    python3 tools/brand/make_logo.py      (needs cairosvg, pillow, fonttools, uharfbuzz)
"""
import io
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]

ORANGE_HI, ORANGE, ORANGE_LO = "#FF9A5C", "#FF6A1A", "#E2500A"
HF, TG = "#FFD21E", "#2AABEE"


def drive(small: bool) -> str:
    """The white drive, in a 1024 box."""
    led_r = 44 if small else 32
    slot = "" if small else '<rect x="300" y="586" width="210" height="30" rx="15" fill="#FFC6A6"/>'
    grow = ' transform="translate(512 516) scale(1.18) translate(-512 -516)"' if small else ""
    return f"""<g{grow}>
  <ellipse cx="512" cy="700" rx="300" ry="34" fill="#7A2600" opacity="0.22"/>
  <rect x="222" y="356" width="580" height="320" rx="72" fill="#FFFFFF"/>
  <path d="M222 512 h580 v92 a72 72 0 0 1 -72 72 h-436 a72 72 0 0 1 -72 -72 z" fill="#FFE6D8"/>
  <rect x="222" y="508" width="580" height="10" fill="#FFB283"/>
  {slot}
  <circle cx="{640 if not small else 600}" cy="{601 if not small else 596}" r="{led_r}" fill="{HF}"/>
  <circle cx="{722 if not small else 712}" cy="{601 if not small else 596}" r="{led_r}" fill="{TG}"/></g>"""


def svg(small: bool = False, tile: bool = True, pad: int = 64) -> str:
    size = 1024 - 2 * pad
    radius = size * 0.232
    back = (
        f"""
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="{ORANGE_HI}"/><stop offset="0.5" stop-color="{ORANGE}"/><stop offset="1" stop-color="{ORANGE_LO}"/>
    </linearGradient>
    <linearGradient id="h" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.22"/><stop offset="0.5" stop-color="#FFFFFF" stop-opacity="0"/>
    </linearGradient>
  </defs>
  <rect x="{pad}" y="{pad}" width="{size}" height="{size}" rx="{radius:.0f}" fill="url(#g)"/>
  <rect x="{pad}" y="{pad}" width="{size}" height="{size}" rx="{radius:.0f}" fill="url(#h)"/>"""
        if tile
        else ""
    )
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">{back}{drive(small)}\n</svg>\n'


def png(svg_text: str, px: int) -> Image.Image:
    data = cairosvg.svg2png(bytestring=svg_text.encode(), output_width=px, output_height=px)
    return Image.open(io.BytesIO(data)).convert("RGBA")


def ico(path: Path):
    sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
    imgs = [png(svg(small=s <= 48, pad=24 if s <= 32 else 48), s) for s in sizes]
    path.parent.mkdir(parents=True, exist_ok=True)
    imgs[-1].save(path, format="ICO", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])


def wordmark(path: Path):
    """Logo + "Multi" (ink) + "Drive" (orange), letters as outlines."""
    import uharfbuzz as hb
    from fontTools.pens.svgPathPen import SVGPathPen
    from fontTools.pens.transformPen import TransformPen
    from fontTools.ttLib import TTFont

    font_path = ROOT / "explorer/crates/rf-app/assets/fonts/BricolageGrotesque96pt-SemiBold.otf"
    data = font_path.read_bytes()
    tt = TTFont(font_path)
    glyphs = tt.getGlyphSet()
    order = tt.getGlyphOrder()
    upem = tt["head"].unitsPerEm
    text_size, gap, logo = 640.0, 110.0, 1000.0
    scale = text_size / upem
    face = hb.Face(data)
    font = hb.Font(face)
    paths = []
    x = logo + gap
    baseline = 760.0
    for word, color in (("Multi", "#f2f0ec"), ("Drive", ORANGE)):
        buf = hb.Buffer()
        buf.add_str(word)
        buf.guess_segment_properties()
        hb.shape(font, buf, {"kern": True, "liga": True})
        for info, pos in zip(buf.glyph_infos, buf.glyph_positions):
            pen = SVGPathPen(glyphs)
            tp = TransformPen(pen, (scale, 0, 0, -scale, x + pos.x_offset * scale, baseline - pos.y_offset * scale))
            glyphs[order[info.codepoint]].draw(tp)
            d = pen.getCommands()
            if d:
                paths.append(f'<path fill="{color}" d="{d}"/>')
            x += pos.x_advance * scale - 0.02 * text_size
    width = x + 20
    inner = svg().split(">", 1)[1].rsplit("</svg>", 1)[0]
    out = (
        "<!-- MultiDrive wordmark: logo + name as outlines (Bricolage Grotesque, SIL OFL 1.1). Made by tools/brand/make_logo.py -->\n"
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.1f} 1000">\n'
        f'<svg x="0" y="0" width="1000" height="1000" viewBox="0 0 1024 1024">{inner}</svg>\n'
        + "\n".join(paths)
        + "\n</svg>\n"
    )
    path.write_text(out)


def android():
    res = ROOT / "apps/mobile/android/app/src/main/res"
    for d, n in {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}.items():
        png(svg(small=n <= 72, pad=40), n).save(res / f"mipmap-{d}/ic_launcher.png")
        # adaptive foreground: the drive alone in the 66% safe zone of a 108 dp canvas
        fg = Image.new("RGBA", (n * 108 // 48, n * 108 // 48), (0, 0, 0, 0))
        g = png(svg(small=n <= 72, tile=False), int(fg.width * 0.62))
        fg.paste(g, ((fg.width - g.width) // 2, (fg.height - g.height) // 2), g)
        fg.save(res / f"mipmap-{d}/ic_launcher_foreground.png")
    (res / "mipmap-anydpi-v26").mkdir(exist_ok=True)
    (res / "mipmap-anydpi-v26/ic_launcher.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n'
        '    <background android:drawable="@drawable/ic_launcher_background"/>\n'
        '    <foreground android:drawable="@mipmap/ic_launcher_foreground"/>\n'
        '    <monochrome android:drawable="@mipmap/ic_launcher_foreground"/>\n'
        "</adaptive-icon>\n"
    )
    (res / "drawable/ic_launcher_background.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        '<shape xmlns:android="http://schemas.android.com/apk/res/android" android:shape="rectangle">\n'
        f'    <gradient android:angle="315" android:startColor="{ORANGE_HI}" android:centerColor="{ORANGE}" android:endColor="{ORANGE_LO}"/>\n'
        "</shape>\n"
    )
    (ROOT / "apps/mobile/assets").mkdir(exist_ok=True)
    png(svg(), 512).save(ROOT / "apps/mobile/assets/logo.png")


def main():
    master = svg()
    (ROOT / "assets/logo.svg").write_text(master)
    png(master, 256).save(ROOT / "assets/logo-256.png")
    png(master, 1024).save(ROOT / "assets/logo-1024.png")
    ico(ROOT / "crates/app/res/multidrive.ico")
    ex = ROOT / "explorer/crates/rf-app/assets"
    ico(ex / "rustyfiles.ico")
    (ex / "rustyfiles.svg").write_text("<!-- MultiDrive logo (tools/brand/make_logo.py) -->\n" + master)
    (ex / "rustyfiles-small.svg").write_text("<!-- MultiDrive logo, small sizes -->\n" + svg(small=True, pad=24))
    png(master, 512).save(ex / "rustyfiles.png")
    wordmark(ex / "rustyfiles-wordmark.svg")
    android()
    png(master, 256).save(ROOT / "crates/app/res/logo-256.png")
    print("done")


if __name__ == "__main__":
    main()
