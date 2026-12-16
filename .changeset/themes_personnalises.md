---
default: minor
---

# Des thèmes à vous : couleurs, composants, et le clair ou le sombre du système

Un thème n'est plus seulement l'un des trois d'Atelier : c'est un fichier JSON du dossier `themes` du dossier de données d'Atelier. Il ne dit que ce qui diffère de son thème de base (`"base": "Islands Dark"`, `"Dark"` ou `"Islands Light"`), et Atelier le relit à chaque enregistrement : la fenêtre change pendant que vous l'écrivez.

Un thème règle les couleurs de l'interface (`colors`), du code (`syntax`) et du terminal (`terminal`), et l'allure de chaque composant (`components`) : bouton, bouton principal, bouton à icône, case à cocher, bouton radio, champ, liste déroulante, ligne de liste, onglet, île, menu, fenêtre, barre de défilement, étiquette. Pour chacun, sa forme et ses tailles (rayon, hauteur, marges, épaisseur de bordure, ombre) et ses couleurs dans chaque état (au repos, survolé, appuyé, sélectionné). Une couleur de composant est la sienne (`"#RRGGBB"`) ou le nom d'une couleur de l'interface (`"accent"`), qu'elle suit alors.

```json
{
  "name": "Minuit",
  "base": "Islands Dark",
  "colors": { "accent": "#7C5CFF" },
  "components": {
    "button": { "radius": 14, "height": 32, "background": "accent", "text": "#FFFFFF" },
    "tab": { "radius": 0 }
  }
}
```

Dans **Paramètres › Apparence**, **Nouveau thème…** crée ce fichier avec toutes les couleurs et tous les composants du thème en cours et l'ouvre dans l'éditeur, **Ouvrir le dossier des thèmes** y mène, et ce qu'un fichier a de faux (une clé inconnue, une couleur ou une taille mal écrite) est dit sous les boutons, le reste du thème étant gardé. Vos thèmes rejoignent ceux d'Atelier dans la liste et dans le menu **Affichage › Thème**.

**Suivre le système** prend un thème clair et un thème sombre, au choix, et passe de l'un à l'autre quand le système change.

Vos thèmes voyagent avec vos réglages : ils sont dans le fichier exporté et dans le dossier de synchronisation.

Atelier a maintenant trois thèmes, chacun dans plusieurs colorations :

- **Islands**, l'allure d'Atelier jusqu'ici ;
- **Material**, aux formes de Material Design (boutons en pilule, fenêtres très arrondies, lignes de liste sur toute la largeur), avec les icônes Material Symbols de Google et Roboto Mono pour le code ;
- **Cuboid**, tout en angles droits, bordures épaisses et ombres nettes.

Le thème donne les formes, la **coloration** donne les couleurs de l'interface, du code et du terminal : Dark, Light, Dark High Contrast, Light High Contrast, Dracula, Monokai, Nord, One Dark, Solarized Dark, Solarized Light et GitHub Light (et Classic Dark pour Islands, l'ancien thème « Dark »). Les deux se choisissent dans **Paramètres › Apparence** et dans **Affichage › Thème**. Changer de thème garde la coloration.

Les thèmes d'Atelier sont eux-mêmes des fichiers, qui servent de modèle : `src/themes/builtin/<thème>/theme.json` pour les composants, et `src/themes/builtin/<thème>/schemes/` pour ses colorations. La base d'un thème à vous se nomme par les deux : `"base": "Material Dracula"`.

Le composant `menu` vaut pour tous les menus, ceux du clic droit comme ceux du menu principal (☰) : la marge du menu, la hauteur, les coins et le survol de ses entrées, ses séparateurs, ses coins et son ombre.

Les thèmes vont aussi jusqu'au code : les popups de l'éditeur (complétion, documentation, paramètres, listes d'actions : `popup`), le curseur et les aperçus de couleurs (`editor`), les blocs encadrés des pages et des fenêtres d'outils (`card`) et les boutons des fenêtres d'outils (`tool_button`) prennent leurs formes dans le thème.

Un thème a aussi ses polices et ses icônes :

```json
{
  "name": "Minuit",
  "base": "Islands Dark",
  "fonts": { "interface": "Inter", "code": "Roboto Mono" },
  "icons": "minuit-icones"
}
```

- `fonts` nomme la police de l'interface et celle du code : une police d'Atelier (Roboto Mono les rejoint) ou une police installée depuis **Paramètres › Polices**. Sans elle, la police reste celle des paramètres. Pour garder vos polices quel que soit le thème, décochez **Utiliser les polices du thème** dans **Paramètres › Polices**.
- `icons` est un dossier à côté du fichier du thème, avec les icônes qu'il dessine à la place de celles d'Atelier, nommées comme elles : `search.svg` pour tous les thèmes, `search.dark.svg` et `search.light.svg` pour les sombres ou les clairs (SVG ou PNG). Celles que le dossier n'a pas restent celles d'Atelier, et la fenêtre suit le dossier pendant que vous le remplissez. `"icons": "Material"` reprend les icônes du thème Material, `""` celles d'Atelier.

Les icônes de Material servent de modèle : `src/themes/builtin/material/icons/`.
