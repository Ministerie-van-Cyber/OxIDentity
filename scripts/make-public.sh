#!/usr/bin/env bash
#
# Bouw de uitgeklede, publieke editie van OxIDentity in een aparte map.
#
# Deze map bevat GEEN kaartlab, GEEN Ministerie-van-Cyber- of andere eigen
# sjablonen, en GEEN `private`-feature. De privé-code, -assets en -vertalingen
# worden fysiek verwijderd en de feature wordt uit alle Cargo.toml-bestanden
# gehaald, zodat de privé-onderdelen niet opnieuw aan te zetten zijn:
# `cargo build --features private` faalt dan met "unknown feature".
#
# Gebruik:   scripts/make-public.sh [DOELMAP]
# Standaard: ../OxIDentity-public
#
# De DOELMAP wordt leeggemaakt en opnieuw gevuld vanuit de laatste commit
# (git archive HEAD) — niet-gecommitte wijzigingen en niet-getrackte bestanden
# (zoals printer-drivers) gaan dus niet mee. Commit eerst wat mee moet.
#
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:-$REPO/../OxIDentity-public}"
RUN_CHECKS="${RUN_CHECKS:-1}"   # zet op 0 om de cargo-controles over te slaan

say() { printf '\033[1;36m==>\033[0m %s\n' "$*"; }

# ---------------------------------------------------------------- 1. schone kopie
say "Doelmap: $OUT"
rm -rf "$OUT"
mkdir -p "$OUT"
git -C "$REPO" archive HEAD | tar -x -C "$OUT"

# ---------------------------------------------------------------- 2. privé-bestanden weg
say "Privé-bestanden verwijderen"
rm -f \
  "$OUT/crates/app/src/ui/hack.rs" \
  "$OUT/crates/core/src/templates/private.rs" \
  "$OUT/crates/core/examples/contact.rs" \
  "$OUT/assets/logos/bornhack.png" \
  "$OUT/assets/logos/mincbr_emblem.png" \
  "$OUT/assets/logos/mincbr_emblem_white.png" \
  "$OUT/assets/logos/mincbr_logo.png"
rmdir "$OUT/crates/core/examples" 2>/dev/null || true

# ---------------------------------------------------------------- 3. gated code strippen
say "Feature-gated code uit de bronbestanden halen"
python3 -I - "$OUT" <<'PY'
import os, sys, re
root = sys.argv[1]
CFG = '#[cfg(feature = "private")]'
NOT = '#[cfg(not(feature = "private"))]'

def end_of_item(lines, i):
    """i wijst naar de eerste regel van het item (na cfg + attrs/docs).
    Geeft de index terug van de regel NA het item, string-bewust."""
    depth = 0; in_str = False; esc = False; seen_brace = False
    j = i
    while j < len(lines):
        line = lines[j]; k = 0; n = len(line)
        while k < n:
            c = line[k]
            if in_str:
                if esc: esc = False
                elif c == '\\': esc = True
                elif c == '"': in_str = False
                k += 1; continue
            if c == '"': in_str = True; k += 1; continue
            if c == '/' and k + 1 < n and line[k+1] == '/': break  # rest is comment
            if c in '{[(': depth += 1; seen_brace = seen_brace or c == '{'; k += 1; continue
            if c in '}])':
                depth -= 1
                if depth == 0 and c == '}':
                    return j + 1          # einde blok/fn (incl. eventuele trailing komma op deze regel)
                k += 1; continue
            if depth == 0 and c == ';': return j + 1
            if depth == 0 and c == ',': return j + 1
            k += 1
        j += 1
    return j

def strip_file(path):
    lines = open(path).read().split('\n')
    out = []; i = 0; n = len(lines)
    while i < n:
        s = lines[i].strip()
        if s == CFG:
            i += 1
            while i < n and (lines[i].lstrip().startswith('#[') or lines[i].lstrip().startswith('//')):
                i += 1
            i = end_of_item(lines, i)
            continue
        if s == NOT:
            i += 1          # alleen de attribuutregel weg, het item blijft
            continue
        out.append(lines[i]); i += 1
    # verweesde doc-commentblokken (gevolgd door een lege regel) opruimen
    cleaned = []; i = 0; m = len(out)
    while i < m:
        if out[i].lstrip().startswith('///'):
            j = i
            while j < m and out[j].lstrip().startswith('///'): j += 1
            if j < m and out[j].strip() == '':
                i = j + 1; continue
            cleaned.extend(out[i:j]); i = j; continue
        cleaned.append(out[i]); i += 1
    open(path, 'w').write('\n'.join(cleaned))

for dirpath, _, files in os.walk(os.path.join(root, 'crates')):
    for f in files:
        if f.endswith('.rs'):
            strip_file(os.path.join(dirpath, f))
print("  rs-bestanden gestript")
PY

# ---------------------------------------------------------------- 4. Cargo.toml ontdoen van de feature
say "Feature uit Cargo.toml verwijderen"
python3 -I - "$OUT" <<'PY'
import sys, re
root = sys.argv[1]

