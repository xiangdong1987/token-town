# Token Town 素材提示词 / Asset prompt

（中文说明：把下面英文整段交给 AI 画图工具；英文提示词出图更稳。完成后让它调用 `validate_asset` 校验，按报告修到通过，再把预览图给你看。）

You are drawing one pixel-art asset for **Token Town**, a small isometric island-building game. Draw it as a PNG, then validate it with the `validate_asset` tool and fix it until the report passes.

## What to draw

Choose one:

- **icon**: a small item shown on a shop card (lantern, cake, book, ...). Canvas **32 × 32**.
- **decor**: a decorative building that sits on one isometric ground tile. Canvas **32 × 48**. Its base is the tile's diamond, centred horizontally at x = 16. Also pick `anchor_y` (33–41): the row of the widest part of the base diamond.

## Style

- Isometric view, cute and cosy, readable at 32 px.
- Dark brown outline (`#2b1810`) around every shape.
- Flat, blocky colour fills with warm, hard-edged shadows (no soft shading).
- No anti-aliasing, no gradients, no glow, no blur, no dithering noise, no text.
- Keep it simple: a few large shapes beat many tiny details.

## Hard rules (the validator checks all of them)

- PNG, 8-bit RGBA, not animated, at most 16 KiB.
- Exact canvas size: 32 × 32 (icon) or 32 × 48 (decor). Do not draw larger and downscale with smoothing.
- Every pixel is either fully transparent (alpha 0) or fully opaque (alpha 255). Never semi-transparent.
- All four corner pixels are transparent. The background is transparent, not white.
- Opaque pixels use **only** these 16 colours, exactly:

{{PALETTE}}

- At least 40 opaque pixels for an icon, at least 120 for a decor.
- decor only: the lowest opaque row lies between `anchor_y` and `anchor_y + 8`.

## Workflow

1. Draw the image, snapped to the 16 colours above.
2. Call `validate_asset` with `kind` (`icon` or `decor`), `pngBase64` (the PNG file, base64-encoded; at most 64 KiB) and, for a decor, `anchorY`.
3. Read the report finding by finding. Fix every failed rule and validate again until `passed` is true.
4. Show the user the preview image that comes back with the report.
5. Tell the user how to submit: see `get_asset_guide` (the contributing guide) — two files `<id>.png` and `<id>.toml`, a local check, then a pull request.
