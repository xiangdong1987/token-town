/** 地图上的店名牌最多 16 个字，超出保留前 15 个字加省略号（完整店名在店铺卡里）。 */
export function shortLabel(name: string): string {
  const chars = [...name]
  return chars.length > 16 ? `${chars.slice(0, 15).join('')}…` : name
}
