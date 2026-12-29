<script setup lang="ts">
// How many of the corpus parts each release recognises, from releases.json (rows added by
// scripts/release-rates.py). `view`:
// - chart: the newest release's count and one column per release (home page)
// - table: the same numbers with the SolidCraft version they were rebuilt in (compatibility page)
import { computed } from 'vue'
import data from './releases.json'

const props = defineProps<{ view: 'chart' | 'table'; lang?: 'en' | 'de' }>()

const text = {
  en: {
    of: 'of',
    headline: (v: string) => `real printed parts recognised in v${v}`,
    recognised: 'Recognised',
    rest: 'Not recognised',
    release: 'Release',
    share: 'Share',
    chart: 'Recognised parts per release',
  },
  de: {
    of: 'von',
    headline: (v: string) => `echten Druckteilen erkennt v${v}`,
    recognised: 'Erkannt',
    rest: 'Nicht erkannt',
    release: 'Release',
    share: 'Anteil',
    chart: 'Erkannte Teile je Release',
  },
}
const t = computed(() => text[props.lang ?? 'en'])
const percent = (n: number) => `${Math.round((100 * n) / data.parts)} %`
const rows = data.releases
const latest = rows[rows.length - 1]
const minor = (version: string) => version.split('.').slice(0, 2).join('.')
const describe = (row: (typeof rows)[number]) =>
  `v${row.version}: ${row.full} ${t.value.of} ${data.parts} (${percent(row.full)})`
</script>

<template>
  <table v-if="view === 'table'">
    <thead>
      <tr>
        <th>{{ t.release }}</th>
        <th>{{ t.recognised }}</th>
        <th>{{ t.share }}</th>
        <th>SolidCraft</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="row in [...rows].reverse()" :key="row.version">
        <td>v{{ row.version }}</td>
        <td>{{ row.full }} {{ t.of }} {{ data.parts }}</td>
        <td>{{ percent(row.full) }}</td>
        <td>{{ row.solidcraft }}</td>
      </tr>
    </tbody>
  </table>

  <div v-else class="release-rates">
    <p class="headline">
      <strong>{{ latest.full }} {{ t.of }} {{ data.parts }}</strong> {{ t.headline(latest.version) }}
    </p>
    <div class="legend" aria-hidden="true">
      <span><i class="full" />{{ t.recognised }}</span>
      <span><i />{{ t.rest }}</span>
    </div>
    <ol class="columns" :aria-label="t.chart">
      <li v-for="row in rows" :key="row.version" tabindex="0" :aria-label="describe(row)">
        <span class="track">
          <span class="count" :style="{ bottom: `${(100 * row.full) / data.parts}%` }">{{ row.full }}</span>
          <span class="full" :style="{ height: `${(100 * row.full) / data.parts}%` }" />
        </span>
        <span class="version">{{ minor(row.version) }}</span>
        <span class="tip" aria-hidden="true">{{ describe(row) }}</span>
      </li>
    </ol>
  </div>
</template>

<style scoped>
.headline {
  margin: 16px 0 8px;
}
.headline strong {
  font-size: 1.75em;
  margin-right: 0.2em;
}
.legend {
  display: flex;
  gap: 16px;
  font-size: 13px;
  color: var(--vp-c-text-2);
}
.legend i {
  display: inline-block;
  width: 10px;
  height: 10px;
  margin-right: 6px;
  border-radius: 2px;
  background: var(--vp-c-default-soft);
}
.legend i.full {
  background: var(--vp-c-brand-3);
}
.columns {
  display: flex;
  gap: 2px;
  margin: 12px 0 16px;
  padding: 0;
  list-style: none;
}
.columns li {
  position: relative;
  flex: 1 1 0;
  min-width: 0;
  margin: 0;
  text-align: center;
}
.track {
  position: relative;
  display: block;
  height: 180px;
  max-width: 32px;
  margin: 0 auto;
  border-radius: 4px 4px 0 0;
  background: var(--vp-c-default-soft);
}
.track .full {
  position: absolute;
  inset: auto 0 0;
  border-radius: 4px 4px 0 0;
  background: var(--vp-c-brand-3);
}
.count {
  position: absolute;
  inset-inline: 0;
  font-size: 12px;
  line-height: 20px;
  color: var(--vp-c-text-1);
}
.version {
  display: block;
  font-size: 11px;
  line-height: 24px;
  white-space: nowrap;
  color: var(--vp-c-text-2);
}
@media (max-width: 480px) {
  .version {
    font-size: 9px;
  }
}
.tip {
  display: none;
  position: absolute;
  z-index: 1;
  bottom: 100%;
  left: 50%;
  transform: translateX(-50%);
  padding: 2px 8px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 4px;
  background: var(--vp-c-bg-elv);
  font-size: 12px;
  white-space: nowrap;
}
.columns li:hover .tip,
.columns li:focus-visible .tip {
  display: block;
}
/* Keep the outer columns' tooltips inside the page on narrow screens. */
.columns li:nth-child(-n + 4) .tip {
  left: 0;
  transform: none;
}
.columns li:nth-last-child(-n + 4) .tip {
  left: auto;
  right: 0;
  transform: none;
}
</style>
