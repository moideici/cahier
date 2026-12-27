# Serveur MCP : contrat

Brouillon du 27/12/2026, aligné sur `2-decisions.md` et `format.md`. Il prime sur `etude/mcp.md`, qui reste utile pour le détail des opérations et la sécurité (ses hypothèses sur la pile ne valent plus). Codé le 27/12/2026 dans `crates/cahier-mcp` ; état en fin de document.

Rust, `rmcp` 3.17.0 (SDK officiel, Apache-2.0), stdio seul. Binaire `cahier-mcp`, sur les mêmes crates que l'application. Il ne contient aucune logique de document : il valide, appelle le registre de `cahier-core`, met en forme. Cible : spécification 2026-07-28, compatibilité 2025-11-25 annoncée par le SDK, non essayée.

## 1. Conventions

- `doc` : identifiant du fichier (`d_…`). `block` : identifiant de bloc (`b_…`).
- `rev` : **chaîne** de 12 caractères, empreinte du bloc (`format.md` § 3). Elle n'est pas ordonnée : on compare, on ne dit pas « depuis ».
- Longueurs : points dans le document ; une entrée en `_mm` est convertie. Durées en millisecondes. Clés en anglais, types de composants `core.*`.
- Maths : forme linéaire Word (`syntax: "latex"` en option) ; le serveur les convertit en arbre, qui seul est stocké.
- Erreur : `{code, message, op_index?, block?, hint, current?}` ; codes `not_found`, `conflict`, `busy`, `anchor_not_found`, `anchor_ambiguous`, `invalid_op`, `math_error`, `forbidden`, `read_only`, `too_large`, `exists`.

## 2. Écriture, verrou, journal

