# Cahier

Traitement de texte pour les cours, en Rust natif. Nom provisoire.

- Format ouvert `.dpr` (zip et JSON), décrit dans [docs/format.md](docs/format.md).
- Maths saisies comme dans Word : mêmes noms, mêmes raccourcis.
- Serveur MCP intégré : un assistant peut tout faire dans le document ([docs/mcp.md](docs/mcp.md)).
- Import des `.docx`, export PDF, correction orthographique et automatique, images, emojis.

Windows et Linux (Linux Mint 27 Xfce visé). Pas encore : export `.docx`, lecture sur Android,
composants animés.

## Construire

```sh
cargo run --release -p cahier-app
```

### Windows

`scripts/installer.ps1` installe l'application et l'associe aux `.dpr`.
La police Cambria Math est lue dans Windows ; elle n'est pas fournie.

### Linux Mint

```sh
sudo apt install build-essential libfontconfig1-dev libxkbcommon-dev
./scripts/construire-deb.sh
sudo apt install ./dist/cahier_*.deb
```

Le paquet associe les `.dpr` à Cahier. Le serveur MCP est `/usr/bin/cahier-mcp`.

Différences avec Windows :

- Les titres sont en Caladea (mêmes dimensions que Cambria) et les maths en STIX Two Math,
  sauf si les polices de Microsoft sont installées.
- Le correcteur lit les dictionnaires Hunspell (`hunspell-fr`, `hunspell-en-us`).
- L'importation de la correction automatique de Word n'existe pas.
- Les données sont dans `~/.local/share/cahier`.

## Licences

Code sous [licence MIT](LICENSE). Polices embarquées (IBM Plex, Space Grotesk, Caladea, STIX Two Math)
sous OFL, textes à côté des fichiers. Noms d'emojis issus d'Unicode CLDR
([licence](crates/cahier-app/assets/emoji/LICENSE)).

Les tables de `docs/reference-word/` (noms de symboles et raccourcis clavier) ont été relevées
dans Microsoft Word pour la compatibilité. Word est une marque de Microsoft, sans lien avec ce projet.
