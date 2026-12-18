import type { EventPayload, Kind } from './api'

const KIND_NAMES: Record<Kind, string> = { home: '住宅', tree: '树', shop: '店铺' }

export function kindName(kind: Kind): string {
  return KIND_NAMES[kind]
}

/** 岛史的一行说明。 */
export function describeEvent(e: EventPayload): string {
  switch (e.type) {
    case 'settled':
      return `${e.nickname} 入驻小岛，获得 ${e.balance} 币`
    case 'built':
      return `在 (${e.x}, ${e.y}) 建了${kindName(e.kind)}${e.name ? `「${e.name}」` : ''}`
    case 'shop_opened':
      return `「${e.name}」开张`
    case 'listed':
      return `上架「${e.name}」，单价 ${e.price} 币，备货 ${e.stock} 件`
    case 'restocked':
      return `补货 ${e.added} 件，库存 ${e.stock} 件`
    case 'price_changed':
      return `调价：${e.from} 币 → ${e.to} 币`
    case 'sold':
      return `${e.buyer} 买走了「${e.name}」，收入 ${e.price} 币`
    case 'bought':
      return `在「${e.shop}」买了「${e.name}」，花费 ${e.price} 币`
    case 'note_written':
      return '写了一段手记'
    case 'message_left':
      return '签名簿收到一条留言'
  }
}
