"""岛上随机点缀的图集：逐像素手绘，颜色只用贡献素材规范的 16 色（contrib/palette.hex）。

用法（在仓库根目录）：

    python3 assets/scenery-sprites.py            # 写出 apps/web/public/assets/scenery/scenery.png
    python3 assets/scenery-sprites.py preview.png  # 另外写一张放大的预览图，看画得对不对

图集每格 16×16，一行 8 格。每件素材底边贴着格子底边、水平居中；
帧的顺序与 apps/web/src/scenery.ts 里的 FRAME 一一对应，改顺序要两边一起改。
"""
import sys
from pathlib import Path

from PIL import Image

CELL = 16
COLS = 8

# 16 色调色板（contrib/palette.hex），一个字母一种颜色；'.' 是透明。
PALETTE = {
    "k": "#2b1810",  # 深棕（描边）
    "b": "#6b3a22",  # 棕
    "d": "#4a4a52",  # 深灰
    "G": "#2f6b3a",  # 深绿
    "U": "#3a5fa8",  # 蓝
    "r": "#c0392b",  # 红
    "w": "#a8683a",  # 木色
    "g": "#5fa84a",  # 绿
    "s": "#8a8a90",  # 灰
    "o": "#e8742a",  # 橙
    "c": "#5aa9d6",  # 浅蓝
    "t": "#c9a27a",  # 浅棕
    "p": "#f4a58a",  # 粉
    "y": "#f2b84b",  # 黄
    "l": "#cfcfd2",  # 浅灰
    "W": "#fbe9c4",  # 米白
}
OUTLINE = "k"


def rgba(hex_color):
    h = hex_color.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), 255)


def outlined(rows, skip=""):
    """给实心的东西描一圈深棕边（上下左右相邻的透明像素）。skip 里的颜色不参与描边（比如水花）。"""
    h = len(rows)
    w = max(len(r) for r in rows)
    grid = [["."] * (w + 2)] + [["."] + list(r.ljust(w, ".")) + ["."] for r in rows] + [["."] * (w + 2)]
    out = [row[:] for row in grid]
    for y in range(h + 2):
        for x in range(w + 2):
            if grid[y][x] != ".":
                continue
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                u, v = x + dx, y + dy
                if 0 <= u < w + 2 and 0 <= v < h + 2 and grid[v][u] != "." and grid[v][u] not in skip:
                    out[y][x] = OUTLINE
                    break
    # 去掉全空的边
    while out and all(c == "." for c in out[0]):
        out.pop(0)
    while out and all(c == "." for c in out[-1]):
        out.pop()
    return ["".join(r) for r in out]


# ---------- 草地：花草（不描边，靠深绿的叶子压住） ----------
DAISY = [
    "..W......",
    ".WyW..W..",
    "..W..WyW.",
    "..g...W..",
    ".Gg.W.g..",
    "..gWyWgG.",
    "...gWg...",
]
PINK = [
    ".pp......",
    "prp...pp.",
    ".g...prp.",
    ".g.pp.g..",
    "Gg.prpgG.",
    ".g..g.g..",
]
BUTTERCUP = [
    "..y......",
    ".yoy..y..",
    "..g..yoy.",
    "..g...g..",
    ".Gg.y.g..",
    "..gyoygG.",
    "....g....",
]
BLUEBELL = [
    ".c.....c.",
    "cUc...cUc",
    ".g..c..g.",
    ".g.cUc.gG",
    "Gg..g..g.",
    ".g..g....",
]
POPPY = [
    ".r.....r.",
    "ryr...ryr",
    ".r..r..r.",
    ".g.ryr.g.",
    ".g..r..gG",
    "Gg..g..g.",
    "....g....",
]
TALL_GRASS = [
    "..g....g..",
    "g.g..g.g.g",
    "gGg.gG.gGg",
    ".GgGgGgGg.",
    "..GGgGGG..",
]
LEAVES = [
    ".oo.......",
    "ooy....rr.",
    ".ob...rro.",
    "...yy..rb.",
    "..yyo.....",
    "...b......",
]
FERN = [
    "g...g...g",
    ".g..g..g.",
    ".Gg.g.gG.",
    "..GgggG..",
    "...GgG...",
]
PEBBLES = [
    "..ll.....",
    ".lssd..l.",
    "..dd..lsd",
    ".......d.",
]

# ---------- 草地：实心的小东西（描边） ----------
ROCK = outlined([
    "...lll...",
    "..lllss..",
    ".gllssss.",
    ".ggsssdd.",
    "lssssdddd",
])
BUSH = outlined([
    "..ggg....",
    ".ggggg.g.",
    "ggGgggggg",
    "gGGggGggG",
    ".GGGgGGG.",
])
BERRY_BUSH = outlined([
    "..ggg....",
    ".grggg.g.",
    "ggGggrggg",
    "gGGggGgrG",
    ".GGrgGGG.",
])
STUMP = outlined([
    "..ttttt..",
    ".ttwwwtt.",
    ".twtttwt.",
    ".wtttttw.",
    ".bwwwwwb.",
    ".bwbwbwb.",
    "bbw.b.wbb",
])

# ---------- 沙滩 ----------
SHELL = outlined([
    "..WWW..",
    ".WpWpW.",
    "WpWpWpW",
    ".WWWWW.",
    "..ttt..",
])
STARFISH = outlined([
    "...o...",
    "...o...",
    "ooooooo",
    ".ooyoo.",
    "..ooo..",
    ".oo.oo.",
    ".o...o.",
])
DRIFTWOOD = outlined([
    "......w....",
    ".wwwwwwwww.",
    "wttwwwwwbbw",
    ".wwwbbbwww.",
])
CRAB_A = outlined([
    "o.......o",
    "oo.W.W.oo",
    ".ooooooo.",
    ".orooroo.",
    "..ooooo..",
    ".o.o.o.o.",
])
CRAB_B = outlined([
    ".o.....o.",
    "oo.W.W.oo",
    ".ooooooo.",
    ".orooroo.",
    "..ooooo..",
    "o..o.o..o",
])

