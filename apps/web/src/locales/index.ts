// 全部词条，按区域合并成 "区域.键"。新增区域：建文件并加到 areas 里。
import common from './common'
import errors from './errors'
import app from './app'
import kinds from './kinds'
import history from './history'
import design from './design'
import economy from './economy'
import scene from './scene'
import panels from './panels'
import proposals from './proposals'
import auth from './auth'
import agent from './agent'
import account from './account'
import shop from './shop'
import guestbook from './guestbook'
import island from './island'
import artifacts from './artifacts'
import world from './world'
import wonders from './wonders'

const areas = { common, errors, app, kinds, history, design, economy, scene, panels, proposals, auth, agent, account, shop, guestbook, island, world, artifacts, wonders }

type Areas = typeof areas
export type MessageKey = { [A in keyof Areas]: `${A & string}.${keyof Areas[A]['zh'] & string}` }[keyof Areas]

function flatten(lang: 'zh' | 'en'): Record<MessageKey, string> {
  const out: Record<string, string> = {}
  for (const [area, m] of Object.entries(areas)) {
    for (const [k, v] of Object.entries(m[lang])) out[`${area}.${k}`] = v
  }
  return out as Record<MessageKey, string>
}

export const messages = { zh: flatten('zh'), en: flatten('en') }
