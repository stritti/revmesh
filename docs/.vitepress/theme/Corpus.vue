<script setup lang="ts">
// The compatibility page's tables, generated from corpus.data.ts. `view`:
// - summary: one row per set (parts, fully recognised, partly, kept as a mesh)
// - categories: the typical parts per Printables search (what kind of part it is)
// - parts: every part of `set` with its source, licence, result and reason
import { computed } from 'vue'
import { data, type Part } from './corpus.data'

const props = defineProps<{
  view: 'summary' | 'categories' | 'parts'
  set?: string
  lang?: 'en' | 'de'
}>()

const lang = computed(() => props.lang ?? 'en')

const text = {
  en: {
    set: 'Set',
    parts: 'Parts',
    full: 'Recognised',
    partial: 'Partly',
    solid: 'Solid without parameters',
    mesh: 'Kept as mesh',
    category: 'Kind of part',
    part: 'Part',
    by: 'by',
    licence: 'Licence',
    result: 'Result',
    reason: 'Reason the import reports',
    curved: 'Curved',
    curvedTitle: 'Share of the surface curved both ways (rounded edges and corners, knurls), by facet area',
    sets: {
      'printables-checked': 'Printables, checked against the source',
      'prusa-mk3s': 'Prusa MK3S printed parts',
      'printables-typical': 'Typical printed parts',
      'printables-holdout': 'Held-out printed parts',
      'printables-fresh': 'Everyday printed parts',
    } as Record<string, string>,
    results: {
      plate: 'plate',
      profile: 'profile',
      combined: 'combined extrusions',
      stack: 'stacked extrusions',
      lathe: 'turned part (revolve)',
      partial: 'partly recognised',
      bodies: 'several bodies, each recognised',
      slanted: 'slanted (kept as mesh)',
      rebuild_failed: 'recognised, but SolidCraft cannot rebuild it (kept as mesh)',
      rebuild_deviates: 'recognised, but the rebuild is off the mesh',
      solid: 'solid without parameters',
      mesh: 'mesh',
    } as Record<string, string>,
    searches: {} as Record<string, string>,
  },
  de: {
    set: 'Satz',
    parts: 'Teile',
    full: 'Erkannt',
    partial: 'Teilweise',
    solid: 'Volumenkörper ohne Parameter',
    mesh: 'Netz',
    category: 'Art des Teils',
    part: 'Teil',
    by: 'von',
    licence: 'Lizenz',
    result: 'Ergebnis',
    reason: 'Grund laut Import',
    curved: 'Gekrümmt',
    curvedTitle: 'Anteil der in beide Richtungen gekrümmten Oberfläche (verrundete Kanten und Ecken, Rändel), nach Facettenfläche',
    sets: {
      'printables-checked': 'Printables, am Original geprüft',
      'prusa-mk3s': 'Prusa-MK3S-Druckteile',
      'printables-typical': 'Typische Druckteile',
      'printables-holdout': 'Zurückgehaltene Druckteile',
      'printables-fresh': 'Druckteile aus dem Alltag',
    } as Record<string, string>,
    results: {
      plate: 'Platte',
      profile: 'Profil',
      combined: 'kombinierte Extrusionen',
      stack: 'gestapelte Extrusionen',
      lathe: 'Drehteil (Revolve)',
      partial: 'teilweise erkannt',
      bodies: 'mehrere Körper, jeder erkannt',
      slanted: 'schräg (bleibt Netz)',
      rebuild_failed: 'erkannt, aber SolidCraft baut es nicht nach (bleibt Netz)',
      rebuild_deviates: 'erkannt, aber der Nachbau weicht vom Netz ab',
      solid: 'Volumenkörper ohne Parameter',
      mesh: 'Netz',
    } as Record<string, string>,
    searches: {
      bracket: 'Winkel',
      'mounting plate': 'Montageplatte',
      spacer: 'Abstandshalter',
      'wall mount': 'Wandhalterung',
      clip: 'Klammer',
      hinge: 'Scharnier',
      knob: 'Knauf',
      adapter: 'Adapter',
      enclosure: 'Gehäuse',
    } as Record<string, string>,
  },
}

const t = computed(() => text[lang.value])

const licences: Record<string, [string, string]> = {
  'CC0-1.0': ['CC0 1.0', 'https://creativecommons.org/publicdomain/zero/1.0/'],
  'CC-BY-4.0': ['CC BY 4.0', 'https://creativecommons.org/licenses/by/4.0/'],
  'GPL-2.0': ['GPL 2.0', 'https://www.gnu.org/licenses/old-licenses/gpl-2.0.html'],
}

// What the user gets: a design SolidCraft cannot rebuild falls back to the mesh body in the
// plugin's self-check, one rebuilt off the mesh is only an approximation (scripts/corpus.py kind).
// A solid SolidCraft made of the kept mesh has no parameters: not recognised, counted on its own.
const shown = (p: Part) =>
  p.solid_faces ? 'solid' : p.rebuild === 'failed' ? 'rebuild_failed' : p.rebuild === 'deviates' ? 'rebuild_deviates' : p.result
