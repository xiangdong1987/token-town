// 贡献素材目录由 pretest 以 crates/town-core/tests/fixtures/contrib 生成。
import { afterEach, describe, expect, it } from 'vitest'
import { CONTRIB_DECOR, CONTRIB_ICONS, bylineOf, decorOf, iconOf, isContrib } from './contrib'
import { errorMessage } from './errors'
import { setLocale } from './i18n'
import { bylineText, fullLabel, iconLabel, infoSignFor, kindLabel } from './labels'
import { placeResidents } from './residents'
import { ICON_URL, SPRITE_KINDS, anchorOf, spriteUrl } from './sprites'

afterEach(() => setLocale('zh', false))

describe('目录', () => {
  it('读到 fixtures 里的装饰与图标，含已下架的', () => {
    expect(CONTRIB_DECOR.map((a) => a.id).sort()).toEqual(['test-crate', 'test-old'])
    expect(CONTRIB_ICONS.map((a) => a.id).sort()).toEqual(['test-faded', 'test-star'])
    expect(CONTRIB_DECOR.find((a) => a.id === 'test-old')?.retired).toBe(true)
    expect(CONTRIB_DECOR.find((a) => a.id === 'test-crate')?.retired).toBe(false)
  })
  it('isContrib 看 c- 前缀；decorOf / iconOf 只认各自目录里有的', () => {
    expect(isContrib('c-test-crate')).toBe(true)
    expect(isContrib('bench')).toBe(false)
    expect(decorOf('c-test-crate')?.titleEn).toBe('Test Crate')
    expect(iconOf('c-test-star')?.id).toBe('test-star')
    expect(iconOf('c-test-crate')).toBeUndefined()
    expect(decorOf('c-test-star')).toBeUndefined()
    expect(decorOf('c-from-future')).toBeUndefined()
    expect(decorOf('bench')).toBeUndefined()
  })
})

describe('bylineOf', () => {
  it('内置返回 null，贡献素材返回 @作者', () => {
    expect(bylineOf('bench', 'decor')).toBeNull()
    expect(bylineOf('coffee', 'icon')).toBeNull()
    expect(bylineOf('c-test-crate', 'decor')).toBe('@fixture-bot')
    expect(bylineOf('c-test-star', 'icon')).toBe('@fixture-bot')
  })
  it('已下架的照样有署名', () => {
    expect(bylineOf('c-test-old', 'decor')).toBe('@fixture-bot')
    expect(bylineOf('c-test-faded', 'icon')).toBe('@fixture-bot')
  })
  it('c-unknown 与目录里没有的返回 null', () => {
    expect(bylineOf('c-unknown', 'decor')).toBeNull()
    expect(bylineOf('c-from-future', 'decor')).toBeNull()
  })
})

describe('贴图地址与锚点', () => {
  it('贡献素材走 /assets/contrib/', () => {
    expect(spriteUrl('c-test-crate')).toBe('/assets/contrib/decor/test-crate.png')
    expect(ICON_URL('c-test-star')).toBe('/assets/contrib/icons/test-star.png')
    expect(spriteUrl('bench')).toBe('/assets/sprites/bench.png')
    expect(ICON_URL('coffee')).toBe('/assets/icons/coffee.png')
  })
  it('目录里没有的贡献图标退回通用图标，不指向不存在的文件', () => {
    expect(ICON_URL('c-from-future')).toBe('/assets/icons/gift.png')
  })
  it('锚点取自 anchor_y', () => {
    expect(anchorOf('c-test-crate')).toEqual({ x: 16, y: 38 })
    expect(anchorOf('bench')).toEqual({ x: 16, y: 39 })
  })
  it('建造菜单只列未下架的贡献装饰', () => {
    expect(SPRITE_KINDS).toContain('c-test-crate')
    expect(SPRITE_KINDS).not.toContain('c-test-old')
    expect(SPRITE_KINDS).toContain('bench')
  })
})

describe('名称', () => {
  it('按界面语言取贡献素材标题', () => {
    expect(kindLabel('c-test-crate')).toBe('测试木箱')
    setLocale('en', false)
    expect(kindLabel('c-test-crate')).toBe('Test Crate')
    expect(iconLabel('c-test-star')).toBe('Test Star')
  })
  it('c-unknown 与未收录的装饰显示未知装饰', () => {
    expect(kindLabel('c-unknown')).toBe('未知装饰')
    expect(kindLabel('c-from-future')).toBe('未知装饰')
    setLocale('en', false)
    expect(kindLabel('c-unknown')).toBe('Unknown decoration')
  })
  it('内置种类仍走原词条', () => {
    expect(kindLabel('bench')).toBe('长椅')
  })
  it('未收录的图标显示未知图标', () => {
    expect(iconLabel('c-from-future')).toBe('未知图标')
  })
})

describe('错误码', () => {
  it('贡献装饰上限与下架有中英文说明', () => {
    expect(errorMessage('CONTRIB_LIMIT_REACHED', null, 409)).toBe('岛上贡献装饰已达 20 件')
    expect(errorMessage('RETIRED', null, 409)).toBe('这件素材已下架，不能再新建')
    setLocale('en', false)
    expect(errorMessage('CONTRIB_LIMIT_REACHED', null, 409)).toContain('20')
    expect(errorMessage('RETIRED', null, 409)).toMatch(/retired/i)
  })
})

describe('居民', () => {
  it('贡献装饰不引来居民，也不崩', () => {
    const terrain = ['...', '...', '...']
    const people = placeResidents(terrain, [{ kind: 'c-test-crate', x: 1, y: 1, name: null }], [])
    expect(people.size).toBe(0)
  })
})

describe('信息牌与在售商品署名', () => {
  it('贡献装饰（含已下架）有信息牌，署名文案走词条', () => {
    expect(infoSignFor('c-test-crate')).toEqual({ title: '测试木箱', byline: '@fixture-bot' })
    expect(infoSignFor('c-test-old')?.byline).toBe('@fixture-bot')
    setLocale('en', false)
    expect(infoSignFor('c-test-crate')?.title).toBe('Test Crate')
    expect(bylineText('@fixture-bot')).toBe('Art by @fixture-bot')
    setLocale('zh', false)
    expect(bylineText('@fixture-bot')).toBe('由 @fixture-bot 绘制')
  })
  it('内置建筑、c-unknown、未收录的不弹信息牌', () => {
    expect(infoSignFor('bench')).toBeNull()
    expect(infoSignFor('c-unknown')).toBeNull()
    expect(infoSignFor('c-from-future')).toBeNull()
  })
  it('在售商品：贡献图标有署名，内置图标没有', () => {
    expect(bylineOf('c-test-star', 'icon')).toBe('@fixture-bot')
    expect(bylineOf('coffee', 'icon')).toBeNull()
  })
})

describe('fullLabel', () => {
  it('截断文字的完整说明含名称、价格与署名', () => {
    expect(fullLabel('测试木箱', '@fixture-bot', 5)).toBe('测试木箱 · 5 @fixture-bot')
    expect(fullLabel('一二三四五六七八九十十一十二', '@' + 'a'.repeat(39))).toBe('一二三四五六七八九十十一十二 @' + 'a'.repeat(39))
    expect(fullLabel('长椅', null, 5)).toBe('长椅 · 5')
  })
})
