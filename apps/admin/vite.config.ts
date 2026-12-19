import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 运营后台：构建产物由 town-server 挂在 /admin/ 下（设置 TOWN_ADMIN_DIR）。
// 开发时把 /admin/v1 转给本机 town-server。
export default defineConfig({
  base: '/admin/',
  plugins: [vue()],
  server: {
    port: 5181,
    proxy: { '/admin/v1': 'http://127.0.0.1:8080' },
  },
})
