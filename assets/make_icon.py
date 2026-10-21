from PIL import Image, ImageDraw, ImageFilter
import math

S = 2048
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

gradient = Image.new("RGBA", (S, S))
top = (15, 23, 42)
bottom = (8, 13, 26)
for y in range(S):
    t = y / (S - 1)
    color = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
    ImageDraw.Draw(gradient).line([(0, y), (S, y)], fill=color)

glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(glow).ellipse((-S * 0.25, -S * 0.35, S * 0.72, S * 0.58), fill=(64, 110, 255, 90))
glow = glow.filter(ImageFilter.GaussianBlur(S * 0.10))

base = Image.alpha_composite(gradient, glow)

mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((0, 0, S - 1, S - 1), radius=460, fill=255)

tile = Image.new("RGBA", (S, S), (0, 0, 0, 0))
tile.paste(base, (0, 0), mask)

inner = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(inner).rounded_rectangle(
    (14, 14, S - 15, S - 15), radius=448, outline=(255, 255, 255, 26), width=6
)
tile = Image.alpha_composite(tile, inner)

stroke = int(S * 0.145)
pad = int(S * 0.235)
mark = Image.new("L", (S, S), 0)
md = ImageDraw.Draw(mark)
for x0, y0, x1, y1 in (
    (pad, pad, S - pad, S - pad),
    (S - pad, pad, pad, S - pad),
):
    md.line((x0, y0, x1, y1), fill=255, width=stroke)
    r = stroke / 2
    for cx, cy in ((x0, y0), (x1, y1)):
        md.ellipse((cx - r, cy - r, cx + r, cy + r), fill=255)

x_gradient = Image.new("RGBA", (S, S))
xd = ImageDraw.Draw(x_gradient)
for y in range(S):
    t = y / (S - 1)
    r = int(255 + (122 - 255) * t)
    g = int(255 + (196 - 255) * t)
    b = 255
    xd.line([(0, y), (S, y)], fill=(r, g, b, 255))

white = Image.new("RGBA", (S, S), (255, 255, 255, 255))
x = Image.composite(x_gradient, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mark)

shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ShadowDraw = ImageDraw.Draw(shadow)
ShadowDraw.bitmap((0, int(S * 0.018)), mark, fill=(0, 0, 0, 120))
shadow = shadow.filter(ImageFilter.GaussianBlur(S * 0.018))

tile = Image.alpha_composite(tile, shadow)
tile = Image.alpha_composite(tile, x)

final = tile.resize((1024, 1024), Image.LANCZOS)
final.save("assets/icon.png")
final.resize((256, 256), Image.LANCZOS).save("assets/icon_256.png")
sizes = [(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (24, 24), (16, 16)]
final.save("assets/icon.ico", sizes=sizes)
rgba = final.resize((256, 256), Image.LANCZOS).tobytes()
with open("assets/icon.rgba", "wb") as handle:
    handle.write(rgba)
print("written", len(rgba))