def drop_features_block(text):
    # verwijder een [features]-blok t/m de eerstvolgende lege regel
    out = []; lines = text.split('\n'); i = 0
    while i < len(lines):
        if lines[i].strip() == '[features]':
            while i < len(lines) and lines[i].strip() != '':
                i += 1
            while i < len(lines) and lines[i].strip() == '':
                i += 1
            continue
        out.append(lines[i]); i += 1
    return '\n'.join(out)

def restore_dep(text, crate):
    # { workspace = true, default-features = false }  ->  .workspace = true
    return re.sub(
        r'%s = \{ workspace = true, default-features = false \}' % re.escape(crate),
        '%s.workspace = true' % crate, text)

# core: features-blok + [[example]] contact weg
p = root + '/crates/core/Cargo.toml'
t = open(p).read()
t = drop_features_block(t)
t = re.sub(r'\n*\[\[example\]\]\nname = "contact"\nrequired-features = \["private"\]\n?', '\n', t)
open(p, 'w').write(t.rstrip() + '\n')

# print
p = root + '/crates/print/Cargo.toml'
t = open(p).read()
t = drop_features_block(t)
t = restore_dep(t, 'oxidentity-core')
open(p, 'w').write(t)

# app
p = root + '/crates/app/Cargo.toml'
t = open(p).read()
t = drop_features_block(t)
t = restore_dep(t, 'oxidentity-core')
t = restore_dep(t, 'oxidentity-print')
open(p, 'w').write(t)
print("  Cargo.toml opgeschoond")
PY

# ---------------------------------------------------------------- 5. docs opschonen
say "README's opschonen"
python3 -I - "$OUT" <<'PY'
import sys, re
root = sys.argv[1]

# hoofd-README: privé-secties weghalen (van kop tot volgende kop van gelijk/hoger niveau)
p = root + '/README.md'
lines = open(p).read().split('\n')
drop_heads = {
    '## Ministerie van Cyber': 2,
    '### Het kaartlab (verborgen)': 3,
    '### Twee edities (publiek / privé)': 3,
}
out = []; i = 0
while i < len(lines):
    ln = lines[i].rstrip()
    lvl = drop_heads.get(ln)
    if lvl:
        i += 1
        while i < len(lines):
            m = re.match(r'^(#{1,6}) ', lines[i])
            if m and len(m.group(1)) <= lvl:
                break
            i += 1
        # overtollige lege regels inkorten
        while out and out[-1].strip() == '':
            out.pop()
        out.append('')
        continue
    out.append(lines[i]); i += 1
text = '\n'.join(out)
# losse verwijzing naar het ministerie-logo in de intro weg
text = re.sub(r'\nOp de kaarten staat het echte logo van het Ministerie van Cyber[^\n]*\n', '\n', text)
text = re.sub(r'\n{3,}', '\n\n', text)
open(p, 'w').write(text)

# assets/logos/README.md: regels met privé-logobestanden weg
p = root + '/assets/logos/README.md'
try:
    lines = open(p).read().split('\n')
    bad = ('bornhack.png', 'mincbr_emblem.png', 'mincbr_emblem_white.png', 'mincbr_logo.png')
    open(p, 'w').write('\n'.join(l for l in lines if not any(b in l for b in bad)))
except FileNotFoundError:
    pass
print("  README's bijgewerkt")
PY

# ---------------------------------------------------------------- 6. netjes formatteren
if command -v cargo >/dev/null 2>&1; then
  say "cargo fmt"
  ( cd "$OUT" && cargo fmt 2>/dev/null || true )
fi

# ---------------------------------------------------------------- 7. controles
if [ "$RUN_CHECKS" = "1" ] && command -v cargo >/dev/null 2>&1; then
  say "Controle: er mag geen privé-spoor meer in de bron zitten"
  if grep -rn 'feature = "private"' "$OUT/crates" 2>/dev/null; then
    echo "FOUT: er staat nog een private-feature in de bron"; exit 1
  fi
  leaks=$(grep -rniE 'makerspace|vlietweg|leidschendam|phishpas|bornhack|kraaklab|konami' \
    "$OUT/crates" "$OUT/README.md" 2>/dev/null || true)
  if [ -n "$leaks" ]; then echo "FOUT: privé-tekst gevonden:"; echo "$leaks"; exit 1; fi

  say "Controle: de publieke build compileert en de tests slagen"
  ( cd "$OUT" && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked )

  say "Controle: de feature is niet meer aan te zetten"
  if ( cd "$OUT" && cargo build -p oxidentity --features private 2>/dev/null ); then
    echo "FOUT: --features private werd geaccepteerd"; exit 1
  else
    echo "  OK: --features private wordt geweigerd"
  fi
fi

say "Klaar. Publieke editie staat in: $OUT"
echo "    Nieuwe git-repo starten en pushen:"
echo "      cd \"$OUT\" && git init -b main && git add -A && git commit -m 'OxIDentity (publieke editie)'"
echo "      git remote add origin git@github.com:Ministerie-van-Cyber/OxIDentity.git && git push -u origin main"
