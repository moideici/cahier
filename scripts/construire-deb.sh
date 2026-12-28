#!/usr/bin/env bash
# Construit le paquet de Cahier pour Linux Mint (et les distributions Debian).
# Usage : ./scripts/construire-deb.sh   → dist/cahier_<version>_<architecture>.deb
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --workspace --bins
cible="${CARGO_TARGET_DIR:-target}/release"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(dpkg --print-architecture)

racine=$(mktemp -d)
trap 'rm -rf "$racine"' EXIT
chmod 755 "$racine"

install -Dm755 -t "$racine/usr/bin" "$cible/cahier" "$cible/cahier-mcp"
install -Dm644 -t "$racine/usr/share/applications" linux/cahier.desktop
install -Dm644 -t "$racine/usr/share/mime/packages" linux/cahier.xml

icones="$racine/usr/share/icons/hicolor"
for taille in 16 20 24 32 40 48 64 128 256; do
    install -Dm644 "design/logo/cahier-$taille.png" "$icones/${taille}x$taille/apps/cahier.png"
    install -Dm644 "design/logo/document-$taille.png" \
        "$icones/${taille}x$taille/mimetypes/application-x-cahier.png"
done

doc="$racine/usr/share/doc/cahier"
install -Dm644 LICENSE "$doc/copyright"
install -m644 -t "$doc" crates/cahier-layout/assets/fonts/OFL-*.txt
install -m644 crates/cahier-math/assets/OFL-STIX.txt "$doc/"
install -m644 crates/cahier-app/assets/emoji/LICENSE "$doc/LICENSE-CLDR"

mkdir -p "$racine/DEBIAN"
cat > "$racine/DEBIAN/control" <<FIN
Package: cahier
Version: $version
Architecture: $arch
Maintainer: moideici
Section: editors
Priority: optional
Depends: libc6, libgcc-s1, libfontconfig1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libegl1, libvulkan1 | libgl1, hunspell-fr | hunspell-fr-classical, hunspell-en-us, xdg-utils
Recommends: hunspell-it, mesa-vulkan-drivers, xdg-desktop-portal-gtk | zenity
Description: Traitement de texte pour les cours
 Format ouvert .dpr, maths saisies comme dans Word, serveur MCP intégré.
FIN

mkdir -p dist
dpkg-deb --root-owner-group --build "$racine" "dist/cahier_${version}_$arch.deb"
