import DefaultTheme from 'vitepress/theme'
import type { Theme } from 'vitepress'
import Corpus from './Corpus.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    // The compatibility page's generated tables (guide/compatibility.md).
    app.component('Corpus', Corpus)
  },
} satisfies Theme