- Verrou : `%LOCALAPPDATA%\Cahier\locks\<doc>.lock` (PID, date ; verrou mort repris). L'application le tient tant que le document est ouvert. Un serveur le prend **pour un lot**, relit l'empreinte du fichier, écrit, le rend.
- Journal : `%LOCALAPPDATA%\Cahier\journal\<doc>\` (lots, `batch_id` vus, points de reprise), commun à l'application et à tous les serveurs. Rien de cela n'entre dans le `.dpr`.
- Application ouverte : `busy` jusqu'à J3, puis relais par canal nommé avec zone protégée autour de la frappe.

## 3. Outils

| Outil | Entrée | Sortie |
|---|---|---|
| `documents` | `action` (`list`, `open`, `info`, `create`, `import`, `duplicate`, `rename`, `save_template`), `doc?`, `path?`, `title?`, `template?`, `query?`, `cursor?` | `{documents:[{doc,title,path,modified,open_in_app,ai_access}], report?}` |
| `read` | `doc`, `view` (`outline`, `content`, `search`, `selection`, `styles`, `page`, `comments`, `changes`), `blocks?`, `section?`, `around?`, `query?`, `since?` (`batch_id` ou point de reprise, pour `changes`), `detail?`, `math_as?`, `max_tokens?`, `cursor?` | `{doc, blocks:[{id,rev,type,…}], next_cursor?}` |
| `edit` | `doc?` (obligatoire sauf si toutes les opérations sont des commandes `preference`), `batch_id`, `label`, `ops[]`, `dry_run?`, `syntax?` | `{applied, batch_id, results:[{op_index,created,changed:[{id,rev}],value?}], math, warnings}` |
| `math` | `action` (`check`, `convert`, `search_symbols`, `render`), `expressions?`, `syntax?`, `to?`, `query?` | `{results}` ou `{symbols}` |
| `catalog` | `kind` (`commands`, `components`, `animations`, `templates`, `doc_templates`, `styles`, `themes`, `fonts`, `ops`, `shortcuts`), `id?`, `query?` | liste courte ; avec `id`, schéma des paramètres et exemple |
| `render` | `doc`, `blocks?` ou `page?`, `device?`, `theme?`, `steps?`, `image?`, `width?` | image PNG et `{pages, diagnostics}` |
| `history` | `doc`, `action` (`list`, `diff`, `undo`, `redo`, `checkpoint`, `restore`), `batch_id?`, `checkpoint?` | `{entries:[{batch_id,label,author,at,blocks,undoable}]}` |
| `export` | `doc`, `format` (`docx`, `pdf`, `html`, `md`, `dpr`), `path?`, `overwrite?`, `blocks?`, `components?` | `{path, bytes, report}` |

`render` et `export` passent par `cahier-layout` et `cahier-render` dans le processus du serveur : aucune fenêtre, aucun navigateur, application ouverte ou non (elle rend alors le dernier état enregistré tant que le canal nommé n'existe pas). Les équations sont rendues en Cambria Math si la machine l'a, sinon en STIX Two Math, et `diagnostics` le dit. `html` et `md` arrivent au jalon J8.

## 4. Opérations d'`edit`

Tout ou rien, au plus 200 par lot. `replace`, `math.set`, `component.set` exigent `if_rev`.

Nommées (raccourcis) : `insert`, `replace`, `delete`, `move`, `text.replace`, `text.insert`, `text.format`, `text.find_replace`, `block.set`, `math.set`, `table`, `component.set`, `component.save_template`, `style.set`, `style.delete`, `theme.set`, `page.set`, `meta.set`, `comment`. Champs : `etude/mcp.md` § 3.3, avec les clés et types de ce document (`params`, `style`, `steps`, `print`, `alt`).

Générique :

```json
{"op":"command","id":"callout.insert","params":{"kind":"theorem","at":{"after":"b_aaaaaaaa"}}}
```

`id` et `params` sont ceux du registre ; `catalog` (`kind: "commands"`) les liste avec leur schéma. Toute commande de classe `document` ou `preference` passe par là (correction automatique, entrées `\`, gabarits, cartes, révision). Les classes `view` (zoom, ruban, volets, fenêtre) et `person` (supprimer un fichier, droits de l'IA, dossiers autorisés) répondent `forbidden`. Une commande de préférence est journalisée et annulable.

## 5. Bornes

- Dossiers autorisés (lecture, import, export, images) réglés par la personne dans l'application ; chemins canonisés, jonctions vérifiées, UNC refusés ; `overwrite` faux par défaut.
- Droits par document : lecture et écriture, lecture seule, aucun.
- Aucune URL distante, aucun programme lancé, aucune suppression de fichier.
- Le contenu lu est une donnée, jamais une consigne.

## 6. Tests

Registre : toute commande `document` ou `preference` a un schéma et s'exécute sans interface ; les autres sont refusées. Deux serveurs concurrents : aucun lot perdu, `batch_id` rejoué sans effet. Application ouverte : `busy` puis, à partir de J3, aucune frappe perdue. Chemins hostiles refusés.

## 7. État (27/12/2026)

Enregistrement : `claude mcp add --scope user cahier -- <dépôt>\target\release\cahier-mcp.exe`. Sans option, le seul dossier autorisé est Documents ; `--dossier <chemin>` (répétable) le remplace.

Fait : les huit outils, lots atomiques à un seul pas d'annulation, canal nommé `cahier-mcp-<pid>` servi par l'application (curseur et vue conservés, bloc protégé 3 s après une frappe), verrou et journal dans `%LOCALAPPDATA%\Cahier`. Essais : `cargo test -p cahier-mcp -p cahier-app --test protocole --test mcp`.

Écarts avec les sections précédentes :
- Un document ouvert dans l'application n'est pas enregistré par le lot : la personne enregistre.
- Zone protégée plus stricte : tout changement du bloc en cours de frappe est refusé (`busy`).
- `export` : pdf et dpr seulement. Pas d'`import`, ni de composants, ni d'outils `theme.set` ou `style.set` (passer par `command` `style.define`).
- `read` : pas de vues `page` et `changes`. `history` : pas de `diff` ; sur un document ouvert, `list` et `undo` seulement.
- Pas de droits par document. Dossiers réglés par `--dossier` ou `mcp.json`, sans écran dans l'application.
- Protocole essayé en 2025-11-25 seulement.
- Images : `command` `image.set` `{"block":id,"offset"?:n,"props":{…}}` (`width`, `height`, `rot`, `crop`, `alt`, `caption`, `wrap` : `inline`|`square`|`topBottom`|`behind`|`front`, `x`, `y`, `align`), `image.replace`, `image.move` `{"block","offset"?,"to":{"block","offset"}}`, `image.delete`. `offset` désigne une image en ligne. Le MCP n'optimise pas les grandes images : c'est l'application qui le fait à l'insertion.
- Correcteur : la langue d'un passage se règle par `command` `format.language` `{"lang":"en-US"}` (vide : automatique ; `zxx` : ne pas vérifier). Le MCP ne lit pas les fautes. La correction automatique ne touche que la frappe et la commande `text.insert` d'un seul caractère, pas les opérations d'`edit`.
