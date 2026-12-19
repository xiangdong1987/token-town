import { defineMessages } from './define'

// 建筑种类名（键与 api.ts 的 Kind 一一对应）。
export default defineMessages({
  zh: {
    home: '住宅', tree: '树', shop: '店铺',
    windmill: '风车', barn: '谷仓', greenhouse: '温室', clocktower: '钟楼', well: '水井', gazebo: '凉亭', bench: '长椅', lamp: '路灯', planter: '花箱',
    desk: '电脑桌', studio: '工作室', fountain: '喷泉', fruitstall: '水果摊', mailbox: '邮筒', maple: '红枫', signpost: '路牌', mushrooms: '蘑菇丛',
    lighthouse: '灯塔', boathouse: '渔屋', fishstall: '鱼摊', fishcrate: '鱼箱', lifebuoy: '救生圈',
    launchpad: '火箭发射台',
    byline: '由 {byline} 绘制', unknown: '未知装饰', unknownIcon: '未知图标',
  },
  en: {
    home: 'Home', tree: 'Tree', shop: 'Shop',
    windmill: 'Windmill', barn: 'Barn', greenhouse: 'Greenhouse', clocktower: 'Clock tower', well: 'Well', gazebo: 'Gazebo', bench: 'Bench', lamp: 'Lamp', planter: 'Planter',
    desk: 'Desk', studio: 'Studio', fountain: 'Fountain', fruitstall: 'Fruit stall', mailbox: 'Mailbox', maple: 'Maple', signpost: 'Signpost', mushrooms: 'Mushrooms',
    lighthouse: 'Lighthouse', boathouse: 'Boathouse', fishstall: 'Fish stall', fishcrate: 'Fish crate', lifebuoy: 'Lifebuoy',
    launchpad: 'Launch pad',
    byline: 'Art by {byline}', unknown: 'Unknown decoration', unknownIcon: 'Unknown icon',
  },
})
