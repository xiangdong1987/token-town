# 素材清单

所有随仓库分发的美术与声音素材都要在此登记。素材许可独立于代码许可。

| 文件 | 作者 | 来源 | 许可 | 署名要求 |
|---|---|---|---|---|
| （地形由 apps/web/src/terrainArt.ts 用代码绘制，无图片素材；建筑贴图加载失败时回退 buildingArt.ts 代码绘制） | | | | |
| apps/web/public/fonts/fusion-pixel/fusion-pixel-12px-proportional-zh_hans.otf.woff2（UI 字体，12px 像素字体，简体中文） | TakWolf 与 Fusion Pixel Font 贡献者 | https://github.com/TakWolf/fusion-pixel-font ，v2026.11.10，发布包 fusion-pixel-font-12px-proportional-otf.woff2-v2026.11.10.zip | SIL OFL 1.1（同目录 OFL.txt；内含字形来源 Ark Pixel、Cubic 11、Galmuri 同为 OFL，许可文本在 LICENSES/） | 保留许可文本随字体分发；不得单独出售字体 |
| apps/web/public/assets/sprites/home.png（32×48） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：cozy isometric pixel art coffee shop, small single building on one tile, warm brown wooden plank walls, red and cream striped awning over the door, glowing warm yellow window, small hanging sign, dark brown thick outline, chunky warm shading, cozy autumn countryside style（isometric, high top-down, medium shading；结果更像住宅，用作住宅）；seed 1218；job id 798ba3a0-61ee-4875-99ab-259c516e4755；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/sprites/shop.png（32×48） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：same cozy isometric pixel art building turned into a small coffee shop: big red and cream striped awning across the front, large glowing warm shop window, little coffee cup sign above the door, same wooden walls, same dark brown outline and warm shading（以 home.png 为底图，init_image_strength 120）；seed 1219；job id 72dbbd5a-2e3a-4eab-a2a1-20f676bf9c66；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/sprites/tree.png（32×48） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：cozy isometric pixel art round autumn tree, fluffy orange and amber leaf canopy, short brown trunk, small grass patch at the base, dark brown outline, chunky warm shading, cozy autumn countryside style；seed 1220；job id 22e0e07e-8bac-4cde-9341-67e16e4a29c6；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/coffee.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a cozy coffee latte cup with a cute orange cat face drawn in the foam, warm colors, dark brown outline, simple chunky shading, game item icon；seed 1301；job id 300521ed-0a86-44d6-8a7f-f827b34035d0；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/tea.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a warm cup of green tea in a small round ceramic teacup with steam, dark brown outline, simple chunky shading, game item icon；seed 1302；job id 2dd51e5f-c83e-4beb-82fa-a5ef91853906；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/cake.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a slice of strawberry cream cake on a small plate, dark brown outline, simple chunky shading, game item icon；seed 1303；job id ce6d3cf3-9c59-4ee8-b891-b75677c935e4；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/bread.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a golden brown bread loaf with a scored crust, dark brown outline, simple chunky shading, game item icon；seed 1304；job id 05d6c734-13cf-4000-b299-fef372fd680a；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/flower.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a small bouquet of yellow and pink wildflowers tied with a ribbon, dark brown outline, simple chunky shading, game item icon；seed 1305；job id cc56c466-8950-4ffa-baf3-2a581e8b73c6；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |
| apps/web/public/assets/icons/gift.png（32×32） | PixelLab create_image_pixflux（AI 生成） | PixelLab；提示词：pixel art icon of a small wrapped gift box, red box with a cream ribbon and bow, dark brown outline, simple chunky shading, game item icon；seed 1306；job id 9d8b6e06-950f-4e63-aeb5-cd651eb5e4c3；2026-12-18 | PixelLab 条款：生成物归用户所有，可商用，不得用于训练模型 | 无 |

## 秋日小店商品图标

以下图标由 OpenAI ImageGen 生成，按轮廓裁切、最近邻缩放并处理为透明背景。每张为 32×32 RGBA PNG，位于 `apps/web/public/assets/icons/`。许可与署名按生成时适用的 OpenAI 条款处理。

| 文件 | 商品 |
|---|---|
| apple.png | 苹果 |
| pumpkin.png | 南瓜 |
| cherries.png | 樱桃 |
| mushroom.png | 蘑菇 |
| croissant.png | 牛角包 |
| donut.png | 甜甜圈 |
| cookie.png | 曲奇 |
| pancakes.png | 松饼 |
| honey.png | 蜂蜜 |
| jam.png | 果酱 |
| milk.png | 牛奶 |
| juice.png | 橙汁 |
| lantern.png | 提灯 |
| letter.png | 书信 |
| book.png | 书本 |
| sprout.png | 盆栽 |

## PixelLab 生成记录

说明：生成时试过 1 张等距草地格（create_isometric_tile，id 1aba5bd3-1840-488b-af87-9e90d446c55d），与代码绘制的沙滩/河/海混用不协调，未采用，地形保持代码绘制。共消耗 10 次生成（免费档）。

## 秋日小岛建筑与装饰

OpenAI ImageGen 生成的等距像素画，按物件裁切、最近邻缩放并对齐地块。透明 PNG，32×48，位于 `apps/web/public/assets/sprites/`。许可与署名按生成时适用的 OpenAI 条款处理。

| 文件 | 物件 |
|---|---|
| windmill.png | 风车 |
| barn.png | 谷仓 |
| greenhouse.png | 温室 |
| clocktower.png | 钟楼 |
| well.png | 水井 |
| gazebo.png | 凉亭 |
| bench.png | 长椅 |
| lamp.png | 路灯 |
| planter.png | 花箱 |

## 小镇居民

