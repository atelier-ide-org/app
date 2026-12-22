---
default: minor
---

# Alt+Entrée propose une trentaine d'intentions de plus, comme IntelliJ

Sur les conditions : inverser les opérandes d'une comparaison, appliquer la loi de De Morgan, inverser la condition d'un `if` (les blocs s'échangent), fusionner ou séparer des `if` imbriqués, transformer `else { if … }` en `else if`, renvoyer la condition au lieu de `true` et `false`, retirer le `else` superflu après un `return`. Sur les instructions : séparer ou joindre une déclaration et son affectation, mettre la valeur d'un appel dans une variable locale, utiliser ou développer une affectation composée (`x += 1`), convertir une fonction fléchée en fonction et l'inverse, mettre ou retirer les accolades d'une fonction fléchée, parcourir les éléments au lieu des index (`for…of`, `for (var x : liste)`), ajouter `await` (et `async` à la fonction), rendre une fonction `async`, envelopper une valeur Rust dans `Some(…)` ou `Ok(…)`, remplacer `.unwrap()` par `?`, trier les imports, joindre une ligne à la suivante. Sur les littéraux : une concaténation devient un gabarit de chaîne (JavaScript), un `format!` (Rust) ou une f-string (Python), `.format(…)` devient une f-string, les arguments de `format!` et `println!` entrent dans la chaîne, chaînes brutes, base d'un nombre (hexadécimal, décimal, binaire, octal) et casse de son suffixe (`10L`, `1.5f`).
