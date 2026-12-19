import { locale, t, tMaybe } from './i18n'

/**
 * 接口错误给人看的文案。中文界面用服务端的 message（含具体数值），
 * 英文界面按稳定的错误码翻译；未知错误码退回服务端原文。
 */
export function errorMessage(code: string, serverMessage: string | null | undefined, status: number): string {
  if (locale.value === 'zh' && serverMessage) return serverMessage
  return tMaybe(`errors.${code}`) ?? serverMessage ?? t('common.requestFailed', { status })
}
