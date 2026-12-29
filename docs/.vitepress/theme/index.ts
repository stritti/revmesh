import DefaultTheme from 'vitepress/theme'
import type { Theme } from 'vitepress'
import Corpus from './Corpus.vue'
import ReleaseRates from './ReleaseRates.vue'
import './style.css'

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    // The compatibility page's generated tables (guide/compatibility.md).
    app.component('Corpus', Corpus)
    // Recognised parts per release (home page and guide/compatibility.md).
    app.component('ReleaseRates', ReleaseRates)
  },
} satisfies Theme
