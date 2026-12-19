import { defineMessages } from './define'

export default defineMessages({
  zh: {
    loading: '加载中…',
    loadFailed: '加载失败',
    networkRetry: '网络错误，请重试',
    networkLater: '网络中断，请稍后再试',
    language: '语言',
    requestFailed: '请求失败（{status}）',
  },
  en: {
    loading: 'Loading…',
    loadFailed: 'Failed to load',
    networkRetry: 'Network error, please try again',
    networkLater: 'Connection lost, please try again later',
    language: 'Language',
    requestFailed: 'Request failed ({status})',
  },
})
