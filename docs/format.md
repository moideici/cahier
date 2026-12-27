# Format `.dpr`, version 1.0 (brouillon)

Figé à la fin du jalon J5, pas avant : d'ici là il peut changer sans migration. La courbe (premier composant) peut encore le faire évoluer jusqu'à J6.

Le mot « DOIT » engage tout programme qui lit ou écrit ce format.

## 1. Conteneur

Un fichier `.dpr` est une archive ZIP. La forme **dépliée** (un dossier contenant les mêmes entrées) est équivalente ; déplier puis plier ne perd rien.

```
mimetype                     1re entrée, non compressée
manifest.json
document.json
styles.json
annotations.json             facultatif
media/<sha256>.<ext>         images, sons, images de repli
source/original.docx         seulement après un import
preview.png                  facultatif
```

### Signature

`mimetype` contient exactement `application/vnd.dpr.document+zip`, sans saut de ligne, stocké sans compression ni champ supplémentaire. Un lecteur DOIT reconnaître le format ainsi, jamais par l'extension (`.dpr` est aussi celle des projets Delphi, qui sont du texte) :

| Octets | Valeur |
|---|---|
| 0 à 3 | `50 4B 03 04` |
| 30 à 37 | `mimetype` |
| à partir de 38 | `application/vnd.dpr.document+zip` |

Le type MIME n'est pas enregistré à l'IANA.

## 2. Écriture canonique

- JSON en UTF-8 sans BOM, fins de ligne LF, une LF finale.
- **Aucune normalisation Unicode** (NFC changerait certains symboles mathématiques).
- Aucun espace ni retrait. Seule coupure de ligne : avant chaque élément d'un tableau `blocks`, à toute profondeur. Un bloc simple tient donc sur une ligne.
- Ordre des clés et écriture des nombres et des chaînes : ceux de la [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) (tri à toute profondeur), clés inconnues comprises. Les exemples de ce document sont présentés dans un ordre de lecture. Ni `NaN`, ni infini, ni `-0`.
- Valeurs par défaut omises.
- ZIP : `mimetype`, puis entrées triées par nom, date fixe (01/01/1980). Seuls les octets **décompressés** de chaque entrée sont garantis identiques : la compression dépend de la bibliothèque.
- Enregistrement atomique : fichier temporaire puis renommage.

## 3. Conventions

- **Positions** (curseur, sélection, MCP) : en scalaires Unicode. Un emoji composé (`👨‍👩‍👧`, `👍🏽`) en compte plusieurs ; le curseur et l'effacement de l'application le traitent comme un seul caractère. Il se stocke tel quel dans le texte ou les maths, sans champ propre ; il est dessiné avec la police d'emojis de la machine (`Segoe UI Emoji`, lue sur place, jamais copiée).
- **Identifiants** : préfixe et 8 caractères `[a-z2-7]` aléatoires : `d_` document, `s_` section, `b_` bloc, `n_` nœud de maths, `e_` étape, `c_` commentaire, `f_` note. Uniques dans le document, jamais réattribués.
- **Longueurs** en points. **Durées** en millisecondes. **Dates** ISO 8601 UTC.
- **Couleurs** `#RRGGBB` ou `@nom` (jeton du thème).
- **Clés** en anglais.
- **Révision d'un bloc** : les 12 premiers caractères hexadécimaux du SHA-256 de sa forme canonique **sans aucun champ `ooxml`**, à toute profondeur. Blocs enfants et champs inconnus comptent ; aucune coupure de ligne dans la forme hachée. Elle n'est pas stockée. Vecteur de test : `tests/corpus/revision.json`.

## 4. `manifest.json`

```json
{"format":"dpr","version":"1.0","id":"d_k7m2q9xa","title":"Vecteurs","lang":"fr-FR","created":"2026-12-27T14:00:00Z","modified":"2026-12-27T14:05:00Z","requires":{"core.curve":1},"entries":{"document.json":"sha256:…","styles.json":"sha256:…"}}
```

`requires` liste les types de composants utilisés et leur version. `entries` donne l'empreinte de chaque entrée sauf `mimetype` et `manifest.json` ; une différence est signalée, elle n'empêche pas l'ouverture.

## 5. `document.json`

```json
{"sections":[{"id":"s_aaaaaaaa","page":{"size":"A4","margins":[71,71,71,71]},"blocks":[
{"id":"b_aaaaaaaa","t":"p","style":"heading1","c":["Somme de deux vecteurs"]},
{"id":"b_bbbbbbbb","t":"p","c":["Relation de ",["Chasles",{"b":true,"hl":"#FFFF00"}]," : ",{"m":[{"o":"acc","chr":"⃗","e":["u"]},"=0"]}]},
{"id":"b_cccccccc","t":"math","m":["x=",{"o":"f","num":["−b±",{"o":"rad","degHide":true,"e":[{"o":"sSup","e":["b"],"sup":["2"]},"−4ac"]}],"den":["2a"]}],"lin":"x=(−b±√(b^2−4ac))/2a"}
]}],"notes":{}}
```

