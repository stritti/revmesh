# Installation

revmesh wird als ein Paket ausgeliefert, **`revmesh`**, der Importer: er öffnet eine STL-, OBJ-
oder PLY-Datei als bearbeitbare Konstruktion. Mesh-Bodies, die schon in der offenen Konstruktion
liegen, konvertiert SolidCraft nativ; das bisherige Befehlspaket `revmesh-convert` wird nicht mehr
veröffentlicht.

1. Lade `revmesh-<version>.zip` aus den
   [Releases](https://github.com/stritti/revmesh/releases) herunter (die Varianten `-de.zip` haben
   deutsche Plugin-Texte; englische und deutsche zip sind dasselbe Plugin mit derselben ID).
2. Öffne in SolidCraft **Preferences › Plugins › Install plugin…** (auch *File › Plugins…*) und
   wähle die zip-Datei.

revmesh ist außerdem in der Community-[Liste der SolidCraft-Plugins](https://tharje.github.io/solidcraft-plugins/)
geführt, die die neueste zip als Download-Button anbietet.

Per Skript (`solidcraft-cli`) zuerst das Paket prüfen und mit dem ausgegebenen Approval-Hash
installieren — SolidCraft führt Plugin-Code nur für genau das geprüfte Paket aus:

```sh
solidcraft-cli exec plugin.check '{"path": "revmesh-<version>.zip"}'  # gibt "approval": "…" aus
solidcraft-cli exec plugin.install '{"path": "revmesh-<version>.zip", "approval": "…", "approve": {}}'
```

[examples/cli/](https://github.com/stritti/revmesh/tree/main/examples/cli) zeigt den kompletten
Ablauf headless (check → install → `file.import` → export), und
[scripts/example-cli.sh](https://github.com/stritti/revmesh/tree/main/scripts/example-cli.sh) führt
ihn in einem Kommando aus (CI-Job `example-cli`). Oder entpacke die zip selbst in den
Plugin-Ordner des Nutzers: `~/.local/share/solidcraft/plugins/` (Linux),
`%LOCALAPPDATA%\SolidCraft\plugins\` (Windows), `~/Library/Application Support/SolidCraft/plugins/`
(macOS).

revmesh 0.12.x ist auf SolidCraft 0.68 ausgerichtet: Die Plugin-Schnittstelle ist unverändert aus
SolidCraft v0.68.0 übernommen, revmesh schreibt das Designformat `solidcraft/95`, und CI testet
gegen `solidcraft-cli` 0.68.0 (siehe
[Kompatibilität](https://github.com/stritti/revmesh#compatibility) im README). Die
Plugin-Unterstützung von SolidCraft ist experimentell, daher kann eine andere SolidCraft-Version
das Paket ablehnen oder ein anderes revmesh brauchen — halte beides aktuell.

Um das Plugin selbst zu bauen, siehe [Entwicklung](/de/development) und das
[README](https://github.com/stritti/revmesh#build-from-source).

Weiter: [Anwendung](/de/guide/use).
