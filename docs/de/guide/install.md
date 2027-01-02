# Installation

revmesh wird als ein Paket ausgeliefert, **`revmesh`**, der Importer: er öffnet eine STL-, OBJ-
oder PLY-Datei als bearbeitbare Konstruktion. Mesh-Bodies, die schon in der offenen Konstruktion
liegen, konvertiert SolidCraft nativ; das bisherige Befehlspaket `revmesh-convert` wird nicht mehr
veröffentlicht.

## Aus dem SolidCraft-Workshop

1. Öffne [revmesh im SolidCraft-Workshop](https://workshop.solidcraft.io/plugin/stritti/revmesh).
2. Klicke auf **Open in SolidCraft**. SolidCraft zeigt Autor, Stufe und Berechtigungen und fragt
   nach, bevor es etwas installiert.

Der Workshop bietet das Paket mit englischen Plugin-Texten an. Für deutsche Texte installiere die
`-de.zip` aus einer Datei. revmesh hat die Stufe *Unverified*: Der Workshop hat das Paket
maschinell geprüft, aber niemand dort hat es begutachtet. Ein neues Release kann im Workshop später
erscheinen als auf GitHub.

## Aus einer Datei

1. Lade `revmesh-<version>.zip` aus den
   [Releases](https://github.com/stritti/revmesh/releases) herunter (die Varianten `-de.zip` haben
   deutsche Plugin-Texte; englische und deutsche zip sind dasselbe Plugin mit derselben ID).
2. Öffne in SolidCraft **Preferences › Plugins › Install plugin…** (auch *File › Plugins…*) und
   wähle die zip-Datei.

revmesh ist außerdem in der Community-[Liste der SolidCraft-Plugins](https://tharje.github.io/solidcraft-plugins/)
geführt, die die neueste zip als Download-Button anbietet.

## Per Skript

Mit `solidcraft-cli` zuerst das Paket prüfen und mit dem ausgegebenen Approval-Hash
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

## Welche SolidCraft-Version

| revmesh | SolidCraft-Zielversion und CLI in der CI | Designformat |
|---|---|---|
| 0.20.0 | 0.80.0 | `solidcraft/110` |
| 0.19.1 | 0.79.0 | `solidcraft/109` |
| 0.19.0 | 0.79.0 | `solidcraft/109` |
| 0.18.1 | 0.79.0 | `solidcraft/109` |
| 0.18.0 | 0.78.0 | `solidcraft/108` |
| 0.17.1 | 0.77.0 | `solidcraft/107` |
| 0.17.0 | 0.77.0 | `solidcraft/107` |
| 0.16.0 | 0.77.0 | `solidcraft/107` |
| 0.15.0 | 0.75.0 | `solidcraft/104` |
| 0.14.0 | 0.74.0 | `solidcraft/103` |
| 0.13.0 | 0.68.0 | `solidcraft/96` |
| 0.12.0 | 0.67.1 | `solidcraft/95` |

Die Plugin-Schnittstelle stammt jeweils aus der angegebenen SolidCraft-Zielversion.
Die Plugin-Unterstützung ist experimentell: Eine andere SolidCraft-Version kann das Paket
ablehnen oder eine andere revmesh-Version erfordern.

Um das Plugin selbst zu bauen, siehe [Entwicklung](/de/development) und das
[README](https://github.com/stritti/revmesh#build-from-source).

Weiter: [Anwendung](/de/guide/use).