const isFull = (p: Part) => !['partial', 'mesh', 'solid', 'slanted', 'approximate', 'rebuild_failed', 'rebuild_deviates'].includes(shown(p))

function counts(parts: Part[]) {
  const full = parts.filter(isFull).length
  const partial = parts.filter((p) => shown(p) === 'partial').length
  const approximate = parts.filter((p) => ['approximate', 'rebuild_deviates'].includes(shown(p))).length
  const solid = parts.filter((p) => shown(p) === 'solid').length
  return { total: parts.length, full, partial, approximate, solid, mesh: parts.length - full - partial - approximate - solid }
}

// Sets in the order the page introduces them.
const order = ['printables-checked', 'prusa-mk3s', 'printables-typical', 'printables-holdout', 'printables-fresh']
const summary = computed(() =>
  Object.keys(data.sets)
    .sort((a, b) => (order.indexOf(a) + 1 || 99) - (order.indexOf(b) + 1 || 99))
    .map((set) => ({ set, ...counts(data.sets[set]) })),
)

const categories = computed(() => {
  const groups = new Map<string, Part[]>()
  for (const part of data.sets['printables-typical'] ?? []) {
    const key = part.search ?? ''
    groups.set(key, [...(groups.get(key) ?? []), part])
  }
  return [...groups].map(([search, parts]) => ({ search, ...counts(parts), recognised: parts.filter((p) => !['mesh', 'solid', 'slanted', 'rebuild_failed'].includes(shown(p))) }))
})

const parts = computed(() => data.sets[props.set ?? ''] ?? [])

const resultType = (p: Part) => (isFull(p) ? 'tip' : ['partial', 'solid', 'rebuild_deviates'].includes(shown(p)) ? 'warning' : 'danger')
const reasonText = (p: Part) => (p.reason ? (data.reasons[lang.value][p.reason] ?? p.reason) : '')
const search = (s?: string) => (s ? (t.value.searches[s] ?? s) : '')
const anchor = (set: string) => `#${set}`
</script>

<template>
  <table v-if="view === 'summary'">
    <thead>
      <tr>
        <th>{{ t.set }}</th>
        <th>{{ t.parts }}</th>
        <th>{{ t.full }}</th>
        <th>{{ t.partial }}</th>
        <th>{{ t.solid }}</th>
        <th>{{ t.mesh }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="row in summary" :key="row.set">
        <td>
          <a :href="anchor(row.set)">{{ t.sets[row.set] ?? row.set }}</a>
        </td>
        <td>{{ row.total }}</td>
        <td>{{ row.full }}</td>
        <td>{{ row.partial }}</td>
        <td>{{ row.solid }}</td>
        <td>{{ row.mesh }}</td>
      </tr>
    </tbody>
  </table>

  <table v-else-if="view === 'categories'">
    <thead>
      <tr>
        <th>{{ t.category }}</th>
        <th>{{ t.parts }}</th>
        <th>{{ t.full }}</th>
        <th>{{ t.solid }}</th>
        <th>{{ t.mesh }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="row in categories" :key="row.search">
        <td>{{ search(row.search) }}</td>
        <td>{{ row.total }}</td>
        <td>
          {{ row.full + row.partial }}
          <template v-if="row.recognised.length">
            ({{ row.recognised.map((p) => p.title).join(', ') }})
          </template>
        </td>
        <td>{{ row.solid }}</td>
        <td>{{ row.mesh }}</td>
      </tr>
    </tbody>
  </table>

  <table v-else class="corpus-parts">
    <thead>
      <tr>
        <th>{{ t.part }}</th>
        <th>{{ t.licence }}</th>
        <th>{{ t.result }}</th>
        <th>{{ t.reason }}</th>
        <th :title="t.curvedTitle">{{ t.curved }}</th>
      </tr>
    </thead>
    <tbody>
      <tr v-for="p in parts" :key="p.file">
        <td>
          <a :href="p.url">{{ p.title }}</a>
          <span class="by">
            {{ t.by }} <a :href="p.author_url">{{ p.author }}</a><template v-if="p.search"> · {{ search(p.search) }}</template>
          </span>
        </td>
        <td>
          <a v-if="licences[p.licence]" :href="licences[p.licence][1]">{{ licences[p.licence][0] }}</a>
          <template v-else>{{ p.licence }}</template>
        </td>
        <td><Badge :type="resultType(p)" :text="t.results[shown(p)] ?? shown(p)" /></td>
        <td class="reason">
          <code v-if="p.reason" :title="p.reason">{{ reasonText(p) }}</code>
        </td>
        <td class="num" :title="t.curvedTitle">{{ p.curved_pct.toFixed(1) }} %</td>
      </tr>
    </tbody>
  </table>
</template>

<style scoped>
.corpus-parts .by {
  display: block;
  color: var(--vp-c-text-2);
  font-size: 0.9em;
}
.corpus-parts .reason {
  min-width: 11em;
}
.corpus-parts .reason code {
  white-space: normal;
  font-family: var(--vp-font-family-base);
  background: none;
  padding: 0;
  color: var(--vp-c-text-2);
}
.num {
  text-align: right;
  white-space: nowrap;
}
</style>