`notes` : objet `{"f_…":{"kind":"foot"|"end","blocks":[…]}}` ; l'appel est le segment `{"note":"f_…"}`.

### Section

`id`, `page` (`size` : `A4`, `A5`, `letter` ou `[largeur,hauteur]` ; `orientation` ; `margins` : haut, droite, bas, gauche ; `columns` : `{count,gap}` ; `headerDistance`, `footerDistance` : 35,4 par défaut), `header`, `footer` (objets `{blocks}`, avec variantes `first` et `even` facultatives), `blocks`.

### Blocs

Champs communs : `id`, `t`, `style`, `par` (surcharges de paragraphe), `list` (`{id,level,restart?}` : `restart` reprend la numérotation à ce nombre), `ooxml` (§ 11).

| `t` | Champs |
|---|---|
| `p` | `c` : segments |
| `math` | `m` : séquence ; `jc` ; `number` ; `lin` (cache) |
| `table` | `cols` : largeurs ; `rows` : `[{header?,cells:[{colspan?,rowspan?,fill?,borders?,blocks}]}]` |
| `image` | `src` (`media/…`), `width`, `height` (taille affichée, après rognage, avant rotation), `crop` (`[gauche, haut, droite, bas]`, fractions rognées), `rot` (degrés, sens des aiguilles), `alt`, `caption` (segments), `float` |

`float` = `{wrap, x, y, rel?}`. Sans `float`, l'image est alignée sur le texte. `wrap` : `square` (le texte la contourne), `topBottom`, `behind`, `front`. `rel: "column"` (images habillées par Cahier) : `x` part de la colonne, `y` du haut du paragraphe qui suit le bloc ; le texte contourne réellement le cadre en `square`. `rel: "paragraph"` (image en ligne ancrée) : comme au § 5. Sans `rel` : coordonnées de la page, sans contournement. Les mêmes `crop` et `rot` valent pour une image en ligne (`img`).
| `callout` | `kind` (`definition`, `theorem`, `property`, `corollary`, `method`, `proof`, `example`, `remark`, `warning`, `exercise`, `solution`, `keypoint`, `date`, `person`, `quote`, `device`), `title` (segments), `folded`, `blocks` |
| `code` | `language`, `text` |
| `toc` | `levels` ; le contenu est recalculé |
| `break` | `kind` : `page` ou `column` |
| `component` | § 8 |

Les titres sont des `p` de style `heading1` à `heading9` ; les listes sont des `p` avec `list`, à plat comme dans Word. Une nouvelle section est une nouvelle entrée de `sections`.

### Paragraphe (`par`)

`align` (`left`, `center`, `right`, `justify`, `distribute`), `indentLeft`, `indentRight`, `indentFirst`, `spaceBefore`, `spaceAfter`, `line` (multiple, ou `{exact}` en points), `keepNext`, `keepLines`, `pageBreakBefore`, `widowControl` (vrai par défaut), `tabs` (`[{pos,align:"left"|"center"|"right"|"decimal",leader?:"dot"|"hyphen"|"underscore"}]`), `border` (`{top?,right?,bottom?,left?}`, chacun `{style,width,color,space?}` : `space` est la distance au texte en points ; `style` vaut `single`, `dashed`, `dotted` ou `double`), `shading` (couleur).

### Segments

Un segment est :

- une chaîne (`\t` pour une tabulation) ;
- `["texte",{marques}]` : `b`, `i`, `u` (vrai ou nom de style), `s`, `va` (`sup`, `sub`), `font`, `size`, `color`, `hl`, `style`, `link`, `lang`, `caps`, `smallCaps`, `hidden`, `spacing` (espacement entre lettres, en points) ;
- un objet en ligne : `{"m":[…]}` (équation), `{"br":true}`, `{"img":{…}}`, `{"note":"f_…"}`, `{"ref":{"to":"b_…","kind":"number"}}`, `{"field":"page"}` (`page`, `pages`, `date`), `{"term":"b_…","text":"Thalès"}` (lien entre notions).

Deux chaînes voisines de mêmes marques sont fusionnées.

