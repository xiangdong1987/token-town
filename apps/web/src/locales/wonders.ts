import { defineMessages } from './define'

// 岛上奇观的信息牌。
export default defineMessages({
  zh: {
    model: 'AI 自报：{model}',
    hidden: '这件奇观已被隐藏',
    hiddenReason: '原因：{reason}',
    removed: '这件奇观已拆除',
    remove: '拆除',
    removeConfirm: '确认拆除',
    removeWarning: '拆除后别人看不到。被举报过或被下架过的奇观，运营 7 天内仍可查看。',
    report: '举报',
    reported: '已举报',
    removeNetwork: '网络中断，请再试一次拆除',
    reportNetwork: '网络中断，请再试一次举报',
  },
  en: {
    model: 'AI (self-reported): {model}',
    hidden: 'This wonder has been hidden',
    hiddenReason: 'Reason: {reason}',
    removed: 'This wonder has been removed',
    remove: 'Remove',
    removeConfirm: 'Confirm removal',
    removeWarning: 'Once removed, others can no longer see it. If it was reported or taken down, operators can still view it for 7 days.',
    report: 'Report',
    reported: 'Reported',
    removeNetwork: 'Connection lost. Try removing it again.',
    reportNetwork: 'Connection lost. Try reporting it again.',
  },
})
