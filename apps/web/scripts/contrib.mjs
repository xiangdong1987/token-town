// 把仓库根 contrib/ 里的贡献素材整理成网页能用的形式：
// 写出 src/contrib.generated.json，并把 PNG 拷到 public/assets/contrib/。
// 脚本不做校验（校验在 town-assets），只读取说明文件里的展示字段。
// 目录默认是仓库根的 contrib/，可用环境变量 TOWN_CONTRIB_DIR 改（测试指向 fixtures）。
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parse } from 'smol-toml'

const here = dirname(fileURLToPath(import.meta.url))
const web = resolve(here, '..')
const root = process.env.TOWN_CONTRIB_DIR ? resolve(process.env.TOWN_CONTRIB_DIR) : resolve(web, '../../contrib')

if (!existsSync(root) || !statSync(root).isDirectory()) {
  console.error(`找不到贡献素材目录：${root}`)
  process.exit(1)
}

const out = join(web, 'public/assets/contrib')
// 先清空，免得上一次（例如测试用 fixtures）的素材混进这次的构建。
rmSync(out, { recursive: true, force: true })

function collect(dir, isDecor) {
  const src = join(root, dir)
  const list = []
  if (!existsSync(src)) return list
  mkdirSync(join(out, dir), { recursive: true })
  // 只读 .toml 且跳过隐藏文件（.gitkeep、.x.toml、.DS_Store、._x.toml 之类）：town-assets 会把它们判为不合规
  // 或当作系统杂项跳过，这里也绝不发出去；Thumbs.db、desktop.ini 不是 .toml，同样不会被读。
  for (const file of readdirSync(src).filter((f) => !f.startsWith('.') && f.endsWith('.toml')).sort()) {
    const id = file.slice(0, -'.toml'.length)
    const meta = parse(readFileSync(join(src, file), 'utf8'))
    const png = join(src, `${id}.png`)
    if (existsSync(png)) copyFileSync(png, join(out, dir, `${id}.png`))
    const asset = {
      id,
      titleZh: String(meta.title_zh ?? id),
      titleEn: String(meta.title_en ?? id),
      author: String(meta.author ?? ''),
      retired: meta.retired === true,
    }
    if (isDecor && typeof meta.anchor_y === 'number') asset.anchorY = meta.anchor_y
    list.push(asset)
  }
  return list
}

const catalog = { decor: collect('decor', true), icons: collect('icons', false) }
writeFileSync(join(web, 'src/contrib.generated.json'), `${JSON.stringify(catalog, null, 2)}\n`)
console.log(`贡献素材：装饰 ${catalog.decor.length} 件，图标 ${catalog.icons.length} 个（${root}）`)
