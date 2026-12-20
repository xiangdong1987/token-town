// 离线摘要卡片的判断与文案：有别人留下的未读动静、或有没看过的贡献奖励时才打开。
import type { Summary, SummaryAward } from './api'
import { t } from './i18n'

/** 摘要里的贡献奖励；旧服务端不给这个字段时为空。 */
export function summaryAwards(s: Summary): SummaryAward[] {
  return s.awards ?? []
}

/** 进入自己的岛时是否弹出摘要卡片。 */
export function shouldOpenSummary(s: Summary): boolean {
  const any = s.recent.length > 0 || Object.values(s.counts).some((n) => !!n)
  return (s.currentSeq > s.lastReadSeq && any) || summaryAwards(s).length > 0
}

/** 一笔贡献奖励的说明（纯文本，模板里按文本插值）。 */
export function awardLine(a: SummaryAward): string {
  return t('panels.summaryAward', { pr: a.pr, amount: a.amount })
}
