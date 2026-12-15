#!/usr/bin/env bash
# Construit l'installeur macOS de predict : application autonome « Predict.app »
# (binaire universel arm64 + x86_64), image disque .dmg et paquet .pkg.
#
# Usage (depuis n'importe quel dossier) :
#   installeur/macos/construire.sh            binaire universel (Apple Silicon + Intel)
#   installeur/macos/construire.sh --natif    seulement l'architecture de ce Mac (plus rapide)
#
# Résultats dans dist/ :
#   Predict.app                 l'application
#   Predict-<version>.dmg       glisser Predict dans Applications
#   Predict-<version>.pkg       installeur classique (installe dans /Applications)
#
# Prérequis : Xcode Command Line Tools, rustup avec les cibles aarch64-apple-darwin
# et x86_64-apple-darwin (rustup target add ...).
#
# Au premier lancement, l'application crée ~/Library/Application Support/Predict/
# et y copie config.toml et parametres.toml : c'est là qu'elle lit sa configuration,
# enregistre les réglages et écrit ses journaux (le paquet .app reste en lecture seule).

set -euo pipefail

RACINE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$RACINE"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export COPYFILE_DISABLE=1  # pas de fichiers ._* AppleDouble dans les archives

NOM="Predict"
IDENTIFIANT="local.predict.app"
VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"
DIST="$RACINE/dist"
APP="$DIST/$NOM.app"

NATIF=0
[[ "${1:-}" == "--natif" ]] && NATIF=1

echo "==> predict $VERSION"

# 1. Compilation -------------------------------------------------------------
if [[ $NATIF -eq 1 ]]; then
    cargo build --release
    BINAIRE="$RACINE/target/release/predict"
else
    CIBLES=(aarch64-apple-darwin x86_64-apple-darwin)
    for cible in "${CIBLES[@]}"; do
        rustup target list --installed | grep -qx "$cible" \
            || { echo "Cible absente : rustup target add $cible" >&2; exit 1; }
        echo "==> Compilation $cible"
        MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target "$cible"
    done
    BINAIRE="$RACINE/target/predict-universel"
    lipo -create -output "$BINAIRE" \
        "$RACINE/target/aarch64-apple-darwin/release/predict" \
        "$RACINE/target/x86_64-apple-darwin/release/predict"
fi
lipo -info "$BINAIRE"

# 2. Paquet .app -------------------------------------------------------------
echo "==> Assemblage de $NOM.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BINAIRE" "$APP/Contents/MacOS/predict"
cp config.toml parametres.toml OPTIONS_LANCEMENT.txt "$APP/Contents/Resources/"

cat >"$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$NOM</string>
    <key>CFBundleDisplayName</key><string>$NOM</string>
    <key>CFBundleIdentifier</key><string>$IDENTIFIANT</string>
    <key>CFBundleExecutable</key><string>lanceur</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key><string>Predict se connecte au moteur predict sur le réseau local.</string>
</dict>
</plist>
PLIST

cat >"$APP/Contents/MacOS/lanceur" <<'LANCEUR'
#!/bin/bash
# Lanceur de Predict.app : prépare le dossier de données puis lance l'IHM.
#
# Dossier de données : ~/Library/Application Support/Predict
#   config.toml, parametres.toml  copiés au premier lancement, modifiables
#   .telegram.toml                jeton du bot (facultatif, chmod 600)
#   .predict_connect              1re ligne : IP:PORT du moteur (ex. 192.168.1.128:8765),
#                                 ou « local » pour lancer moteur + IHM ensemble ;
#                                 lignes suivantes : serveurs récents. Mis à jour par le
#                                 menu « Moteur » de l'IHM. Absent : 127.0.0.1:8765.
#   predict*.log, predict-ihm.log journaux
CONTENU="$(cd "$(dirname "$0")/.." && pwd)"
DONNEES="$HOME/Library/Application Support/Predict"
mkdir -p "$DONNEES"
for fichier in config.toml parametres.toml; do
    [[ -f "$DONNEES/$fichier" ]] || cp "$CONTENU/Resources/$fichier" "$DONNEES/$fichier"
done
cd "$DONNEES" || exit 1

ARGS=()
CIBLE="${PREDICT_CONNECT:-}"
if [[ -z "$CIBLE" && -f .predict_connect ]]; then
    CIBLE="$(head -n 1 .predict_connect | tr -d '\r\n ')"
fi
case "$CIBLE" in
    "") ;;
    local) ARGS=(--local) ;;
    *) ARGS=(--connect "$CIBLE") ;;
esac

echo "===== $(date '+%Y-%m-%d %H:%M:%S') : predict ${ARGS[*]:-} =====" >>predict-ihm.log
exec "$CONTENU/MacOS/predict" "${ARGS[@]}" </dev/null >>predict-ihm.log 2>&1
LANCEUR
chmod +x "$APP/Contents/MacOS/lanceur" "$APP/Contents/MacOS/predict"

# Signature ad hoc : nécessaire sur Apple Silicon et pour l'accès au réseau local.
# Pour une diffusion hors de ce Mac, signer avec un certificat « Developer ID » et notariser.
codesign --force --deep --sign "${PREDICT_SIGNATURE:--}" "$APP"
codesign --verify --deep --strict "$APP"

# 3. Image disque .dmg -------------------------------------------------------
DMG="$DIST/$NOM-$VERSION.dmg"
echo "==> $DMG"
TMP_DMG="$(mktemp -d)"
ditto --norsrc --noextattr "$APP" "$TMP_DMG/$NOM.app"
ln -s /Applications "$TMP_DMG/Applications"
rm -f "$DMG"
hdiutil create -quiet -volname "$NOM $VERSION" -srcfolder "$TMP_DMG" -fs HFS+ -format UDZO "$DMG"
rm -rf "$TMP_DMG"

# 4. Paquet .pkg -------------------------------------------------------------
PKG="$DIST/$NOM-$VERSION.pkg"
echo "==> $PKG"
TMP_PKG="$(mktemp -d)"
mkdir -p "$TMP_PKG/racine"
ditto --norsrc --noextattr "$APP" "$TMP_PKG/racine/$NOM.app"
pkgbuild --quiet --analyze --root "$TMP_PKG/racine" "$TMP_PKG/composants.plist"
# Toujours installer dans /Applications, même si une copie existe ailleurs.
/usr/libexec/PlistBuddy -c "Add :0:BundleIsRelocatable bool false" "$TMP_PKG/composants.plist"
pkgbuild --quiet --root "$TMP_PKG/racine" --component-plist "$TMP_PKG/composants.plist" \
    --identifier "$IDENTIFIANT" --version "$VERSION" --install-location /Applications \
    "$TMP_PKG/composant.pkg"
productbuild --quiet --package "$TMP_PKG/composant.pkg" "$PKG"
rm -rf "$TMP_PKG"

echo
echo "Terminé :"
ls -lh "$DMG" "$PKG"
