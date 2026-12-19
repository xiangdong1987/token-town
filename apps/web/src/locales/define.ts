/** 一个区域的词条：英文必须覆盖中文的每个键（少了类型检查报错）。 */
export function defineMessages<Z extends Record<string, string>>(m: { zh: Z; en: { [K in keyof Z]: string } }) {
  return m
}
