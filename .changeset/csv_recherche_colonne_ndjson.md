---
default: minor
---

# CSV : chercher une colonne par son titre, et les fichiers NDJSON en couleurs

Le tableau des fichiers CSV a un champ **Chercher une colonne** : il ne montre que les colonnes dont le titre contient le texte tapé, sans tenir compte de la casse. Une colonne sans titre, ou un fichier sans ligne d'en-tête, se cherche par sa lettre (`A`, `B`, … `AA`). Le tri reste celui choisi, et les largeurs du tableau entier reviennent quand le champ est vidé.

Les fichiers `.ndjson` et `.jsonl` (une valeur JSON par ligne) sont colorés comme du JSON et prennent son icône.