# ---------- 铺成沙地的地块（沙漠） ----------
CACTUS = outlined([
    "......p......",
    ".....ggG.....",
    ".....ggG.....",
    "gG...ggG...gG",
    "gG...ggG...gG",
    "gggggggG...gG",
    ".GGGGggG...gG",
    ".....ggggggGG",
    ".....ggGGGGG.",
    ".....ggG.....",
    ".....ggG.....",
])
DRY_BUSH = [
    "t..b..t.",
    ".t.b.t.t",
    "..tbtbt.",
    ".b.tbt..",
    "..bbb...",
]
DESERT_STONES = [
    "..tt.....",
    ".twwb..t.",
    "..bb..twb",
    ".......b.",
]

# ---------- 水面 ----------
def sea_rock(rows, foam):
    """礁石描边后，底下垫一行水花（水花不描边）。"""
    body = outlined(rows)
    w = max(len(body[0]), len(foam))
    return [r.center(w, ".") for r in body] + [foam.center(w, ".")]


SEA_ROCK = sea_rock([
    "....ss....",
    "...slls...",
    "..sllssd..",
    ".sslssddd.",
    ".ssssdddd.",
], "WcWW.cc.WWcW")
SEA_ROCK_SMALL = sea_rock([
    "..sl..",
    ".slsd.",
    ".ssdd.",
], "WcW..WcW")
LILY = [
    ".ggg.g.",
    "ggggggg",
    "gGggggg",
    ".GGggg.",
]
LILY_FLOWER = [
    "...p...",
    "..pWp..",
    ".ggpgg.",
    "ggggggg",
    "gGggggg",
    ".GGggg.",
]

# ---------- 会动的 ----------
BUTTERFLY_WHITE_OPEN = ["WW.k.WW", "WWWkWWW", ".WWkWW.", "..W.W.."]
BUTTERFLY_WHITE_SHUT = ["...k...", "..WkW..", "..WkW..", "...k..."]
BUTTERFLY_ORANGE_OPEN = ["oo.k.oo", "oyokoyo", ".ookoo.", "..o.o.."]
BUTTERFLY_ORANGE_SHUT = ["...k...", "..oko..", "..oko..", "...k..."]
FISH = [
    ".lll...l",
    "lkllllll",
    ".WWW...l",
]

EMPTY: list[str] = []

# 顺序即帧号，与 scenery.ts 的 FRAME 对应。
FRAMES = [
    # 0–7 草地花草
    DAISY, PINK, BUTTERCUP, BLUEBELL, POPPY, TALL_GRASS, LEAVES, FERN,
    # 8–15 草地实心物与白蝴蝶
    PEBBLES, ROCK, BUSH, BERRY_BUSH, STUMP, BUTTERFLY_WHITE_OPEN, BUTTERFLY_WHITE_SHUT, EMPTY,
    # 16–23 沙滩与沙漠
    SHELL, STARFISH, DRIFTWOOD, CRAB_A, CRAB_B, CACTUS, DRY_BUSH, DESERT_STONES,
    # 24–31 水面与橙蝴蝶、鱼
    SEA_ROCK, SEA_ROCK_SMALL, LILY, LILY_FLOWER, BUTTERFLY_ORANGE_OPEN, BUTTERFLY_ORANGE_SHUT, FISH, EMPTY,
]


def draw(rows):
    """一件素材画进 16×16 的格子：底边贴底、水平居中。"""
    cell = Image.new("RGBA", (CELL, CELL), (0, 0, 0, 0))
    if not rows:
        return cell
    h = len(rows)
    w = max(len(r) for r in rows)
    assert w <= CELL and h <= CELL, (w, h, rows)
    x0 = (CELL - w) // 2
    y0 = CELL - h
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch == ".":
                continue
            cell.putpixel((x0 + x, y0 + y), rgba(PALETTE[ch]))
    return cell


def atlas():
    rows = (len(FRAMES) + COLS - 1) // COLS
    sheet = Image.new("RGBA", (COLS * CELL, rows * CELL), (0, 0, 0, 0))
    for i, frame in enumerate(FRAMES):
        sheet.alpha_composite(draw(frame), ((i % COLS) * CELL, (i // COLS) * CELL))
    return sheet


def preview(sheet, path, scale=10):
    """放大的预览：每行素材垫上它会出现的地面颜色。"""
    grounds = [(134, 195, 90, 255), (123, 184, 81, 255), (236, 216, 160, 255), (14, 108, 187, 255)]
    rows = sheet.height // CELL
    bg = Image.new("RGBA", sheet.size, (0, 0, 0, 255))
    for r in range(rows):
        band = Image.new("RGBA", (sheet.width, CELL), grounds[min(r, len(grounds) - 1)])
        bg.alpha_composite(band, (0, r * CELL))
    bg.alpha_composite(sheet)
    bg.resize((sheet.width * scale, sheet.height * scale), Image.NEAREST).save(path)


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    out = root / "apps/web/public/assets/scenery/scenery.png"
    out.parent.mkdir(parents=True, exist_ok=True)
    sheet = atlas()
    sheet.save(out)
    print(f"{out.relative_to(root)}  {sheet.width}x{sheet.height}  {len(FRAMES)} 帧")
    if len(sys.argv) > 1:
        preview(sheet, sys.argv[1])
        print("预览：", sys.argv[1])
