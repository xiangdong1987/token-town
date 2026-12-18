import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// 开发时把 /api 转给本机 town-server
export default defineConfig({
  plugins: [vue()],
  server: {
    port: 5180,
    proxy: { '/api': 'http://127.0.0.1:8080' },
  },
  build: { chunkSizeWarningLimit: 2000 },
})
