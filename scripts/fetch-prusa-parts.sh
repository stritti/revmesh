#!/usr/bin/env bash
# Downloads six printed parts of the Original Prusa i3 MK3S (Prusa Research, GPL-2.0) into a
# directory, for the recognition rate on CAD-exported parts (roadmap 8.3):
#
#   scripts/fetch-prusa-parts.sh target/corpus/prusa
#   cargo run -q -p revmesh-core --example recognition_rate -- target/corpus/prusa
#
# They are the parts mesh2cad's benchmarks/real_parts.py measures, from the same pinned commit.
# GPL-2.0 files are not part of this MIT repository, so they are downloaded, never committed;
# each is checked against its SHA-256. See docs/development.md.
set -euo pipefail

dir=${1:-target/corpus/prusa}
pin=529e5ad6892ce3b25015b7cca7f0481b8335a76c
base="https://raw.githubusercontent.com/prusa3d/Original-Prusa-i3/$pin/Printed-Parts/STL"
parts=(
  "plug-aligner 3413d8bf6a0567ce7f14b488b4e723bced0ad87fd91f2544bbc85f5174984bd7"
  "endstop-block 00c7980847ffa2f65af66a98584d3b423ef64c08c572407ec96eba03580abe12"
  "y-belt-idler b082fd2569a27b8378c0562370064b94083af780bc8fadf9f7b322564e900cf3"
  "y-belt-holder f91571828fa201e822fafe0ee5c05b368939fe6ea922839cd77f7e5639b4ce2f"
  "y-motor-holder 546636853162250bd9e1dc715e51cfbcbb3dac75a3b92c62f794a47036c11395"
  "y-rod-holder 27599d399b3beaabf24e52546f1dd46b9306d8159e0331f1a29e87c8c416a8b5"
)

mkdir -p "$dir"
for entry in "${parts[@]}"; do
  read -r name sha <<<"$entry"
  file="$dir/$name.stl"
  if [ ! -s "$file" ] || ! echo "$sha  $file" | sha256sum --check --status; then
    curl -fsSL --retry 3 -o "$file" "$base/$name.stl"
    echo "$sha  $file" | sha256sum --check --quiet
  fi
done
echo "${#parts[@]} Prusa parts in $dir"
