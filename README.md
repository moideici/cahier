# Cahier

Traitement de texte pour les cours, en Rust natif. Nom provisoire.

- Format ouvert `.dpr` (zip et JSON), décrit dans [docs/format.md](docs/format.md).
- Maths saisies comme dans Word : mêmes noms, mêmes raccourcis.
- Serveur MCP intégré : un assistant peut tout faire dans le document ([docs/mcp.md](docs/mcp.md)).
- Import des `.docx`, export PDF, correction orthographique et automatique, images, emojis.

Windows pour l'instant. Pas encore : export `.docx`, lecture sur Android, composants animés.

## Construire

```sh
cargo run --release -p cahier-app
```

`scripts/installer.ps1` installe l'application et l'associe aux `.dpr`.

La police Cambria Math est lue dans Windows ; elle n'est pas fournie.

## Licences

Code sous [licence MIT](LICENSE). Polices embarquées (IBM Plex, Space Grotesk, STIX Two Math)
sous OFL, textes à côté des fichiers. Noms d'emojis issus d'Unicode CLDR
([licence](crates/cahier-app/assets/emoji/LICENSE)).

Les tables de `docs/reference-word/` (noms de symboles et raccourcis clavier) ont été relevées
dans Microsoft Word pour la compatibilité. Word est une marque de Microsoft, sans lien avec ce projet.
