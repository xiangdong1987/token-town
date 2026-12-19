import { defineMessages } from './define'

export default defineMessages({
  zh: {
    close: '关闭',
    title: '账号',
    nickname: '昵称',
    bound: '已绑定',
    unbound: '未绑定',
    boundHint: '换电脑或清了浏览器数据时，在首页点「用 GitHub 登录」就能回到你的岛。',
    bindHint: '绑定后，换电脑或清了浏览器数据也能用 GitHub 找回你的岛。只读取 GitHub 用户名，不申请任何权限。',
    bind: '绑定 GitHub',
    noGithubHint: '换电脑或清了浏览器数据后，请联系运营发一次性登录链接。',
    logout: '退出登录',
  },
  en: {
    close: 'Close',
    title: 'Account',
    nickname: 'Nickname',
    bound: 'Linked',
    unbound: 'Not linked',
    boundHint: 'On a new computer or after clearing browser data, click "Sign in with GitHub" on the home page to get back to your island.',
    bindHint: 'Link GitHub to get your island back on a new computer or after clearing browser data. Only your GitHub username is read; no permissions are requested.',
    bind: 'Link GitHub',
    noGithubHint: 'On a new computer or after clearing browser data, ask the operators for a one-time sign-in link.',
    logout: 'Sign out',
  },
})
