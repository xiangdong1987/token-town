import { createApp } from 'vue'
import App from './App.vue'
import './style.css'
import { bindDocumentLocale } from './i18n'

bindDocumentLocale()

createApp(App).mount('#app')
