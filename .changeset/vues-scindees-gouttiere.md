---
default: patch
---

# La gouttière des vues scindées est celle de l'éditeur principal

Un fichier ouvert dans un autre groupe d'éditeurs montre la même gouttière que dans l'éditeur principal : marques de modification Git, icônes d'exécution (tests, `main`, requêtes HTTP, Dockerfile et services Compose), barres de couverture, annotations Git, points d'arrêt et ligne d'exécution du débogueur, et le menu de la gouttière. Un clic sur une icône d'exécution ou une entrée du menu agit sur le fichier de cette vue, pas sur celui de l'éditeur actif. Les deux éditeurs construisent leur gouttière au même endroit, pour rester identiques.