`lang` (BCP 47) est la langue de vérification du passage : `fr-FR`, `en-US`, `it-IT`, ou `zxx` pour ne pas vérifier. Absente : celle du style ; le français du gabarit vaut « automatique » (le correcteur peut reconnaître un paragraphe d'une autre langue). Les fautes, les mots ignorés et le dictionnaire personnel ne sont pas dans le document.

### Objets ancrés

`{"draw":{…}}` est une forme ou une zone de texte ancrée au paragraphe, hors du flux : mêmes champs que les blocs `shape` et `textbox` (`shape`, `width`, `height`, `fill`, `stroke`, `strokeWidth`, `blocks`), plus `flipH`, `flipV`, `head`, `tail` (pointes), `rot` (degrés), `inset` (haut, droite, bas, gauche), `anchor` (`ctr`, `b`). `float` = `{wrap:"front"|"behind",x,y,rel?}` : avec `rel:"paragraph"`, `x` part de la colonne et `y` du haut du paragraphe ; sinon coordonnées de la page. Une image (`img`) accepte le même `float`.

### Réglages venus de Word

`par.contextualSpacing` (pas d'espace entre paragraphes du même style), `par.markSize` (corps d'un paragraphe vide ou d'une équation hors texte), marques de maths `color` et `size`, case `margins` (haut, droite, bas, gauche) et `valign` (`center`, `bottom`), ligne `height` (`{min}` ou `{exact}`).

`link` : `https:`, `http:`, `mailto:` ou `#b_…`. Tout autre schéma (`javascript:`, `file:`, chemin réseau) est neutralisé : le texte reste, le lien n'est pas actif.

## 6. Maths

L'arbre suit les objets OMML de Word. Une **séquence** est un tableau de : chaîne, `["texte",{marques}]`, ou **nœud** `{"o":…}`.

| `o` | Arguments (séquences) | Options |
|---|---|---|
| `f` | `num`, `den` | `type` : `bar` (défaut), `skw`, `lin`, `noBar` |
| `rad` | `deg`, `e` | `degHide` |
| `sSup`, `sSub`, `sSubSup`, `sPre` | `e`, `sup`, `sub` | `alnScr` |
| `nary` | `sub`, `sup`, `e` | `chr` (défaut ∫), `limLoc`, `subHide`, `supHide`, `grow` |
| `d` | `e` : liste de séquences | `begChr`, `sepChr`, `endChr` (vide = absent), `grow`, `shp` |
| `m` | `mr` : liste de lignes, chacune liste de séquences | `baseJc`, `mcs`, `plcHide` |
| `eqArr` | `e` : liste de séquences | `baseJc`, `maxDist` |
| `func` | `fName`, `e` | |
| `limLow`, `limUpp` | `e`, `lim` | |
| `acc` | `e` | `chr` (défaut chapeau U+0302) |
| `bar` | `e` | `pos` |
| `groupChr` | `e` | `chr`, `pos`, `vertJc` |
| `box` | `e` | `opEmu`, `noBreak`, `diff`, `aln` |
| `borderBox` | `e` | `hideTop`, `hideBot`, `hideLeft`, `hideRight`, `strikeH`, `strikeV`, `strikeBLTR`, `strikeTLBR` |
| `phant` | `e` | `show`, `zeroWid`, `zeroAsc`, `zeroDesc`, `transp` |

Marques d'un segment de maths : `scr`, `sty`, `nor` (texte droit), `lit`, `aln`, `brk`, plus `color`, `b`, `hl`. Les lettres sont stockées droites, sans style ; l'italique est appliqué à l'affichage. `ℝ` s'écrit `ℝ` et s'exporte en `R` avec `scr=double-struck`.

Tout nœud peut porter `id` (`n_…`), pour qu'une animation ou un commentaire le vise, et `ctrl` (mise en forme des signes, conservée telle quelle).

`lin` est la forme linéaire UnicodeMath : utile à la recherche, aux diffs et au MCP ; régénérable, l'arbre fait foi.

## 7. `styles.json`

```json
{"styles":{"normal":{"name":"Normal","kind":"paragraph","text":{"font":"Carlito","size":11},"par":{"spaceAfter":8,"line":1.08}},"heading1":{"name":"Titre 1","kind":"paragraph","based":"normal","next":"normal","text":{"size":16,"color":"@accent1"},"par":{"keepNext":true}}},"theme":{"colors":{"accent1":"#2F5496","ink":"#000000","paper":"#FFFFFF"},"fonts":{"body":"Carlito","heading":"Carlito","math":"Cambria Math"}},"lists":{"l1":{"levels":[{"format":"bullet","text":"•","indent":18,"start":1}]}}}
```

`kind` : `paragraph`, `character`, `table`. Un style porte aussi `list` (liste rattachée) et `hidden` (absent de la galerie) ; un niveau de liste porte `hanging` (retrait négatif de la puce) et `legal` (tous les rangs de son gabarit s'écrivent en chiffres : `1.2` sous un titre `I.`).

Les styles d'un document neuf sont ceux de `design/charte/gabarit-lecon.docx` (titres en Cambria, texte en IBM Plex Sans, étiquettes en IBM Plex Mono ; identifiants `normal`, `bodyText`, `heading1`…`heading4`, `definition`, `formula`, `warning`, `exercise`, `solution`, `quote`, `caption`, `label`, `lessonHeader`, `listBullet`…). Une image d'en-tête ou de pied avec `float` `{wrap,x,y}` est placée en coordonnées de la page.

Le fichier nomme les polices, il ne les contient pas. Une police absente est remplacée sans réécrire le fichier (Cambria, par IBM Plex Sans) ; pour les maths, `Cambria Math` (police de Microsoft, présente avec Windows) est remplacée par `STIX Two Math`. La mise en page des équations, et donc les coupures de page, peuvent alors différer.

## 8. Composants

```json
{"id":"b_dddddddd","t":"component","type":"core.curve","version":1,
"params":{"functions":[{"id":"f","expr":[{"o":"sSup","e":["x"],"sup":["2"]},"−4x+3"],"color":"@accent1"}],"view":{"x":[-1,5],"y":[-2,6]}},
"style":{"overrides":{"f":{"width":3}}},
"steps":[{"id":"e_aaaaaaaa","caption":["La parabole"],"actions":[{"do":"draw","target":"f","ms":1200}]}],
"print":{"mode":"final"},"alt":"Parabole, racines 1 et 3.",
"fallback":{"svg":"media/….svg","png":"media/….png"}}
```

- `type` + `version` désignent un type connu de l'application. `params` est validé par le schéma du type.
- Les textes sont des segments (§ 5), les expressions des séquences de maths (§ 6).
- `actions[].do` : `appear`, `disappear`, `draw`, `move`, `morph`, `rewrite`, `vary`, `count`, `highlight`, `dim`, `focus`. Autres champs : `target`, `ms`, `delay`, `start` (`with` ou `after`), `ease`, et ceux propres à l'action.
- `print.mode` : `final`, `frames`, `values`, `unfolded`, `blank`, `cards`.
- `fallback.png` et `alt` sont obligatoires, `fallback.svg` facultatif. Le PNG est rendu par le moteur de l'application (le serveur MCP utilise le même), étiquettes en maths comprises. Il ne sert que si le type ou la version sont inconnus ; sinon on redessine depuis `params`.
- Un type inconnu : afficher le repli, **conserver le bloc intact**.
- Aucun script, HTML, CSS libre ni adresse distante n'est admis.

## 9. `annotations.json`

```json
{"comments":[{"id":"c_aaaaaaaa","block":"b_bbbbbbbb","quote":"Chasles","occurrence":1,"author":"moi","date":"2026-12-27T14:00:00Z","c":["à revoir"],"replies":[],"resolved":false}]}
```

## 10. Ce qui n'est pas dans le fichier

Historique d'annulation et lots du MCP, points de reprise, progression de révision, marques « pas compris » posées sur le téléphone, préférences, droits d'accès de l'IA. Ils sont locaux, indexés par l'identifiant du document.

## 11. Après un import `.docx`

`source/original.docx` garde l'original. Un fragment non compris est conservé dans `ooxml` : `{"xml":"…","of":"<révision du bloc>"}` ; il n'est réémis à l'export que si le bloc n'a pas changé. Ce fragment n'est jamais interprété à l'affichage. `of` se calcule par n'importe qui et ne prouve rien : à l'export, le fragment est filtré comme une entrée hostile (liste d'éléments admis ; aucune relation `r:…`, aucun objet OLE, `altChunk` ou champ vers l'extérieur).

## 12. Versions

- `version` = `majeur.mineur`. Mineur : ajouts qu'un ancien lecteur ignore. Majeur : migration.
- Champs, blocs et entrées inconnus DOIVENT être conservés à la réécriture.
- Majeur supérieur à celui de l'application : lecture seule.
- Migrations en fonctions pures chaînées ; l'ancien fichier est copié avant le premier enregistrement.
- `tests/corpus/` garde un fichier par version publiée ; chacun doit s'ouvrir pour toujours.
- Un schéma JSON accompagne chaque version (`crates/cahier-core/schema/`), à écrire en J0.

## 13. Lecture défensive

Un lecteur DOIT refuser les chemins absolus ou contenant `..`, les entrées en double, plus de 5 000 entrées, plus de 500 Mo décompressés, une imbrication de plus de 64 niveaux, la clé `__proto__` (dangereuse pour un lecteur écrit en JavaScript). Un SVG est dessiné comme une image : aucun script exécuté, aucune ressource externe chargée. Valeurs de départ, à ajuster à l'usage.

Il valide aussi les valeurs avant tout usage dans un style : couleur `#RRGGBB` ou `@nom`, police de 64 caractères au plus (lettres, chiffres, espaces, tirets), nombres finis et bornés. Les schémas de lien du § 5 s'appliquent.