OpenAI ImageGen 生成，按轮廓裁切、最近邻缩放为 32×32 透明 PNG，位于 `apps/web/public/assets/people/`。许可与署名按生成时适用的 OpenAI 条款处理。角色随已建物件出现，不占地、不计费。

| 文件 | 角色 |
|---|---|
| resident.png | 居民 |
| baker.png | 面包师 |
| farmer.png | 农夫 |
| florist.png | 花艺师 |
| clockmaker.png | 钟表匠 |
| reader.png | 读者 |
| postman.png | 邮差 |
| gardener.png | 园丁 |
| traveler.png | 旅人 |

## 程序员与街景

OpenAI ImageGen 生成，按轮廓裁切、最近邻缩放为透明 PNG。路径相对于 `apps/web/public/assets/`。许可与署名按生成时适用的 OpenAI 条款处理。

| 文件 | 内容 | 尺寸 |
|---|---|---|
| people/programmer.png | 程序员 | 32×32 |
| sprites/desk.png | 电脑桌 | 32×48 |
| sprites/studio.png | 工作室 | 32×48 |
| sprites/fountain.png | 喷泉 | 32×48 |
| sprites/fruitstall.png | 水果摊 | 32×48 |
| sprites/mailbox.png | 邮筒 | 32×48 |
| sprites/maple.png | 红枫 | 32×48 |
| sprites/signpost.png | 路牌 | 32×48 |
| sprites/mushrooms.png | 蘑菇丛 | 32×48 |

## 秋日渔港

OpenAI ImageGen 生成，按轮廓裁切、最近邻缩放为透明 PNG。路径相对于 `apps/web/public/assets/`。许可与署名按生成时适用的 OpenAI 条款处理。

| 文件 | 内容 | 尺寸 |
|---|---|---|
| people/fisher.png | 渔夫 | 32×32 |
| sprites/lighthouse.png | 灯塔 | 32×48 |
| sprites/boathouse.png | 渔屋 | 32×48 |
| sprites/fishstall.png | 鱼摊 | 32×48 |
| sprites/fishcrate.png | 鱼箱 | 32×48 |
| sprites/lifebuoy.png | 救生圈 | 32×48 |
| sprites/sailboat.png | 帆船 | 32×48 |
| sprites/rowboat.png | 划艇 | 32×48 |
| sprites/gull.png | 海鸥 | 32×48 |

## 火箭发射台

用脚本逐像素手绘（`assets/launchpad-sprites.py`，Pillow；未使用 AI 生成或第三方素材），随代码同一许可。路径相对于 `apps/web/public/assets/`。

| 文件 | 内容 | 尺寸 |
|---|---|---|
| sprites/launchpad.png | 发射台与塔架（不含火箭） | 32×48 |
| sprites/rocket.png | 火箭本体（黑色），由网页代码移动 | 16×29 |

## 岛上随机点缀

用脚本逐像素手绘（`assets/scenery-sprites.py`，Pillow；未使用 AI 生成或第三方素材），随代码同一许可。颜色只用贡献素材规范的 16 色（`contrib/palette.hex`）。路径相对于 `apps/web/public/assets/`。

| 文件 | 内容 | 尺寸 |
|---|---|---|
| scenery/scenery.png | 图集，一行 8 格、每格 16×16，共 32 格：草地上的五种野花、高草、落叶、蕨、碎石、石头、灌木、浆果丛、树桩；沙滩上的贝壳、海星、浮木、螃蟹（两帧）；沙地上的仙人掌、枯草、碎石；水面的礁石、睡莲；蝴蝶（两色各两帧）和鱼。帧号与 `apps/web/src/scenery.ts` 的 `FRAME` 对应 | 128×64 |

这些点缀由浏览器按岛的编号和地块坐标算出位置，只是画面，不是可建造的装饰，也不走 `contrib/` 的贡献流程。

## 网页图标

由 `apps/web/public/assets/icons/sprout.png`（盆栽）最近邻放大得到，来源与许可同该文件。

| 文件 | 内容 | 尺寸 |
|---|---|---|
| apps/web/public/favicon.png、apps/admin/public/favicon.png | 浏览器标签页图标 | 64×64 |
| apps/web/public/apple-touch-icon.png | 添加到主屏幕的图标（米色底） | 180×180 |

## 贡献素材

玩家贡献的图标与装饰建筑放在 `contrib/icons/` 与 `contrib/decor/`，每件由 `<id>.png` 和 `<id>.toml` 组成。它们的作者、授权（`CC0-1.0` 或 `CC-BY-4.0`）和所用 AI 模型以各自的说明文件为准，不在本表逐件登记；规范见 [contrib/README.md](../contrib/README.md)。

`town-assets` 为生成预览图，把下列四张内置素材编进了程序（`include_bytes!`）。编进去的是 `crates/town-assets/assets/` 下的**副本**（让该 crate 不依赖 `apps/web/`，Docker 服务端构建阶段只有 `crates/` 与 `contrib/`），原件与来源、许可已在上文登记；测试 `embedded_copies_match_web_originals` 保证副本与原件逐字节一致，改原件时请同步重新拷贝：

| 副本 | 原件 | 用途 |
|---|---|---|
| crates/town-assets/assets/home.png | apps/web/public/assets/sprites/home.png | 预览里的住宅，作为尺寸参照 |
| crates/town-assets/assets/tree.png | apps/web/public/assets/sprites/tree.png | 预览里的树，作为尺寸参照 |
| crates/town-assets/assets/coffee.png | apps/web/public/assets/icons/coffee.png | 预览里的商品图标参照 |
| crates/town-assets/assets/bread.png | apps/web/public/assets/icons/bread.png | 预览里的商品图标参照 |
