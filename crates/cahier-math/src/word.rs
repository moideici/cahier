//! Ce que Cahier suppose de Word sans l'avoir observé.
//!
//! L'oracle (`docs/etude/maths-cas-oracle.json`) ne couvre que la conversion d'un texte entier :
//! par COM, `TypeText` ne déclenche ni correction automatique ni construction. Tout ce qui suit
//! vient de la documentation, d'UnicodeMath ou d'un choix, et reste à vérifier au clavier.
//!
//! ## Frappe
//! - L'espace construit **tout** ce qui précède d'un coup. Word construirait un niveau par espace
//!   (`a^b^c` en demanderait deux).
//! - Un opérateur, une relation, `,` ou `;` construit ce qui précède dans la parenthèse ouverte.
//!   Ne construisent pas : `.`, `)`, la virgule après un chiffre, un signe après `^ _ / √`.
//! - `->`, `<=`, `+-`… sont remplacés dès le second caractère (Word attend peut-être le suivant).
//! - L'antislash du nom suivant délimite aussi le précédent (`\sqrt\Delta`).
//! - `\nom` suivi d'un espace qui donne un opérateur construit aussi ce qui le précède.
//! - Une espace qui ne construit rien reste dans l'équation.
//! - Après `sin `, `∫ `, `∑_… ` ou `√ `, le curseur est dans la case de l'argument ; tout ce qu'on
//!   tape y reste (`cos x+1` écrit `cos(x+1)`). Une **seconde** espace (ou →) en sort. La sortie
//!   à l'espace est un choix de Cahier : Word n'offre sûrement que →.
//! - Une relation (`=`, `<`, `≤`, `→`…) tapée dans l'argument d'une fonction, d'un grand opérateur
//!   ou d'une racine en sort, comme le `)` d'une parenthèse ouverte dehors (`(sin x)`). Choix de
//!   Cahier : il est possible que Word garde ces signes dans l'argument.
//! - `||` devient `‖` en début d'expression ou pour fermer un `‖`.
//! - Le caractère tapé après `ℝ` ou après un texte entre guillemets redevient une lettre de maths.
//! - Les parenthèses d'un objet `( )` déjà construit sont gardées s'il devient numérateur.
//!
//! ## Retour arrière et Suppr
//! - Après une structure : elle est d'abord sélectionnée, puis supprimée (`cahier-core`).
//! - Dans une case vide : la structure se défait (fraction : reste l'autre terme ; exposant ou
//!   indice : reste la base ; borne : masquée ; ligne ou colonne vide : retirée).
//! - Au début d'une case remplie : le curseur passe à la case précédente ; deux lignes d'un
//!   système se rejoignent.
//! - Word sait aussi, dans certains cas, rendre la forme linéaire (parenthèse effacée) : non fait.
//!
//! ## Entrée, Tab, `&`, `@`
//! - Entrée : ligne de plus dans un système (le reste de la ligne y passe) ou une matrice.
//! - Tab : case suivante, ligne de plus après la dernière ; hors tableau, argument suivant puis
//!   sortie. Maj+Tab remonte.
//! - `@` dans une matrice ou un système construit ouvre une ligne, `&` dans une matrice une
//!   colonne.
//!
//! ## Format linéaire
//! - Il ne reprend pas toujours le texte de Word : ni espace de confort (`(b^c )`), ni `⒨` ou `Ⓒ`.
//! - La couleur, le gras et les styles de lettres (hors `ℝ` et texte normal) sont perdus en
//!   linéaire, ainsi que les propriétés sans écriture linéaire (`grow`, `ctrl`…).
//! - Un délimiteur sans un de ses deux signes, autre que `{…┤`, ne se relit pas.
//! - Les crochets à l'envers des intervalles construits depuis le ruban se relisent en texte.
//!
//! ## Pas fait
//! - Saisie LaTeX (`\frac{a}{b}`, environnements), `Alt+X` / `Alt+C`, coupure des équations
//!   longues.
//! - Extensions de Cahier absentes de ce Word : `\bmatrix` `\vmatrix` `\Bmatrix` `\choose`
//!   `\over`.
