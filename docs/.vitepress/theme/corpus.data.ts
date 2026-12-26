// Build-time data for the compatibility page (guide/compatibility.md): the corpus manifests
// (corpus/<set>.json: source, author, licence of each part), what revmesh makes of each part
// (corpus/results.json, written by `python3 scripts/corpus.py results`) and the refusal reasons'
// texts (crates/revmesh-core/locales/<lang>.json, the plugin's own catalogs). Nothing here is
// maintained by hand: a recogniser change regenerates results.json and the page follows.
import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'

const root = resolve(fileURLToPath(new URL('.', import.meta.url)), '../../..')
const corpus = resolve(root, 'corpus')
const locales = resolve(root, 'crates/revmesh-core/locales')

export interface Part {
  file: string
  title: string
  url: string
  author: string
  author_url: string
  licence: string
  search?: string
  result: string
  reason: string | null
  /** SolidCraft's rebuild of the recognised design: ok, failed or deviates (null for a mesh). */
  rebuild: 'ok' | 'failed' | 'deviates' | null
  /** Faces of the solid without parameters SolidCraft makes of a part kept as a mesh. */
  solid_faces?: number
  curved_pct: number
}

export interface Data {
  sets: Record<string, Part[]>
  reasons: Record<string, Record<string, string>>
}

declare const data: Data
export { data }

const read = (path: string) => JSON.parse(readFileSync(path, 'utf-8'))

export default {
  watch: [`${corpus}/*.json`, `${locales}/*.json`],
  load(): Data {
    const results = read(resolve(corpus, 'results.json'))
    const sets: Record<string, Part[]> = {}
    for (const name of readdirSync(corpus).filter((f) => f.endsWith('.json') && f !== 'results.json')) {
      const manifest = read(resolve(corpus, name))
      // The sealed evaluation track (roadmap 12.4) is reported in aggregate only: no per-part
      // results exist, so it has no compatibility page.
      if (manifest.sealed) continue
      const set = name.slice(0, -'.json'.length)
      const measured = results[set]
      if (!measured) throw new Error(`corpus/results.json has no "${set}": run python3 scripts/corpus.py results`)
      sets[set] = manifest.parts.map((part: Record<string, unknown>) => {
        const result = measured[part.file as string]
        if (!result) throw new Error(`corpus/results.json has no ${set}/${part.file}`)
        const { file, title, url, author, author_url, licence, search } = part as unknown as Part
        return { file, title, url, author, author_url, licence, search, ...result }
      })
    }
    // Only the refusal reasons, with their placeholders ({percent}, {max}, …) elided (the
    // corpus records the reason's id, not the numbers of one import) and without the trailing
    // "(… not recognised yet)" asides, which the page says once.
    const reasons: Record<string, Record<string, string>> = {}
    for (const lang of ['en', 'de']) {
      const catalog: Record<string, string> = read(resolve(locales, `${lang}.json`))
      reasons[lang] = Object.fromEntries(
        Object.entries(catalog)
          .filter(([id]) => id.startsWith('reason.'))
          .map(([id, text]) => [id, text.replace(/\{[a-z_]+\}/g, '…').replace(/\s*\([^()]*\)$/, '')]),
      )
    }
    return { sets, reasons }
  },
}
