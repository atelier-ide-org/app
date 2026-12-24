# Changelog

Every version of Atelier IDE. The entries come from the files of `.changeset/` (see [Versions & releases](https://atelier-ide-org.github.io/docs/contributing/releases)).

## 0.9.0 (2026-12-24)

### Features

- Ctrl+O (Redéfinir les méthodes) marche aussi en TypeScript et JavaScript : la liste à cocher propose les méthodes et accesseurs des classes de base, écrits dans la classe au curseur avec un appel à `super` (et `override` quand le `tsconfig.json` active `noImplicitOverride`).

#### Corrections automatiques avant un commit

Les options du commit (roue dentée de la fenêtre Commit) proposent, comme IntelliJ, « Reformater le code », « Optimiser les imports » et « Nettoyer le code » : avant le commit, ces vérifications sont appliquées aux fichiers commités en entier (un fichier commité en partie reste tel quel, ce que dit l'infobulle), sur leur texte enregistré, puis le commit continue. Le nettoyage applique les corrections que les serveurs de langage marquent comme sûres : la correction de tout le fichier (`source.fixAll`) et le correctif préféré de chaque problème. La liste des problèmes trouvés avant un commit a un bouton « Corriger » pour chaque problème qui a une correction sûre, et « Tout corriger » ; on peut toujours « Commiter quand même ».

#### Assistant IA : discussion, actions IA et messages de commit

La fenêtre « Assistant IA » (à droite, sans raccourci par défaut, comme dans IntelliJ ; on lui en donne un dans Paramètres > Raccourcis) discute avec un modèle des fournisseurs configurés dans Paramètres > Outils > Assistant IA. Le fournisseur et le modèle se choisissent par conversation dans l'en-tête ; par défaut, ceux réglés pour la discussion. La réponse arrive au fil de l'eau et s'affiche en Markdown ; « Arrêter » l'interrompt, « Régénérer » (ou « Réessayer » après une erreur) la redemande, et le dernier message peut être modifié puis renvoyé. Les jetons de la dernière réponse sont indiqués discrètement.

Chaque bloc de code de la réponse a ses boutons : Copier, Insérer au curseur, Remplacer la sélection, Afficher le diff et appliquer (un onglet de diff contre le fichier courant, puis « Appliquer » s'il n'a pas changé entre-temps) et Nouveau fichier.

Le contexte joint s'affiche en pastilles au-dessus du champ : le fichier courant (à activer ou non), la sélection (jointe d'office quand il y en a une), les fichiers ajoutés avec `@` (recherche floue, comme Aller au fichier) et les problèmes du fichier. Les instructions envoyées au modèle disent qu'il travaille dans l'IDE Atelier, donnent le nom du projet et le contenu joint avec ses chemins et langages, dans un ordre fixe pour profiter de la mise en cache des invites.

Les conversations (nouvelle, renommer, supprimer) sont gardées par projet dans le dossier de données de l'IDE et retrouvées au démarrage ; leur titre vient du premier message. Sans assistant configuré, la fenêtre propose d'ouvrir ses paramètres. Rien n'est envoyé à un fournisseur sans une action de l'utilisateur.

Le menu de l'éditeur a un sous-menu « Actions IA », aussi dans Rechercher une action et dans les raccourcis : Expliquer le code, Trouver les problèmes, Refactoriser / améliorer, Écrire la documentation, Générer des tests, Corriger avec l'IA et Traduire dans un autre langage (qui demande lequel). Elles portent sur la sélection, sinon sur la fonction au curseur, et ouvrent la discussion avec le fournisseur et le modèle réglés pour les actions. Sur un problème, Alt+Entrée propose aussi « Corriger avec l'IA », qui envoie le diagnostic et le code autour.

La fenêtre Commit a un bouton « Générer le message de commit avec l'IA » à côté du message : il envoie le diff des fichiers sélectionnés (coupé s'il est très gros, ce qui est signalé au modèle) et les sujets des dix derniers commits comme exemples de style, et le message s'écrit au fil de l'eau dans le champ. Les Conventional Commits ne sont suivis que si l'historique récent les suit.

#### Complétion en ligne de l'assistant IA

Comme la complétion d'une ligne entière d'IntelliJ et Copilot, une pause dans la frappe en fin de ligne (ou devant des parenthèses fermantes) demande au fournisseur choisi pour la complétion dans l'assistant IA la suite du code, affichée en gris italique après le curseur ; ses lignes suivantes s'affichent dans un cadre sous la ligne. Tab l'accepte en une seule étape d'annulation, Ctrl+→ accepte le mot suivant, Échap l'ignore ; toute autre modification ou tout déplacement du curseur la fait disparaître, et taper son début garde le reste. Ces touches ne servent à la suggestion que lorsqu'elle est affichée et se changent dans Paramètres › Raccourcis clavier (`ai.inline.accept`, `ai.inline.accept_word`, `ai.inline.dismiss`, `ai.inline.toggle`). Le bouton « IA » de la barre d'état montre l'état (activée, en cours, erreur, désactivée) et l'active ou la désactive d'un clic.

Rien n'est envoyé quand elle est désactivée ou qu'aucun fournisseur n'est choisi pour la complétion, ni depuis les fichiers `.env*`, `*.pem`, `*.key`, les clés SSH (`id_rsa*`…) et les fichiers dont le nom contient `secret` ou `credential`. Seuls 6000 caractères avant le curseur et 2000 après, coupés en fin de ligne, sont envoyés ; la réponse est nettoyée (blocs Markdown, phrases d'introduction, ligne répétée, texte déjà présent après le curseur) et limitée à dix lignes.

#### Assistant IA multi-fournisseur

L'assistant IA parle à plusieurs fournisseurs : Anthropic (Claude), OpenAI, Google Gemini, Mistral, un serveur Ollama local et tout serveur compatible OpenAI (OpenRouter, Groq, DeepSeek, LM Studio, vLLM…) par son URL de base. Les réponses arrivent en continu et peuvent être interrompues ; les erreurs donnent le statut HTTP et le message de l'API, un refus du modèle est affiché comme tel.

La page **Paramètres › Outils › Assistant IA** ajoute, renomme et supprime les fournisseurs, avec leur URL, leur clé d'API, un bouton « Tester la connexion » et la liste des modèles à proposer. Chaque usage (chat, complétion en ligne, message de commit, actions IA) a son fournisseur et son modèle ; la complétion en ligne se désactive et son délai se règle. L'assistant est éteint tant qu'aucun fournisseur n'est configuré, et la page dit ce qui est envoyé (la conversation, le code sélectionné, le code autour du curseur) : avec Ollama, tout reste sur la machine.

Les clés d'API sont gardées dans le magasin d'identifiants du système (Gestionnaire d'identifiants de Windows, Trousseau de macOS, Secret Service sous Linux), jamais dans les paramètres ni dans leur export ; à défaut, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY` et `MISTRAL_API_KEY` sont lues. L'export des paramètres emporte la liste des fournisseurs et les choix de modèles, sans les clés.

#### Exécuter, tester et déboguer un fichier C ou C++

Un fichier C ou C++ qui a une fonction `main` a son icône d'exécution dans la marge, et Maj+F10 l'exécute dans une console d'exécution. Il est compilé comme son projet le fait : un projet CMake est configuré dans `build/` en Debug (avec `compile_commands.json` pour clangd) puis compilé avec `cmake --build build`, et le programme lancé est la cible exécutable qui contient le fichier ; un dossier avec un `Makefile` est compilé avec `make`, et son programme est la cible par défaut quand elle est évidente ; un projet Meson est compilé avec `meson compile -C builddir`. Sans projet, le fichier est compilé seul, avec les informations de débogage, par le premier compilateur trouvé : clang, gcc, sinon MSVC (trouvé par `vswhere`, dans l'environnement de `vcvars64.bat`). Les erreurs de compilation s'affichent dans la console, avec des liens vers le fichier et la ligne.

Le même fichier se débogue avec codelldb depuis la marge ou avec Maj+F9 : il est d'abord compilé de la même façon.

Les tests d'un projet CMake qui active CTest (`enable_testing()`) s'exécutent dans la fenêtre Tests, après la compilation, avec leurs résultats lus dans le rapport JUnit de `ctest`. Les tests GoogleTest (`TEST`, `TEST_F`, `TEST_P`) ont leur icône dans la marge et s'exécutent un par un ; sans CTest, le programme de tests GoogleTest est lancé directement et son rapport XML est lu.

#### Listes de modifications et remise (shelve)

La fenêtre Commit range les modifications dans des listes nommées, comme IntelliJ : une liste « Modifications » par défaut, et d'autres créées, renommées, supprimées ou rendues actives depuis le menu contextuel d'une liste. Une nouvelle modification va dans la liste active. Un fichier passe d'une liste à l'autre par glisser-déposer ou avec « Déplacer vers une autre liste de modifications… » (**F6**). Seuls les fichiers de la liste active sont cochés pour le commit au départ ; rendre une autre liste active coche ses fichiers à la place. Les listes sont gardées dans le projet (`.atelier/changelists.json`, hors du contrôle de version).

« Remiser les modifications… » (menu d'un fichier ou d'une liste, barre d'outils de la fenêtre Commit) met les modifications de côté dans un patch du projet (`.atelier/shelf`, hors du contrôle de version) et les retire de la copie de travail. Le nouvel onglet **Remise** les liste avec leur date ; « Reprendre de la remise » les applique à nouveau avec `git apply --3way`, qui signale les conflits, et les remet dans leur liste ; « Supprimer » les efface. Le Stash ne change pas.

#### Client HTTP pour les fichiers .http et .rest

Le plugin intégré Client HTTP lance les requêtes des fichiers `.http` et `.rest`, dans la syntaxe du client HTTP d'IntelliJ : requêtes séparées par `###`, `# @name`, en-têtes, corps (ou `< ./fichier`), variables `{{nom}}` et `@nom = valeur`, variables dynamiques (`{{$uuid}}`, `{{$timestamp}}`…). Une icône verte sur la ligne de chaque requête la lance, **Ctrl+Entrée** lance celle sous le curseur, et « Lancer toutes les requêtes du fichier » les enchaîne. Les environnements viennent de `http-client.env.json` et `http-client.private.env.json` et se choisissent dans la barre de titre. La fenêtre Client HTTP montre le statut, la durée, la taille, les en-têtes et le corps (JSON indenté) des 50 dernières réponses, qu'on peut ouvrir dans l'éditeur. Les fichiers `.http` sont colorés.

#### La commande atelier ouvre un dossier dans une nouvelle fenêtre

`atelier <dossier>` lancé d'un terminal ouvre le dossier dans une nouvelle fenêtre, sans demander à une fenêtre ouverte de remplacer son projet. Un fichier va à la fenêtre dont le projet le contient, sinon dans une nouvelle fenêtre. `-r` (`--reuse-window`) confie tout à une fenêtre ouverte, `-n` (`--new-window`) force une nouvelle fenêtre.

#### Commit partiel depuis le diff

Le diff d'un fichier de la copie de travail montre une case à cocher près de chaque modification, entre les deux éditeurs (ou dans la marge de la vue unifiée) : décocher une modification la laisse hors du commit, comme les cases de la fenêtre Commit, avec qui elles restent synchronisées. Les fichiers renommés se commitent aussi en partie, comparés à leur ancien nom ; un fichier ajouté n'a qu'une modification, le fichier entier.

#### La console d'exécution donne le code de sortie et l'état de chaque configuration

Une configuration d'exécution tourne dans un shell lancé pour elle seule, qui se termine avec le programme : la console finit par « Processus terminé avec le code de sortie N », comme dans IntelliJ. L'onglet de la console, le widget d'exécution et la liste des configurations montrent l'état du dernier lancement : en cours, réussi (code 0), en échec ou arrêté.

Le bouton Réexécuter de l'onglet, ou **Ctrl+F5** dans la console, relance la configuration (en arrêtant d'abord le lancement en cours) ; **Ctrl+F2** l'arrête (Ctrl+C, puis tout l'arbre de processus au second appui) et **Maj+F10** lance toujours la configuration choisie.

#### Couverture dans l'arborescence du projet

Après un lancement avec couverture, l'arborescence du projet montre à côté de chaque fichier et dossier mesurés la part de leurs lignes exécutées, en vert, jaune ou rouge comme la fenêtre Couverture. L'œil de la fenêtre Couverture la masque avec les barres de la gouttière.

#### Exécuter avec la couverture en Go, en C#, en Kotlin et en C ou C++

Exécuter avec la couverture mesure maintenant les tests et les configurations d'exécution de Go, de .NET, de Kotlin et du C ou C++ :

- **Go** : les tests s'exécutent avec `-coverprofile` (le profil de couverture de Go est lu, ses chemins d'import rapportés aux fichiers du module de `go.mod`, une ligne partagée par un `if` et son bloc marquée comme une branche) ; une configuration `go run` est construite avec `go build -cover` puis son profil écrit par `go tool covdata textfmt` (Go 1.20 et plus récent).
- **C# (.NET)** : `dotnet test` collecte avec coverlet (`XPlat Code Coverage`), dans un dossier de résultats à lui, et le rapport Cobertura le plus récent est lu ; sans le collecteur dans le projet des tests, le message dit `dotnet add package coverlet.collector`. Une configuration `dotnet run` passe par dotnet-coverage.
- **Kotlin** : par JaCoCo et Gradle comme Java ; un fichier Kotlin qui omet les premiers dossiers de son paquet est retrouvé, et une configuration `gradle test` lance `jacocoTestReport` après les tests.
- **C et C++** (CMake) : le projet est reconstruit dans `build-coverage` avec la couverture de clang (`llvm-profdata` et `llvm-cov export`) ou de gcc (`gcovr`), puis `ctest` ou le programme du dossier de construction y est exécuté ; sans ces outils, le message dit quoi installer.

Les configurations créées par l'IDE (`Set-Location …; & 'go' 'run' '.'`) sont comprises, et un fichier Go ou C# ouvert s'exécute avec la couverture sans configuration (`go run .` dans son dossier, `dotnet run` de son projet).

#### Couverture de code et profileur

« Exécuter avec la couverture » lance les tests (depuis l'icône de la gouttière, le menu de l'éditeur ou le menu Exécuter) ou la configuration d'exécution choisie avec l'outil de couverture de leur langage : cargo-llvm-cov pour Rust, Vitest, Jest, le lanceur de Node.js, Bun ou c8 pour JavaScript et TypeScript, pytest-cov ou coverage.py pour Python, JaCoCo pour Maven et Gradle. Les lignes exécutées sont marquées en vert dans la gouttière, celles qui ne l'ont pas été en rouge, et celles dont une branche n'a jamais été prise en jaune ; la fenêtre Couverture liste les dossiers et les fichiers avec la part de leurs lignes et de leurs branches couvertes, et ouvre un fichier d'un clic. Un rapport lcov, Cobertura ou JaCoCo du projet s'y ouvre aussi depuis l'arborescence. Quand l'outil manque, l'IDE donne la commande qui l'installe.

« Profiler » lance la configuration d'exécution sous le profileur par échantillonnage de son langage (`--cpu-prof` de Node.js, py-spy pour Python, samply pour Rust et les programmes natifs) ; la fenêtre Profileur montre le flame graph, qu'un clic agrandit sur un appel, et la liste des fonctions avec leur temps propre et leur temps total. Un fichier `.cpuprofile` ou speedscope s'y ouvre aussi depuis l'arborescence.

#### Ctrl+O redéfinit et Ctrl+I implémente les méthodes, comme dans IntelliJ

Ctrl+O (Redéfinir les méthodes) et Ctrl+I (Implémenter les méthodes) écrivent dans la classe au curseur les méthodes de ses supertypes : en Java, une liste à cocher les propose ; en Rust, TypeScript et JavaScript, l'action du serveur de langage les écrit toutes. Ouvrir un fichier n'a plus de raccourci : il reste dans le menu Fichier et dans Rechercher une action.

#### Ctrl+Y supprime toujours la ligne

Comme dans IntelliJ, **Ctrl+Y** supprime la ligne du curseur même juste après une annulation ; on rétablit avec **Ctrl+Maj+Z**. La page **Raccourcis clavier** des réglages liste aussi Annuler, Rétablir et Supprimer la ligne.

#### Déboguer C# et Kotlin

Un programme C# se débogue depuis la marge, avec Maj+F9 ou depuis une configuration `dotnet run` : son projet est compilé en Debug avec `dotnet build`, puis son assemblage est lancé sous netcoredbg, l'adaptateur de Samsung, pris dans le PATH ou téléchargé et vérifié la première fois. Les tests .NET ne se déboguent pas encore.

Le `main` d'un fichier Kotlin se débogue avec java-debug, l'adaptateur de Java : le programme est compilé par Gradle (qui donne son class path), par Maven ou par `kotlinc`, puis sa classe (`MainKt`) est lancée sous le débogueur.

#### Déboguer les tests C# et Kotlin, et les points d'arrêt Kotlin

Déboguer un fichier de tests C# (xUnit, NUnit, MSTest) débogue le test du curseur, sinon les classes du fichier : `dotnet test` est lancé avec un hôte de tests qui attend le débogueur, netcoredbg s'y attache, et l'hôte continue tout seul. Une configuration `dotnet test …` se débogue aussi. La sortie de `dotnet test`, avec le résultat de chaque test, s'affiche dans la console du débogage ; arrêter la session arrête `dotnet test` et ses processus, et la fin de `dotnet test` termine la session.

Déboguer un fichier de tests Kotlin construit par Gradle ou Maven débogue le test du curseur, sinon ceux du fichier : les tests sont lancés par le build en attente du débogueur (`test --debug-jvm`, `-Dmaven.surefire.debug`) et java-debug s'y attache.

Les points d'arrêt dans les fichiers Kotlin sont maintenant placés : java-debug lit un fichier comme du Java pour trouver la classe d'une ligne, alors l'IDE lui donne, pour chaque fichier Kotlin, des fichiers Java où chaque ligne d'un point d'arrêt est dans une classe du nom que le compilateur Kotlin donne à son code (`AppKt` pour les fonctions du fichier, `Shop`, `Shop$Cart`, `Shop$Companion`, les lambdas et les classes locales suivant ce nom). Les cadres de la pile d'un programme Kotlin ouvrent leur fichier Kotlin.

#### Un débogueur : points d'arrêt, pas à pas, pile d'appels et variables

Un clic sur le numéro d'une ligne pose un point d'arrêt (ou **Ctrl+F8**) ; il devient une coche quand le débogueur l'a placé, un cercle gris quand il n'a pas pu. Les points d'arrêt suivent leur ligne quand du code est ajouté au-dessus et sont gardés entre deux sessions.

**Maj+F9** (ou le bouton Déboguer de la barre de titre) débogue la configuration d'exécution choisie, sinon le fichier actif. La ligne où le programme est arrêté est surlignée dans l'éditeur. La fenêtre **Débogage** (**Alt+5**) montre la pile d'appels, les variables en arbre et la console, où une expression s'évalue. **F8**, **F7** et **Maj+F8** font le pas à pas principal, détaillé et sortant, **F9** reprend le programme, **Ctrl+F2** l'arrête.

Les adaptateurs sont téléchargés et vérifiés la première fois : codelldb pour Rust, js-debug pour Node.js, debugpy pour Python, java-debug (dans jdtls) pour Java.

#### Le débogueur : points d'arrêt conditionnels, espions, exceptions et attache à un processus

Un point d'arrêt peut ne s'arrêter que si une condition est vraie, qu'après un nombre de passages, ou écrire un message au lieu de s'arrêter : un clic droit sur son point puis **Modifier le point d'arrêt…**, ou **Ctrl+Maj+F8**, ouvre la fenêtre **Points d'arrêt**, qui les liste tous. Un point conditionnel porte un point d'interrogation, un point qui écrit un message est un losange. Ces réglages sont gardés avec les points d'arrêt. La même fenêtre choisit les exceptions sur lesquelles chaque débogueur s'arrête (non interceptées, levées, paniques…).

La fenêtre **Débogage** a des espions : des expressions évaluées à chaque arrêt dans le cadre choisi, gardées d'une session à l'autre (**+** pour en ajouter, double-clic pour en modifier, ou **Ajouter aux espions** sur une variable). Un double-clic sur une variable change sa valeur, quand le débogueur le permet.

**Attacher à un processus…** (**Ctrl+Alt+F5**) débogue un programme qui tourne déjà : un programme natif avec codelldb, Python avec debugpy, Node.js par son inspecteur. Enfin, le code de sortie d'un programme Node.js est maintenant affiché.

#### Docker, en plugin intégré

Une fenêtre **Docker** (et un groupe **Docker** dans la fenêtre Services, Alt+8) liste les conteneurs, en cours et arrêtés, les images, les volumes et les réseaux du démon, avec la commande `docker` installée. Un conteneur se démarre, s'arrête, redémarre, se supprime après confirmation, s'inspecte, se suit dans ses logs ou s'ouvre dans un shell du terminal ; une image se lance (nom, ports, variables), se récupère par son nom ou se supprime. Les fichiers Compose du projet se démarrent et s'arrêtent, chaque service se lance depuis la gouttière de `compose.yaml`, et les Dockerfile sont colorés et construisent leur image depuis la gouttière ou le menu de l'arborescence. Sans `docker` ou sans son démon, la fenêtre l'explique, avec un lien pour l'installer.

#### Une fenêtre TODO liste les commentaires TODO et FIXME du projet

La fenêtre **TODO** (dans la barre des fenêtres d'outils, en bas) liste les commentaires du projet qui contiennent le mot TODO ou FIXME, groupés par fichier avec leur nombre, comme IntelliJ. Seuls les commentaires comptent, d'après la syntaxe de chaque langage ; les chaînes et le code sont ignorés, ainsi que les dépendances et les dossiers de compilation, comme pour la recherche dans le projet. Un clic ouvre le fichier à la ligne. La liste se lit en arrière-plan à la première ouverture, se relit avec le bouton Actualiser et suit chaque fichier enregistré.

#### Fenêtres Structure (Alt+7) et Services (Alt+8), comme dans IntelliJ

La fenêtre **Structure** (Alt+7, à gauche) montre le plan du fichier actif sous forme d'arbre, suit le curseur, se filtre et va au symbole d'un clic ; la fenêtre **Services** (Alt+8, en bas) réunit les configurations d'exécution avec leur état et des boutons pour les lancer, les arrêter ou afficher leur console, la session de débogage et les contextes Kubernetes. Les fenêtres Sessions IA et Kubernetes n'ont plus de raccourci, comme leurs équivalents d'IntelliJ.

#### Git par blocs de modifications : annuler des lignes, valider une partie d'un fichier

Un clic sur la marque d'une modification dans la gouttière de l'éditeur ouvre une fenêtre avec les anciennes lignes et **Annuler les modifications des lignes**, qui remet le bloc comme il est dans HEAD. **Ctrl+Alt+Z** fait de même pour le bloc du curseur, et l'action est aussi dans le menu contextuel du texte et dans celui de la gouttière. C'est une modification du document comme une autre : **Ctrl+Z** la reprend.

Dans la fenêtre **Commit**, le fichier sélectionné montre ses blocs de modifications, chacun avec sa case à cocher : seuls les blocs cochés sont validés, la copie de travail ne change pas et le reste du fichier reste une modification. Un fichier dont une partie des blocs est décochée a une case à moitié cochée.

#### Les dépendances résolues de chaque projet dans la fenêtre Gradle

Chaque projet de la fenêtre **Gradle** a un nœud **Dépendances** : ses configurations (`compileClasspath`, `runtimeClasspath`, `testCompileClasspath`…) et l'arbre de leurs dépendances résolues, tel que `gradle dependencies` le donne. Gradle est interrogé en arrière-plan la première fois que le nœud est ouvert. Une version choisie par un conflit s'affiche `1.0 → 2.0`, et les marques du rapport sont gardées : `(*)` pour une dépendance déjà listée, `(c)` pour une contrainte, `(n)` pour une dépendance non résolue, `FAILED` en rouge. Le bouton **Filtrer** de la barre d'outils cherche une dépendance par son nom ou sa version et ouvre le chemin qui y mène.

#### Un libellé dans l'historique local avant chaque refactorisation

Comme IntelliJ, Atelier pose un libellé « Avant : <refactorisation> » dans l'historique local du projet avant un renommage, un changement de signature, un déplacement, une extraction (variable, constante, méthode), un inline ou une refactorisation proposée par le serveur de langage. Les modifications qu'un serveur de langage demande sur plusieurs fichiers reçoivent aussi le leur, sauf juste après une refactorisation qui a déjà posé le sien. On revient ainsi à l'état d'avant depuis Local History.

#### Historique local d'un dossier et du projet, étiquettes

L'historique local ne se limite plus à un fichier : **Afficher l'historique** dans le menu d'un dossier de l'arbre du projet, ou **Fichier › Historique local › Historique local du projet**, liste les versions gardées de tous les fichiers du dossier ou du projet, les plus récentes en premier, avec pour chacune l'heure, le chemin et sa nature (créé, modifié, supprimé). Un champ filtre la liste par chemin ou par étiquette. Choisir une version montre ce qu'elle a changé par rapport à la précédente, ou par rapport au fichier actuel ; on peut l'ouvrir en diff, la rétablir, ou **restaurer un fichier supprimé**. L'action **Poser une étiquette…** (raccourci à choisir dans le keymap) marque l'état du projet à un instant ; les étiquettes s'affichent dans les listes d'historique, et une étiquette « Avant la mise à jour du projet » est posée avant chaque mise à jour Git. Seuls les fichiers enregistrés à partir de cette version apparaissent dans l'historique d'un dossier : les versions plus anciennes restent visibles dans l'historique de leur fichier.

#### Client HTTP : scripts et cURL

Les scripts de réponse (`> {% … %}` ou `> ./script.js`) et les scripts avant la requête (`< {% … %}`) des fichiers `.http` s'exécutent avec Node.js, s'il est installé : `response` (statut, en-têtes, corps lu comme JSON, type de contenu), `client.test`, `client.assert`, `client.log`, `client.global.set/get`, et `request.variables.set`. Les valeurs de `client.global.set` deviennent des variables des requêtes suivantes pour la session. Les tests, logs et erreurs s'affichent dans un onglet Tests de la réponse. « Importer depuis cURL » insère au curseur la requête d'une commande `curl` collée (bash, PowerShell ou cmd) et « Copier en cURL » copie la requête sous le curseur en commande `curl`.

#### Alt+Entrée propose une trentaine d'intentions de plus, comme IntelliJ

Sur les conditions : inverser les opérandes d'une comparaison, appliquer la loi de De Morgan, inverser la condition d'un `if` (les blocs s'échangent), fusionner ou séparer des `if` imbriqués, transformer `else { if … }` en `else if`, renvoyer la condition au lieu de `true` et `false`, retirer le `else` superflu après un `return`. Sur les instructions : séparer ou joindre une déclaration et son affectation, mettre la valeur d'un appel dans une variable locale, utiliser ou développer une affectation composée (`x += 1`), convertir une fonction fléchée en fonction et l'inverse, mettre ou retirer les accolades d'une fonction fléchée, parcourir les éléments au lieu des index (`for…of`, `for (var x : liste)`), ajouter `await` (et `async` à la fonction), rendre une fonction `async`, envelopper une valeur Rust dans `Some(…)` ou `Ok(…)`, remplacer `.unwrap()` par `?`, trier les imports, joindre une ligne à la suivante. Sur les littéraux : une concaténation devient un gabarit de chaîne (JavaScript), un `format!` (Rust) ou une f-string (Python), `.format(…)` devient une f-string, les arguments de `format!` et `println!` entrent dans la chaîne, chaînes brutes, base d'un nombre (hexadécimal, décimal, binaire, octal) et casse de son suffixe (`10L`, `1.5f`).

#### Alt+Entrée propose près de soixante intentions de plus, dans plus de langages

Sur les conditions : une expression conditionnelle `c ? a : b` devient un `if`/`else` et l'inverse (aussi `a if c else b` en Python et `if (c) a else b` en Kotlin), s'inverse, et `a != null ? a : b` devient `a ?? b` (JavaScript, TypeScript, C#) ou `a ?: b` (Kotlin) ; une suite de `if … else if` sur une même valeur devient un `switch` (JavaScript, TypeScript, Java, C#) ou un `match` (Rust), un `switch` redevient une suite de `if` ; on ajoute un `else` à un `if` ou un cas `default` à un `switch` ; en Rust, `if let` devient un `match` et l'inverse, `if x.is_some()` devient `if let Some(x) = &x`. Sur les expressions : retirer une double négation `!!a`, simplifier `a == true` et `a == false`, remplacer `a && a.b` par `a?.b`, `== None` par `is None` et `len(a) == 0` par `not a` en Python, inverser `a.equals(b)` ou le remplacer par `Objects.equals(a, b)` (l'import est ajouté) en Java, retirer des parenthèses superflues. Sur les boucles : `for…of` devient `forEach` et l'inverse, une boucle Java sur les éléments devient une boucle sur les index, `range(len(a))` devient `enumerate(a)` en Python et `a.indices` devient `a.withIndex()` en Kotlin, `while true` devient `loop` en Rust ; la boucle sur les index devient aussi une boucle sur les éléments en C# (`foreach`) et en C++. Sur les déclarations : `let` devient `const` quand la variable n'est plus affectée, le type explicite s'écrit en Rust (`let n: i32 = 1`) ou remplace `var` en Java et C#, et `var` le remplace dans une méthode ; `const a = o.a, b = o.b` devient `const { a, b } = o`, `{ a: a }` devient `{ a }` et l'inverse, `val` et `var` s'échangent en Kotlin, un échange par une variable temporaire devient `a, b = b, a`. Sur les fonctions et les éléments : rendre public ou privé un élément Rust, rendre une fonction `const`, ajouter `#[derive(Debug)]`, ajouter `@Override` ou rendre une méthode `static` en Java, ajouter `-> None` ou passer de `lambda` à `def` et l'inverse en Python, ajouter ou retirer le type de retour et ajouter `: any` à un paramètre en TypeScript, passer d'un export nommé à un export par défaut et l'inverse, écrire une méthode d'objet en syntaxe abrégée. Sur les littéraux : séparer les chiffres d'un grand nombre par des `_` ou les retirer, joindre deux chaînes, convertir un gabarit de chaîne en concaténation, une chaîne Java avec des `\n` en bloc de texte, un caractère en chaîne et l'inverse. Mettre une valeur dans une variable locale marche aussi en Kotlin et en C#.

#### Raccourcis clavier modifiables

Dans Paramètres > Raccourcis clavier, un clic droit sur une action ajoute, retire ou rétablit ses raccourcis, comme dans IntelliJ : un raccourci déjà pris signale l'action qui l'a et propose de le lui retirer, et « Tout rétablir » revient au keymap IntelliJ (Windows). Les raccourcis de l'IDE, des fenêtres d'outils et des commandes des plugins suivent ces choix, jusque dans les menus et les infobulles.

#### Choix du keymap et raccourcis de l'éditeur modifiables

Paramètres › Keymap propose plusieurs keymaps : « IntelliJ (Windows/Linux) » (par défaut, inchangé), « IntelliJ (macOS) » (Cmd sur macOS, Meta ailleurs), « VS Code » (Ctrl+P aller au fichier, Ctrl+Maj+P palette de commandes, Ctrl+` terminal, F12 définition, Maj+F12 usages, F2 renommer, Ctrl+Maj+K supprimer la ligne, Alt+Haut/Bas déplacer la ligne, Ctrl+D occurrence suivante, Ctrl+B barre latérale…) et « Eclipse ». Un keymap change les raccourcis par défaut ; les raccourcis personnalisés sont gardés pour chaque keymap.

Les commandes de l'éditeur deviennent des actions qu'on peut réaffecter : annuler et rétablir, dupliquer la ligne (Ctrl+D), supprimer la ligne (Ctrl+Y), joindre les lignes, changer la casse, commenter (Ctrl+/), étendre et réduire la sélection (Ctrl+W), déplacer la ligne ou l'instruction, ajouter l'occurrence suivante (Alt+J) et les autres commandes multi-curseurs, replier et déplier, ainsi que la complétion, les actions contextuelles, la navigation, les hiérarchies et les refactorisations de l'éditeur. Seuls les déplacements du curseur restent fixes, affichés en gris.

#### Langages C et C++

Les fichiers `.c`, `.h`, `.cpp`, `.hpp`, `.cc`, `.cxx`, `.hh` et `.hxx` ont une analyse locale avec tree-sitter (erreurs de syntaxe, structure avec structs, classes, enums, namespaces, typedefs et macros, occurrences, Ctrl+clic vers la déclaration, complétion des noms, des mots clés et de modèles), puis clangd quand il est installé : complétion, erreurs du compilateur et de clang-tidy, navigation à travers les en-têtes, renommage, actions rapides, indications en ligne et formatage avec clang-format. clangd est cherché dans le PATH (aussi `clangd-18`…) et dans les dossiers de LLVM ; « C/C++ : installer le serveur de langage » télécharge la version publiée de clangd, vérifiée par son SHA-256, dans le dossier de l'IDE. Un projet CMake sans `compile_commands.json` le signale une fois, et « C/C++ : écrire compile_commands.json » lance la commande cmake qui l'écrit dans `build/`. Une configuration d'exécution qui lance un programme compilé du projet (`./build/app`) se débogue avec codelldb.

#### Langage C#

Les fichiers `.cs` et `.csx` ont la complétion, les erreurs, la navigation, les références, le renommage, les infobulles, la structure et le formatage de `csharp-ls` (sur le PATH ou dans `~/.dotnet/tools`, installé par « C# : installer le serveur de langage » avec `dotnet tool install --global csharp-ls`), ou d'OmniSharp. Sans serveur, l'IDE lit le fichier lui-même : crochets non fermés, structure (espaces de noms, types, méthodes, propriétés), occurrences et complétion des noms. « C# : exécuter le projet » et le menu d'un `.csproj` lancent `dotnet run` comme une configuration d'exécution, et une icône dans la marge de `Main` aussi. Les tests xUnit, NUnit et MSTest ont leur icône dans la marge, se lancent avec `dotnet test` et leurs résultats, lus dans le rapport `.trx`, s'affichent dans la fenêtre Tests.

#### Langage Go

Les fichiers `.go` ont une analyse locale avec tree-sitter (erreurs de syntaxe, structure avec les champs et les méthodes sous leur type, occurrences, Ctrl+clic vers la déclaration, complétion des noms, des mots clés et de modèles comme `iferr`), puis gopls quand il est installé : complétion des membres et des paquets non importés, erreurs du compilateur, `go vet` et staticcheck, navigation, renommage, actions rapides, indications en ligne et formatage. gopls est cherché dans le PATH puis dans `$GOBIN`, `$GOPATH/bin` et `~/go/bin` ; « Go : installer le serveur de langage » lance `go install golang.org/x/tools/gopls@latest`. Sans gopls, gofmt formate. La gouttière lance `func main` et chaque fonction `Test…`, `Benchmark…`, `Example…` et `Fuzz…` ; les tests passent par `go test -json` et remplissent la fenêtre Tests. Rechercher partout propose `go run`, `go test`, `go build`, `go vet`, `go mod tidy` et `go generate` dans le module du fichier actif, et le débogueur prend en charge `go run` et `go test` avec Delve (`dlv dap`), installé au premier débogage si besoin.

#### Langage Kotlin

Les fichiers `.kt` et `.kts` sont colorés, et le serveur de langage de Kotlin (le `kotlin-lsp` de JetBrains ou le `kotlin-language-server` de fwcd sur le PATH, sinon la version de fwcd que l'IDE télécharge et vérifie depuis « Kotlin : installer le serveur de langage ») donne la complétion, les erreurs, la navigation, les références, le renommage, les infobulles, la structure et le formatage (ktfmt). Sans serveur, l'IDE lit le fichier lui-même : crochets, commentaires et chaînes non fermés, structure, occurrences, déclaration dans le fichier et complétion des mots-clés et des noms. Une icône dans la marge de `fun main` le lance par `gradle run` (plugin `application`) ou par `kotlinc` puis `java`, et les tests `@Test` passent par Gradle comme ceux de Java.

#### Plein écran, mode sans distraction, mode zen et mode présentation, comme dans IntelliJ

Le menu **Affichage › Apparence** (et Find Action, Ctrl+Maj+A) propose quatre modes : le **plein écran** ; le **mode sans distraction**, qui ne garde que l'éditeur, sans onglets, numéros de ligne, icônes de la marge, fil d'Ariane, fenêtres d'outils, barre de titre ni barre d'état, son texte en colonne au milieu ; le **mode zen**, les deux à la fois ; et le **mode présentation**, en plein écran avec une police plus grande (24 pt par défaut, à régler dans Paramètres › Apparence) et une interface agrandie. Échap ou la même commande quitte le mode et remet les fenêtres d'outils, la police et le zoom comme avant. Les quatre actions n'ont pas de raccourci par défaut, comme dans IntelliJ, et peuvent en recevoir un dans Paramètres › Keymap.

#### Modifier la signature, et les refactorings du serveur de langage qui passent par une commande

**Ctrl+F6** ouvre **Modifier la signature** sur la fonction ou la méthode au curseur (son nom, ses paramètres, ou un appel) : renommer, réordonner, ajouter, retirer ou renommer ses paramètres, avec la valeur que les appels donnent à un nouveau paramètre. La déclaration, son corps (paramètres renommés) et les appels trouvés par le langage suivent. En Java, jdtls fait la modification, méthodes redéfinies comprises ; en JavaScript, TypeScript et Rust, l'IDE la fait lui-même.

**Refactor This** (**Ctrl+Alt+Maj+T**) propose aussi les refactorings que le serveur de langage fait en exécutant une commande (extraire une méthode, changer la signature… de jdtls) : l'IDE exécute la commande et applique les modifications que le serveur renvoie, dans les fichiers ouverts (annulables d'un coup) comme dans les autres, création, renommage et suppression de fichiers compris.

#### Orthographe des noms du code

La vérification de l'orthographe lit aussi les noms que le code déclare (après `fn`, `let`, `const`, `class`, `def`, `function`…), mot par mot : `parseHttpRequest`, `snake_case`, `MAX_SIZE` et les chiffres séparent les mots. Les noms seulement utilisés (ceux des bibliothèques) ne sont pas lus, ni les mots de deux lettres, ni les abréviations courantes (`ctx`, `cfg`, `idx`, `args`, `impl`…), ni les sigles d'un nom en camelCase, ni les mots ajoutés au dictionnaire. Alt+Entrée sur un mot mal écrit d'un nom propose « Renommer en … » avec les suggestions, par le renommage du langage. Un réglage (Éditeur › Général) l'éteint.

#### Points d'arrêt désactivés et mis en sourdine

Un point d'arrêt se désactive sans être retiré, comme dans IntelliJ : case « Activé » dans la fenêtre Points d'arrêt (Ctrl+Maj+F8) et dans la fenêtre de modification d'un point d'arrêt, ou commande « Désactiver le point d'arrêt » du menu de la gouttière. Il est dessiné en cercle vide (en losange vide pour un point de journalisation), reste enregistré avec le projet et n'est pas envoyé au débogueur ; le réactiver pendant une session le renvoie aussitôt. Le bouton « Mettre les points d'arrêt en sourdine » de la fenêtre Debug (et la case de la fenêtre Points d'arrêt) les désactive tous d'un coup sans les toucher : ils passent en gris, et la sourdine est gardée avec le projet.

#### Profiler Go, C#, C et C++ et la JVM

Profiler comprend maintenant d'autres langages :

- **Go** : une configuration `go test` écrit son profil CPU (`-cpuprofile`), que `go tool pprof -raw` écrit en texte et que le profileur lit en flame graph, avec le fichier et la ligne de chaque fonction, les fonctions inlinées comprises ; une configuration `go run` construit le programme puis l'exécute sous samply.
- **C# (.NET)** : une configuration `dotnet run` construit le projet puis exécute sa bibliothèque sous `dotnet-trace collect --format speedscope` (sans dotnet-trace, le message dit `dotnet tool install -g dotnet-trace`).
- **C et C++** : le programme du dossier de construction est exécuté sous samply, aussi quand la configuration le construit d'abord (`cmake --build build && ./build/app`) et, sous Windows, sans son `.exe`.
- **JVM (Java, Kotlin)** : une commande `java` est enregistrée par Java Flight Recorder et ses échantillons lus depuis `jfr print --json` ; `gradle run` est refusé avec ce qu'il faut faire.

D'une ligne de plusieurs commandes, la dernière est profilée après les autres, et un texte que PowerShell a écrit en UTF-16 est lu.

#### Profileur : les profils de samply dans l'IDE

Profiler un programme Rust ou natif enregistre son profil avec samply (`samply record --save-only --unstable-presymbolicate`) puis l'affiche dans la fenêtre Profileur, en flame graph et en liste de fonctions, au lieu de l'ouvrir dans le navigateur. Les fonctions sont nommées avec les symboles que samply écrit à côté du profil, sinon par leur bibliothèque et leur adresse. « Ouvrir dans le navigateur » montre toujours le profil dans le Firefox Profiler (`samply load`). Un profil samply (`.json.gz`) de l'arborescence s'ouvre aussi dans le Profileur.

#### Pull requests GitHub et merge requests GitLab

La fenêtre **Pull requests** (sous-plugin GitHub de Git) liste les pull requests du dépôt — toutes, les miennes ou celles qui attendent ma revue ; ouvertes, fusionnées, fermées ou toutes — avec leur auteur, leurs branches, l'état de leurs vérifications et de leur revue, et une recherche. Une pull request s'ouvre avec sa description rendue en Markdown, ses fichiers (le diff de chacun s'ouvre dans un onglet, ou ses lignes s'affichent pour les commenter), ses revues, les conversations de ses revues et sa conversation.

De là, on fait le checkout de sa branche, on la commente, on envoie une revue (approuver, demander des changements, commenter) avec des commentaires sur des lignes du diff, on la fusionne (commit de fusion, squash ou rebase, après confirmation, en supprimant la branche si demandé) ou on la ferme. **Créer une pull request…** pousse la branche courante et ouvre une pull request vers la base choisie, en brouillon si demandé.

Tout passe par la CLI `gh`. Quand le remote est sur GitLab, la même fenêtre fait de même pour les merge requests avec la CLI `glab`, et dit comment l'installer quand elle manque.

#### Rebase interactif et cherry-pick de modifications choisies

Dans le log Git, **Rebase interactif à partir d'ici…** (menu d'un commit) ouvre la liste des commits de celui-ci jusqu'à HEAD, du plus ancien au plus récent, comme IntelliJ : chacun est gardé (pick), reformulé (reword, avec son nouveau message écrit dans la fenêtre), fusionné au précédent (squash, avec un message à lui ou les messages à la suite ; fixup) ou supprimé (drop), et se déplace en le glissant par sa poignée ou avec **Alt+Haut** / **Alt+Bas**. Le rebase se fait sans éditeur (la liste passe par `GIT_SEQUENCE_EDITOR`, les nouveaux messages par des fichiers du dépôt), les modifications locales mises de côté puis remises. S'il s'arrête sur un conflit, la fenêtre Commit montre son avancement et propose **Continuer**, **Passer** et **Abandonner** ; les conflits se résolvent dans la fenêtre de résolution habituelle.

Dans les fichiers d'un commit, **Cherry-pick des modifications choisies…** liste les modifications du fichier, chacune avec sa case, et applique à la copie de travail celles qui sont cochées.

#### Déplacer (F6) en Java, et une valeur à repérer pour un nouveau paramètre

F6 ouvre Déplacer, comme dans IntelliJ : en Java, jdtls déplace une classe vers un autre paquetage, un membre statique vers une autre classe, ou une méthode d'instance vers le type d'un de ses champs ou paramètres. La destination se choisit dans une liste filtrable (la classe d'un membre statique se cherche ou se tape en nom qualifié), avec l'option de mettre à jour les références. Déplacer est aussi dans Refactoriser (Ctrl+Alt+Maj+T), et son raccourci se change dans Paramètres > Raccourcis clavier.

Modifier la signature (Ctrl+F6) : un nouveau paramètre sans valeur aux appels y reçoit son nom, que l'éditeur sélectionne à chaque appel du fichier courant (un curseur par appel) pour taper la valeur une seule fois ; en Java, jdtls reçoit ce nom comme valeur par défaut.

#### Schémas JSON et YAML de SchemaStore

Le catalogue de SchemaStore (schemastore.org) donne le schéma de centaines de fichiers JSON et YAML d'après leur nom ou leur place (`tsconfig.json`, `.gitlab-ci.yml`, `docker-compose.yml`…) : il est téléchargé une fois, gardé dans le dossier de données d'Atelier et renouvelé chaque semaine ; le schéma d'un fichier est téléchargé la première fois qu'il sert, et gardé aussi. Sans réseau, ce qui a été gardé sert. Les problèmes, la complétion et les infobulles viennent de ce schéma ; ceux des plugins passent avant, et l'adresse qu'un fichier nomme (`$schema`) est elle aussi téléchargée. La barre d'état montre le schéma du fichier JSON ou YAML ouvert, et un clic en choisit un autre pour ce fichier (automatique, aucun, ou un schéma du catalogue), gardé d'une session à l'autre. Un réglage (Éditeur › Général) éteint les téléchargements.

#### Les connexions de bases de données dans la fenêtre Services

La fenêtre Services (Alt+8) a un groupe Bases de données : les connexions enregistrées du plugin Database, chacune avec son type (PostgreSQL, MySQL, Redis…). Un double-clic, ou le bouton Afficher, ouvre la fenêtre Database. La liste suit le fichier des connexions : une connexion ajoutée ou supprimée dans le plugin y apparaît ou en disparaît.

#### Une description pour les signets

Ctrl+F11 (Alt+F3 avec le clavier macOS) ouvre la boîte du signet de la ligne du curseur : une description et un numéro de 1 à 9, ou aucun ; la ligne reçoit un signet si elle n'en a pas. La description s'affiche dans la liste des signets (Shift+F11), où on la cherche aussi, et en info-bulle de la marque du signet dans la gouttière. F2 dans la liste, ou Modifier la description du signet… dans le menu de la gouttière, la change. Les signets enregistrés sans description se lisent comme avant.

#### La structure du projet : modules, SDK, dossiers et bibliothèques

**Fichier › Structure du projet…** (**Ctrl+Alt+Maj+S**) liste les modules du projet : les modules Maven de l'arbre des `pom.xml`, les projets Gradle de `settings.gradle`, les membres d'un espace de travail Cargo et les paquets d'un espace de travail npm ou pnpm. Pour chacun : son SDK et son niveau de langage quand le build les précise (version de Java, toolchain, édition de Rust, `engines` de Node.js, cible de TypeScript), ses dossiers de sources et de tests, et ses bibliothèques, avec un filtre. La fenêtre est en lecture seule ; le bouton **Ouvrir** ouvre le fichier de build du module pour le changer.

#### Structure du projet modifiable et catalogue de versions Gradle

La fenêtre Structure du projet (Ctrl+Alt+Maj+S) modifie maintenant le fichier de build du module : niveau de langage (propriétés `maven.compiler.*` ou réglages du plugin du compilateur Maven, `java { toolchain }` / `sourceCompatibility` de Gradle, `edition` de Cargo), SDK (`rust-version` de Cargo, `engines.node` de `package.json`), ajout et retrait d'une dépendance (`<dependency>` Maven, ligne `implementation(...)` Gradle, `[dependencies]` de Cargo ; `npm install`, `pnpm add`, `yarn add` ou `bun add` lancé dans le terminal pour Node.js) et dossiers de sources et de tests de Maven et Gradle. Chaque modification ne touche que les lignes concernées, garde la mise en forme et les commentaires, s'affiche d'abord en aperçu puis se fait dans l'éditeur du fichier, où Annuler la défait.

Le catalogue de versions de Gradle (`gradle/libs.versions.toml`) est lu : les dépendances `libs.x.y` et `libs.bundles.x` s'affichent avec le module et la version qu'elles désignent, `libs.versions.x` donne la version de Java, et la fenêtre Gradle montre un nœud « Catalogue de versions » (versions, bibliothèques, bundles et plugins).

#### Synchronisation des paramètres par un Gist GitHub privé

La page **Paramètres › Synchronisation des paramètres** propose trois choix : désactivée, un dossier synchronisé (comme avant) ou un **Gist GitHub privé**, à la manière du Settings Sync d'IntelliJ mais avec votre propre compte GitHub, par la CLI GitHub (`gh api`).

Le Gist, secret et décrit « Atelier IDE settings », contient `atelier-settings.json` (exactement le fichier de l'export : jamais une clé d'API, un jeton ni ce qui appartient à la machine) et `atelier-sync.json` (date d'écriture, identifiant aléatoire de la machine, version de l'IDE). La page dit sous quel compte `gh` est connecté, ou propose de lancer `gh auth login` dans un terminal ; elle crée le Gist, ou se connecte à un Gist existant (id ou URL collés, ou Gist « Atelier IDE settings » trouvé dans le compte) pour une deuxième machine, et offre **Synchroniser maintenant**, **Envoyer les paramètres de cette machine**, **Récupérer les paramètres du Gist** et **Déconnecter** (le Gist reste sur GitHub).

Au démarrage, le Gist est lu en arrière-plan et ses paramètres sont pris quand une autre machine les a écrits plus récemment ; quand les paramètres changent, ils sont envoyés dix secondes plus tard, les changements de ces secondes ensemble. Avant de prendre les paramètres du Gist, ceux de la machine sont gardés dans le dossier de données (`settings-backup-<date>.json`, les cinq derniers) et une notification « Paramètres mis à jour depuis le Gist » propose de les annuler. Sans `gh` ou sans connexion à GitHub, la raison est affichée et rien n'est fait.

#### Fermer un terminal ou l'IDE prévient des programmes encore en cours

Fermer un volet, un onglet ou une fenêtre de terminal, ou quitter l'IDE, demande confirmation quand un programme tourne encore dans un de ses shells, et le nomme.

#### Les motifs de la fenêtre TODO, et un filtre

Settings > Editor > TODO liste les motifs des commentaires TODO, comme IntelliJ : des expressions régulières, chacune sensible ou non à la casse, `\btodo\b.*` et `\bfixme\b.*` par défaut. Un motif invalide est signalé sous son champ et ignoré. La fenêtre TODO les utilise et relit le projet quand ils changent. Elle a un champ de filtre, qui garde les TODO dont le texte ou le chemin du fichier contient ce qui est tapé. Sa commande `window.todo.list` n'a pas de raccourci par défaut (Alt+6 est celui de Problems) et s'en voit donner un dans Settings > Keymap.

#### TOML : serveur de langage et schémas

Les fichiers TOML ont les erreurs, la complétion des clés et les infobulles de taplo (sur le PATH, sinon téléchargé et vérifié par l'IDE depuis « TOML : installer le serveur de langage »). `Cargo.toml`, `pyproject.toml`, `rust-toolchain.toml` et `.cargo/config.toml` sont vérifiés d'après leurs schémas de SchemaStore. Sans taplo, l'IDE montre les erreurs de syntaxe et complète les tables, les clés de `[package]`, `[profile.*]` et `[lib]`, les champs d'une dépendance et les éditions d'un `Cargo.toml`.

#### Le visualiseur web sous Linux

Le visualiseur web s'ouvre aussi sous Linux, avec WebKitGTK, dans la fenêtre principale de l'IDE comme sous Windows et macOS. Il a besoin d'une fenêtre X11 : sous Wayland, il dit comment lancer l'IDE avec X11 (par XWayland) et propose d'ouvrir la page dans le navigateur du système. WebKitGTK 4.1 doit être installé (`libwebkit2gtk-4.1`).

### Fixes

- Bibliothèques à jour : egui 0.38, similar 3, fancy-regex 0.21 et wry 0.58

#### Les modifications d'un serveur de langage vont dans l'éditeur ouvert

Quand un serveur de langage modifie un fichier ouvert (refactorisation, renommage, déplacement), les modifications sont faites dans l'éditeur, à leur place, et s'annulent en une fois : le curseur, les blocs repliés et les marques restent sur leur code, et le fichier n'est pas écrit sur le disque, même avec des modifications non enregistrées. Un fichier ouvert que le serveur renomme est déplacé tel qu'il est sur le disque, et son onglet le suit sans perdre ce qui n'était pas enregistré. Les fichiers qui ne sont pas ouverts restent écrits sur le disque.

#### Coller un gros texte ne fait plus planter l'IDE

Coller un gros texte, par exemple d'une seule ligne par-dessus un fichier plus long, pouvait arrêter l'IDE (« index out of bounds » dans l'éditeur). Une ligne qui n'existe plus est maintenant lue comme vide.

#### Docker : « Inspecter » dans un onglet, une console par conteneur

« Inspecter » un conteneur, une image, un volume ou un réseau ouvre son JSON dans un onglet de l'éditeur en lecture seule, coloré, au lieu d'un panneau à droite de la fenêtre Docker ; le même élément inspecté à nouveau reprend son onglet. Les logs, Compose up et la construction d'une image s'exécutent dans une console par conteneur, service ou image, que la commande suivante sur le même élément reprend, sans ajouter de configuration d'exécution temporaire. Dans Kubernetes, Describe et YAML s'ouvrent aussi dans un onglet en lecture seule.

#### Les refactorisations lisent les fichiers ouverts dans leur éditeur

Changer la signature (JavaScript, TypeScript, Rust) et renommer lisent un fichier ouvert dans son éditeur, avec ses modifications non enregistrées, et non plus sur le disque : les appels et les noms changent à leur place, même quand le fichier a changé depuis son dernier enregistrement. Un fichier ouvert change dans son éditeur et s'annule en une fois ; seuls les fichiers qui ne sont pas ouverts sont écrits sur le disque. Avant un renommage, le serveur de langage reçoit le texte des fichiers ouverts qui ont changé sans être affichés, pour que les places qu'il donne soient celles de l'éditeur.

#### La gouttière des vues scindées est celle de l'éditeur principal

Un fichier ouvert dans un autre groupe d'éditeurs montre la même gouttière que dans l'éditeur principal : marques de modification Git, icônes d'exécution (tests, `main`, requêtes HTTP, Dockerfile et services Compose), barres de couverture, annotations Git, points d'arrêt et ligne d'exécution du débogueur, et le menu de la gouttière. Un clic sur une icône d'exécution ou une entrée du menu agit sur le fichier de cette vue, pas sur celui de l'éditeur actif. Les deux éditeurs construisent leur gouttière au même endroit, pour rester identiques.

## 0.8.0 (2026-12-16)

### Features

#### CSV : chercher une colonne par son titre, et les fichiers NDJSON en couleurs

Le tableau des fichiers CSV a un champ **Chercher une colonne** : il ne montre que les colonnes dont le titre contient le texte tapé, sans tenir compte de la casse. Une colonne sans titre, ou un fichier sans ligne d'en-tête, se cherche par sa lettre (`A`, `B`, … `AA`). Le tri reste celui choisi, et les largeurs du tableau entier reviennent quand le champ est vidé.

Les fichiers `.ndjson` et `.jsonl` (une valeur JSON par ligne) sont colorés comme du JSON et prennent son icône.

#### Détails d'un dossier : une fenêtre redessinée

La fenêtre des détails d'un dossier est redessinée : le nom et l'emplacement en tête, puis la taille, les fichiers et les dossiers dans trois cartes. Elle s'ouvre par le menu du dossier ; le bouton « i » de l'arbre du projet est retiré.

#### Paramètres : une fenêtre redessinée

La fenêtre des paramètres est redessinée : la barre latérale prend toute sa hauteur, avec le titre, la recherche et l'arbre des pages, et suit les coins arrondis de la fenêtre. La page commence tout en haut, son fil d'Ariane à côté du bouton de fermeture, et **OK**, **Annuler** et **Appliquer** sont sous la page.

#### Lancer les tests depuis l'éditeur, avec leurs résultats en arbre

Une icône prend la place du numéro de ligne devant chaque test, chaque groupe de tests et chaque `main` : un clic le lance. Après l'exécution, elle garde un point vert ou rouge.

La fenêtre **Tests** (**Alt+4**) montre les résultats en arbre, avec la sortie de chaque test et des liens vers les lignes citées. On y relance tous les tests (**Ctrl+F5**), seulement ceux en échec, ou une branche de l'arbre, et on arrête l'exécution (**Ctrl+F2**). **Ctrl+Maj+F10** lance le test sous le curseur.

Sont reconnus : `cargo test`, Vitest, Jest, `node:test`, Bun, pytest, Maven et Gradle.

#### Des thèmes à vous : couleurs, composants, et le clair ou le sombre du système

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

## 0.7.0 (2026-12-08)

### Breaking Changes

#### La couleur du projet sur toute la fenêtre, une couleur et une icône au choix

Le halo de la couleur du projet ne s'arrête plus à la barre du haut : il part du coin en haut à gauche et s'étend derrière toute la fenêtre, comme dans IntelliJ. Sur ce fond, le survol des menus (**Fichier**, **Édition**…) et des boutons à icône est un voile translucide au lieu d'un aplat, et les séparateurs des menus déroulants se voient enfin.

Dans **Paramètres › Apparence**, chaque projet choisit sa couleur (huit couleurs proposées, une couleur libre, ou **Automatique**) et son icône : une image SVG, PNG, JPEG, WebP ou BMP, ramenée d'elle-même à 256 pixels. Les deux sont enregistrées dans le dossier `.atelier` du projet, donc partagées avec l'équipe, et se retrouvent dans la liste des projets.

### Features

#### Se connecter à GitHub et cloner un de ses dépôts

La fenêtre **Cloner un dépôt** a une partie GitHub. **Se connecter à GitHub** lance la connexion de la CLI GitHub (`gh`) : l'IDE affiche le code à saisir sur la page que GitHub ouvre dans le navigateur, puis fait de `gh` le fournisseur d'identifiants de Git pour github.com (`gh auth setup-git`), pour que les dépôts privés se clonent sans mot de passe.

Une fois connecté, la fenêtre liste les dépôts du compte, les derniers poussés d'abord, avec un champ pour chercher : un clic sur un dépôt remplit son URL.

#### Les détails d'un dossier, et les projets récents dans la barre des tâches de Windows

Dans l'arbre du projet, un dossier déplié a maintenant l'icône d'un dossier ouvert. **Afficher les détails**, dans le menu contextuel d'un dossier ou par le bouton de sa ligne quand il est sélectionné, donne son emplacement, le nombre de fichiers et de dossiers qu'il contient et la place qu'il occupe ; le calcul se fait en arrière-plan.

Sous Windows, les projets récents apparaissent dans la liste de l'IDE : clic droit sur son bouton dans la barre des tâches, ou à droite de son nom dans la recherche du menu Démarrer.

#### Des boutons de fenêtres d'outils que l'on place où l'on veut

Les boutons des barres latérales se déplacent : on les glisse à gauche ou à droite, en haut ou en bas, ou on passe par **Déplacer vers** dans leur menu contextuel. Une fenêtre d'outils s'ouvre du côté où se trouve son bouton : **Traductions** glissé en haut à droite s'ouvre dans le panneau de droite. Cela vaut aussi pour **Projet**, **Terminal** et **Notifications**.

Le même menu masque un bouton (**Masquer**), le fait revenir (**Boutons des fenêtres d'outils**) et remet tout en place (**Rétablir la disposition par défaut**).

### Fixes

#### L'écran d'accueil ouvre le projet dans sa fenêtre, et ses champs se remplissent

Depuis l'écran d'accueil, **Cloner un dépôt…** ouvrait une fenêtre où l'on ne pouvait rien saisir : le champ de recherche des projets reprenait le clavier à chaque instant. Dans cette fenêtre comme dans **Nouveau tag**, le premier champ ne reprend plus non plus le clavier aux suivants.

Choisir un projet sur l'écran d'accueil l'ouvre dans une nouvelle fenêtre et ferme celle de l'accueil, au lieu de redimensionner et de remplir la même fenêtre, ce qui la faisait clignoter.

## 0.6.1 (2026-11-28)

### Fixes

#### Les diffs s'ouvrent dans l'éditeur, comme un fichier

Le diff d'une modification ou d'un commit ne s'ouvre plus dans une fenêtre à part, mais dans un onglet de l'éditeur, comme un fichier. **Côte à côte**, la version d'avant à gauche et celle d'après à droite sont deux vrais éditeurs en lecture seule, avec la coloration du langage et leurs vrais numéros de ligne : on peut y sélectionner et copier, et ils défilent ensemble, ligne en face de ligne. Entre les deux, comme dans IntelliJ, chaque changement de gauche est relié à sa place à droite par une bande de sa couleur, et une ligne marque dans l'autre éditeur l'endroit d'un ajout ou d'une suppression. Le diff s'ouvre sur son premier changement. En **unifié**, un seul éditeur montre les lignes supprimées au-dessus de celles qui les remplacent, avec les numéros de ligne d'avant et d'après. Les lignes ajoutées, supprimées et modifiées ont le fond de leur changement ; F7 et Maj+F7 vont d'une différence à l'autre, et la vue unifiée peut masquer les lignes identiques. Rouvrir le même diff revient à son onglet.

#### Des fenêtres qui ne ferment plus l'IDE, un terminal dans sa fenêtre, un partage plus clair

Fermer le dernier onglet d'une fenêtre ouverte avec **Ouvrir dans une nouvelle fenêtre** faisait planter tout l'IDE ; elle se ferme désormais seule, et les fichiers restent ouverts dans la fenêtre principale. Fermer le dernier onglet d'un partage de l'éditeur ne laisse plus de zone vide : l'éditeur principal reprend toute la place.

Un onglet de terminal s'ouvre lui aussi dans une fenêtre à part : **Ouvrir dans une nouvelle fenêtre** dans le menu de son onglet, ou en le glissant (lui ou l'un de ses volets) hors de la fenêtre. Ses shells continuent d'y tourner, on peut la partager à droite ou en bas ; son bouton **Remettre dans le panneau Terminal**, ou simplement la fermer, le remet dans le panneau avec les mêmes shells.

Une fenêtre de l'éditeur revient dans la fenêtre principale avec **Remettre dans la fenêtre principale** (menu d'un de ses onglets), ses partages tels quels. Un onglet glissé d'une fenêtre de l'IDE à une autre s'y dépose, au milieu ou sur le côté visé, au lieu d'ouvrir une nouvelle fenêtre.

Le partage se comporte de la même façon dans l'éditeur et le terminal : la zone où l'onglet va se poser est surlignée avec ce qu'il va faire (« Partager à gauche », « Ouvrir ici »…). Les séparateurs se saisissent plus facilement, suivent la souris sans sauter, et un double-clic redonne la même taille aux deux côtés.

#### Moins de mémoire, et le texte des champs de recherche à côté de la loupe

L'historique d'annulation d'un fichier est désormais borné (10 000 étapes, 32 Mo de texte) : chaque reformatage ou collage gardait une copie du texte remplacé, et un fichier modifié toute une journée faisait grossir la mémoire sans fin. Les blocs de code de l'aperçu Markdown et des notebooks Jupyter partagent la même coloration syntaxique, au lieu de la recharger pour chaque notebook ou à chaque fermeture d'un fichier Markdown. Les polices de secours du système (Nerd Font, symboles) ne sont plus copiées à chaque changement de police.

Le texte tapé dans les champs de recherche ne passe plus sous la loupe à gauche, et le message de commit Git retrouve sa marge.

## 0.6.0 (2026-11-25)

### Breaking Changes

#### Un éditeur visuel Markdown, JS/TS plus complet, et Rechercher dans les fichiers comme Maj Maj

Un fichier Markdown a un quatrième mode d'affichage, **Éditeur visuel** : le document rendu, dont un bloc cliqué passe en édition à l'endroit du clic, avec une barre d'outils (gras, italique, barré, code, lien, titres, listes, cases à cocher, citation, bloc de code, tableau, ligne) et Ctrl+B, Ctrl+I, Ctrl+K ; Échap le quitte. Dans l'aperçu, les puces et les numéros sont alignés sur le texte, les tableaux ont de la marge dans leurs cellules, un en-tête marqué et des lignes alternées, et les lignes vides en plus sont gardées. L'aperçu ne plante plus sur un long fichier ni sur un fichier modifié par une IA pendant qu'il est ouvert.

En JavaScript et TypeScript, **Trouver les usages** d'un `export default` (ou d'un nom exporté) trouve ses imports dans tout le projet, même sous un autre nom, à travers les ré-exports et les fichiers `index`. Le survol montre le type et la documentation d'un nom importé et d'un export par défaut, et le serveur TypeScript lit le projet entier : la barre d'état indique quand il le charge.

Ctrl+Maj+F ouvre **Rechercher dans les fichiers** dans la fenêtre de **Rechercher partout** : les correspondances du texte arrivent pendant la frappe, surlignées, et Ctrl+Entrée les montre toutes dans la fenêtre Recherche, pour les remplacer. Maj Maj ouvre de nouveau **Rechercher partout** (egui 0.37 compte Maj comme une touche, ce qui l'empêchait). Aller à une déclaration, un usage ou un résultat fait défiler l'éditeur sans animation.

### Features

#### Glisser les fichiers de l'arbre hors de l'IDE

Un fichier ou un dossier de l'arbre du projet, ou toute la sélection, se glisse hors de la fenêtre comme depuis l'Explorateur : sur le bureau, dans un dossier, dans une page web qui reçoit des fichiers ou dans un autre programme. Ce sont des copies : le projet garde ses fichiers. Pour l'instant sous Windows.

#### Les linters et formateurs des plugins, et deux corrections au démarrage

Un plugin natif peut désormais lire les documents des fichiers qu'il annonce (`Info::lints`) et y trouver des problèmes : ils s'affichent dans l'éditeur, la gouttière et **Problèmes** avec ceux du langage, même pour un fichier qu'aucun langage de l'IDE ne prend en charge (Markdown, shell, Dockerfile…). Il peut aussi formater ceux qu'il annonce (`Info::formats`) : **Reformater le code** passe d'abord par lui, et l'IDE garde son propre formateur quand le plugin le laisse. L'interface des plugins passe en 0.5 (`document`, `format`, `diagnostics`, `formatted`), sans changer d'ABI. Chaque problème peut porter ses corrections : Alt+Entrée les propose sur le problème, avec « corriger tous les problèmes » d'un outil quand il en a plusieurs. Une ampoule apparaît dans la gouttière sur la ligne du curseur quand elle a un problème : un clic dessus ouvre ces corrections. Le plugin **Lint** s'en sert pour ESLint, Oxlint, Biome, Stylelint, Ruff, ShellCheck et d'autres, avec Prettier et Oxfmt.

Le bouton **Cloner** de l'écran d'accueil ouvre de nouveau la fenêtre de clonage : hors d'un dépôt Git, le plugin Git se réinitialisait à chaque image et l'effaçait aussitôt. Elle reste aussi ouverte quand on revient dans l'IDE après avoir copié l'adresse ailleurs.

Sous Windows, la fenêtre du démarrage n'a plus de rectangle gris autour de sa carte : la fenêtre est la carte, et c'est le système qui dessine son ombre et ses coins arrondis.

#### Un visualiseur web dans l'éditeur

Le plugin intégré **Visualiseur web** ouvre des pages web dans un onglet de l'éditeur, comme un navigateur : **Web : ouvrir une page** dans la palette, une barre d'adresse (une adresse, un chemin ou des mots à chercher), précédent, suivant, recharger, les outils de développement et l'ouverture dans le navigateur du système. Un lien vers une nouvelle fenêtre ouvre un nouvel onglet. Une adresse tapée dans **Rechercher partout** (Maj Maj) s'ouvre dans le visualiseur, et Maj Maj marche aussi depuis la page. Les fichiers `.url` (raccourcis Internet) s'ouvrent dedans, et un fichier HTML montre sa page à côté de sa source, rechargée à chaque enregistrement. Il utilise le moteur web du système (WebView2 sous Windows, WebKit sous macOS) ; pas encore sous Linux.

Une IA le pilote par le serveur MCP de l'IDE, avec les outils `web_*` : ouvrir une page, lire ses éléments numérotés (`web_snapshot`) et son texte, cliquer, taper, faire défiler, attendre, exécuter du JavaScript, lire la console et en prendre une capture (`web_screenshot`, en image).

## 0.5.0 (2026-11-18)

### Breaking Changes

#### Groupes d'éditeurs et fenêtres, Ctrl+clic instantané, et une interface qui ne bloque plus sur le disque

L'éditeur se divise comme dans IntelliJ : à droite ou en bas, autant de fois que voulu, chaque groupe avec ses propres onglets. Un onglet glissé sur un bord d'un groupe le divise, sur son milieu le rejoint, hors de la fenêtre ouvre une fenêtre à lui. Les séparateurs redimensionnent les groupes, dessinés comme des îlots arrondis.

Ctrl+clic va à la déclaration dans l'image même du clic, en reprenant la réponse trouvée pendant que Ctrl était tenu sur le mot ; un fichier qui n'était pas ouvert est attendu un court instant. Avec Ctrl tenu, une adresse sous la souris est soulignée et un clic l'ouvre : dans le navigateur, ou dans l'éditeur pour une adresse `file://`.

**Search Everywhere** liste les fichiers dès son ouverture, trouve les fichiers par leur chemin et les correspondances du texte dans les fichiers du projet, coupe ses lignes avec `…` et montre l'icône du plugin de chaque commande. Ctrl+Shift+F ouvre de nouveau **Find in Files**, et non la recherche dans le fichier.

Dans `package.json`, Ctrl+Espace dans la version d'une dépendance propose ses versions publiées sur npm, la plus récente d'abord. L'arborescence du projet copie, coupe et colle fichiers et dossiers (Ctrl+C, Ctrl+X, Ctrl+V).

Le serveur MCP peut être déclaré une fois **pour tous les projets**, dans la configuration de l'utilisateur (celle de la distribution pour un projet WSL) : plus de `.mcp.json` dans chaque projet. La barre d'état indique WSL devant le chemin d'un projet qui vit dans une distribution.

Le serveur MCP a des **contrôles de qualité** pour le code TypeScript, JavaScript et Rust : `crapper` (score CRAP de chaque fonction), `dryer` (fonctions dupliquées), `verifier` (fonctions à fusionner dans leur unique appelant) et `mutator` (test par mutation, dans des copies du projet) ; `checker` lance les trois premiers, `cleaner` les quatre. Chacun est aussi une commande de l'agent (`/mcp__atelier__checker`…) qui corrige ce qu'il trouve. Une analyse en cours s'affiche dans la barre d'état, avec un bouton pour la mettre en pause.

Sur un disque lent, comme un partage WSL, la fenêtre ne se fige plus : les dates des fichiers, le parcours du projet, la liste des fichiers, les erreurs de syntaxe, les symboles et le texte de Git sont lus en arrière-plan, et la liste des fichiers d'un gros projet est bien plus rapide.

Dans le terminal, Ctrl+C interrompt de nouveau, et un clic droit sur une sélection la copie. Valider une suppression déjà indexée dans Git n'échoue plus.

L'aperçu Markdown ne plante plus sur un bloc HTML suivi d'une lettre accentuée, et dispose ces blocs comme écrits (lignes centrées, tableaux, tailles des images, images du web). Les fichiers `.mts` et `.cts` sont du TypeScript. Les barres de défilement sont fines et translucides.

Les dépendances passent à egui 0.37 (toujours avec le rendu OpenGL, qu'utilisent les plugins natifs), resvg 0.49, quick-xml 0.42, sysinfo 0.40 et vt100 0.18.

## 0.4.0 (2026-11-04)

### Breaking Changes

#### Le lecteur multimédia devient un plugin, et un onglet Langages

Le lecteur de musique et de vidéos n'est plus intégré : c'est désormais le plugin natif `media-viewer`, à installer depuis **Plugins › Marketplace**, comme `database`, `msoffice-viewer` et `gltf-viewer`. rodio et le téléchargement de ffmpeg sortent des dépendances de l'IDE.

La fenêtre **Plugins** a trois onglets : **Plugins** (intégrés et installés), **Marketplace** (les plugins publiés, avec les fichiers qu'ils ouvrent) et **Langages**. Un langage est automatique par défaut : activé tant que le projet contient un de ses fichiers (un `.rs` pour Rust, un `.py` pour Python…).

L'onglet **Plugins** a un bouton **Tout mettre à jour** quand des plugins installés ont une version plus récente.

Avec Git, les marqueurs des lignes modifiées forment une barre continue sur les lignes voisines, et la souris sur une modification ou une suppression montre ce qu'étaient les lignes. Les sous-modules Git ont une icône et une couleur à eux dans l'arborescence.

Le serveur MCP a une commande `pr` : elle vérifie que tous les commits de la branche suivent les règles du dépôt, fait écrire un titre et une description exacts de ce que fait la branche, sans aucune attribution (« Generated with… », `Co-authored-by`), pousse la branche et ouvre la pull request avec `gh`.

Dans la barre d'état, un clic sur la fin de ligne (LF, CRLF, CR) la change dans tout le fichier, et un clic sur l'encodage rouvre le fichier avec un autre encodage ou le convertit (UTF-8, UTF-8 BOM, UTF-16, Windows-1252, ISO-8859-15, Shift_JIS…). Un fichier qui n'est pas en UTF-8 s'ouvre désormais (encodage détecté par sa marque d'ordre des octets, sinon Windows-1252) et s'enregistre dans son encodage.

La fenêtre de l'installeur a une ombre.

Le `plugin.json` d'un plugin natif liste les extensions des fichiers qu'il prend en charge, et leurs icônes sont dans son dossier `extensions/` (`a+b.svg`). `atelier-cli` (dépôt `api`) crée un plugin (`atelier-cli plugin create`) et produit le fichier à installer (`atelier-cli plugin compile`).

## 0.3.0 (2026-11-03)

### Breaking Changes

#### Plugins natifs v2 : une interface stable, et un onglet Disponibles

Les plugins natifs passent à la version 2 de leur interface (`atelier-plugin-api` 0.3) : l'IDE et un plugin ne partagent plus que des types et des fonctions C. Un plugin dessine avec son propre egui, que l'IDE nourrit et dont il peint les maillages et les textures, avec son apparence, ses polices et ses icônes. Il se compile donc seul, avec n'importe quel compilateur, et se charge dans toutes les versions d'Atelier qui lisent la même version de l'interface : plus besoin de le recompiler à chaque version de l'IDE. Les plugins de la version 1 (Atelier 0.2) ne se chargent plus : installez leur nouvelle version.

**Plugins › Disponibles** liste les plugins publiés que cet Atelier sait charger, avec **Installer**, et **Mettre à jour** quand une version plus récente est sortie.

L'explorateur de bases de données (MongoDB, PostgreSQL, MySQL) et la visionneuse Microsoft Office (Word, Excel, PowerPoint, export PDF) ne sont plus intégrés : ce sont désormais les plugins natifs `database` et `msoffice-viewer`, à installer depuis **Plugins › Disponibles**, comme la visionneuse 3D `gltf-viewer`. Les connexions enregistrées sont gardées.

Chaque notification a un bouton pour copier son message, dans le panneau des notifications et dans ses bulles.

## 0.2.0 (2026-11-03)

### Breaking Changes

#### Plugins natifs, et la visionneuse 3D devient un plugin à installer

Un plugin externe peut apporter une bibliothèque dynamique (`"library"` dans son manifeste, rangé dans `.atelier/plugins/<plugin>/plugin.json`), qui dessine dans l'IDE comme un plugin intégré et ouvre des fichiers dans un onglet de l'éditeur. Elle n'est chargée qu'une fois le plugin activé dans le projet. Atelier refuse une bibliothèque qui n'a pas été compilée exactement comme lui (même compilateur, mêmes crates) au lieu de la charger. Les plugins implémentent le crate `atelier-plugin-api`.

Un plugin natif s'installe depuis son fichier (`<plugin>.atelier-plugin`) : **Plugins › Installer un plugin depuis un fichier** (le bouton +). Il est installé une fois, dans l'IDE, pour tous les projets, et activé ; sa page a un bouton **Désinstaller**.

La visionneuse de modèles 3D (glTF, GLB) n'est plus intégrée : c'est désormais le plugin natif `gltf-viewer`, publié pour chaque version d'Atelier (release `plugins/gltf-viewer/vX.Y.Z` du dépôt des téléchargements). Installez `gltf-viewer.atelier-plugin` pour continuer à ouvrir les modèles en 3D.

### Features

#### Fiches des plugins, partagées avec la documentation

Le nom, le résumé et l'icône de chaque plugin intégré viennent de sa fiche : le front matter de sa page de documentation, dans le dossier `doc` du plugin. La fenêtre Plugins et ses menus montrent donc les mêmes textes et le même logo que le catalogue de la documentation ; les langages y ont désormais leur logo au lieu de l'engrenage.

La documentation a un catalogue des plugins, avec une recherche et un filtre par catégorie, et la page de chaque plugin vit à côté de son code.

#### Plugin YAML / TOML, et coloration des langages par leur plugin

**YAML / TOML.** Un nouveau plugin colore et reformate (Ctrl+Alt+L) les fichiers YAML et TOML en gardant les commentaires, les guillemets et l'ordre des clés ; un reformatage qui changerait les données du fichier est refusé. Le menu contextuel d'un fichier `.yaml` ou `.yml` de l'arbre du projet propose « Convertir en JSON », qui écrit le JSON à côté du fichier et l'ouvre.

**Coloration.** La coloration d'un langage vient de son plugin (JavaScript, Rust, Java, Markdown, YAML / TOML) : un plugin désactivé laisse ses fichiers en texte brut. Les fichiers TOML, que la coloration ne connaissait pas, sont désormais colorés, et le plugin Cargo colore `Cargo.lock`.

#### Plugins activés par projet, dans `.atelier`

Les plugins activés et désactivés sont propres à chaque projet : leur état est écrit dans `.atelier/config.json` (section `plugins`), qui peut se partager avec le projet, et non plus dans les réglages de l'IDE. À l'ouverture d'un projet, chaque plugin qu'il ne mentionne pas encore y est inscrit : Git en `"auto"`, activé tant qu'il existe un `.git` dans le projet (un dossier, ou le fichier d'un worktree ou d'un sous-module) : il s'active de lui-même après un `git init` et se désactive si le dépôt disparaît, jusqu'à ce qu'on le règle à la main dans la fenêtre Plugins ; les autres comme ils l'étaient dans les réglages de l'IDE. Les plugins ne font plus partie des réglages exportés ou synchronisés.

#### Schémas JSON, et celui de package.json

Les fichiers JSON signalent leurs erreurs de syntaxe pendant la frappe ; les commentaires et les virgules finales des réglages d'outils (`tsconfig.json`…) ne sont pas des erreurs.

Un fichier JSON peut avoir un schéma : celui que nomme sa clé `$schema` (un fichier du projet, ou l'adresse d'un schéma qu'apporte un plugin), sinon celui qu'un plugin apporte pour son nom. Ses valeurs sont alors vérifiées, ses clés et leurs valeurs complétées, et une clé est décrite sous la souris. Le plugin Node.js apporte le schéma de `package.json`.

#### Sous-plugins, et GitHub sous Git

**Sous-plugins.** Un plugin peut avoir des sous-plugins, affichés sous lui dans la fenêtre Plugins : un sous-plugin ne fonctionne que quand son parent est activé, et se désactive à part.

**GitHub.** Le premier, sous Git. Sa fenêtre Pull Request montre la pull request de la branche courante, la décision et le commentaire de chaque revue, et les commentaires des revues sur le code, par conversation ; une conversation ouvre son fichier à sa ligne. Il passe par la CLI GitHub (`gh`). Il apporte aussi les schémas des workflows GitHub Actions et de `dependabot.yml`.

**Schémas YAML.** Les schémas valent aussi pour les fichiers YAML : ceux qu'apporte un plugin, ou celui que nomme un commentaire `# yaml-language-server: $schema=…`. Valeurs vérifiées, clés et valeurs complétées, description sous la souris.

### Fixes

#### Les téléchargements passent dans `atelier-ide-org/releases`

Atelier déménage dans l'organisation GitHub `atelier-ide-org`. Le lanceur cherche désormais les mises à jour dans le dépôt public [`atelier-ide-org/releases`](https://github.com/atelier-ide-org/releases), qui ne contient que les fichiers des releases. Il se met à jour de lui-même : rien à faire. La documentation a son propre dépôt, `atelier-ide-org/docs`, et une nouvelle adresse : <https://atelier-ide-org.github.io/docs/>.

## 0.1.4 (2026-10-31)

### Features

#### CSS, SCSS, Sass et Less

Les fichiers `.css`, `.scss`, `.sass` et `.less` sont colorés (sélecteurs, propriétés, variables, mixins, interpolations) et analysés sans serveur : erreurs de syntaxe, structure, complétion des propriétés, des valeurs, des couleurs, des pseudo-classes, des `@règles`, des variables et des mixins, aller à la déclaration et occurrences des variables, mixins, classes et keyframes. Le serveur de langage de VS Code (« CSS : installer » dans Rechercher partout, avec Node.js) ajoute les erreurs complètes, la documentation et le renommage pour CSS, SCSS et Less.

Une pastille s'affiche devant chaque couleur (`#hex`, `rgb()`, `hsl()`, noms). Un clic ouvre un sélecteur de couleur (teinte, opacité, couleur d'avant et d'après, hexadécimal, canaux, format d'écriture) qui modifie la couleur dans le texte ; un Ctrl+Z annule tous les changements faits avec le sélecteur.

Reformater le code (Ctrl+Alt+L) remet une déclaration et un sélecteur par ligne, même pour un fichier minifié. Le clic droit propose aussi **Minifier** (écrit `nom.min.css`) et **Transformer en SCSS, Less ou Sass** : variables, mixins, `@extend` et interpolations suivent, et les règles CSS qui se suivent sont imbriquées. Le fichier est écrit à côté, sans jamais en écraser un.

Ctrl+/ entoure les lignes CSS de `/* */`.

#### Fenêtres centrées, écran de démarrage et plantages expliqués

Une fenêtre s'ouvre toujours au milieu de l'écran où se trouve la souris, à sa taille par défaut ou à ce que l'écran permet. Elle ne revient plus toute petite dans le coin en haut à gauche après avoir été fermée réduite, et rouvre agrandie si la précédente l'était. Son bouton dans la barre des tâches suit la fenêtre quand elle passe sur un autre écran.

Chaque projet ouvert dans une nouvelle fenêtre est un programme à part : fermer la première fenêtre ne ferme plus les autres.

Lancé sans dossier, Atelier ouvre un écran de démarrage avec les projets récents, « Ouvrir… », « Cloner un dépôt… » et **« Nouveau projet… »** (un nom et un emplacement), au lieu d'ouvrir le dossier du programme.

Quand Atelier s'arrête de façon inattendue (erreur, mémoire saturée), la cause est écrite dans `logs/crash.log` du dossier de données et la fenêtre suivante le signale. Les lignes très longues (code minifié) ne sont affichées que sur leurs 10 000 premiers caractères : elles pouvaient prendre des gigaoctets de mémoire. Fermer l'onglet d'un gros fichier libère aussi ce que les plugins gardaient pour lui.

#### Lecteur multimédia : musique et vidéos

Les fichiers MP3, WAV, FLAC, OGG et M4A s'ouvrent dans un lecteur, sans rien à installer. Les vidéos MP4, MKV, AVI, MOV et WebM (et les sons comme Opus) sont lues avec ffmpeg : celui du PATH, ou un build que le lecteur propose de télécharger (Windows et Linux), vérifié par sa somme SHA-256.

Lecture et pause (Espace ou clic sur l'image), déplacement dans le fichier (barre de temps, ← et →), volume et son coupé. Un fichier se met en pause quand son onglet n'est plus affiché.

#### Menu contextuel de l'éditeur et « Ajouter au .gitignore »

Un clic droit dans le texte ouvre un menu : couper, copier, coller, tout sélectionner, étendre la sélection, commenter, dupliquer, reformater le code et, dans du code, les actions contextuelles, aller à la déclaration, trouver les utilisations, la documentation et renommer. Les commandes des plugins pour le fichier s'y ajoutent. Le clic droit garde la sélection quand il tombe dedans.

Dans l'arborescence du projet, le groupe Git du clic droit propose **« Ajouter au .gitignore »** pour un fichier, un dossier ou toute la sélection. Une notification prévient quand git suit déjà le fichier, que le `.gitignore` n'ignore alors pas.

#### Plugin Cargo, et Jupyter séparé de Runtimes

**Cargo.** Une fenêtre Cargo, sur le rail de droite des projets qui ont un `Cargo.toml`, liste les paquets et les workspaces du projet avec leurs cibles (binaires, exemples, tests, benchmarks). Un double-clic exécute une cible ; le menu d'un `Cargo.toml` compile, vérifie, teste, lance Clippy, formate, ouvre la documentation, met à jour les dépendances ou nettoie.

**Jupyter.** Les notebooks ont leur propre plugin, Jupyter, qui se désactive sans toucher aux environnements du projet ; le plugin Runtimes ne s'occupe plus que des Python, JDK et Node.js du projet et de son `.venv`.

#### Python

Sans serveur, Atelier connaît les fichiers Python par lui-même : erreurs de syntaxe, structure (classes, méthodes, fonctions, noms du module), occurrences d'un nom dans sa portée, aller à la déclaration (paramètres, affectations, boucles, imports, `self.x`), complétion des noms du fichier, des membres de `self`, des mots-clés et des fonctions intégrées, et modèles (`main`, `init`, `try`, `prop`…).

pyright (ou basedpyright, pris dans le venv du projet, le `PATH`, ou installé avec « Python : installer » dans Rechercher partout) prend le relais : types, erreurs, documentation, renommage, avec les paquets du `.venv` du projet. Reformater le code passe par ruff, sinon black. Les fichiers `.pyi` et `.pyw` sont aussi du Python.

### Fixes

#### Couleurs du code dans les template strings

En TypeScript, le code entre `${` et `}` d'une template string n'est plus coloré comme la chaîne : il garde les couleurs du code. En JavaScript, les appels de méthode (`liste.join(…)`) prennent la couleur des fonctions, comme en TypeScript.

## 0.1.3 (2026-10-16)

### Features

#### Éditeur, navigation et intelligence du code d'IntelliJ

**Éditeur.** Plusieurs curseurs : Alt+J ajoute l'occurrence suivante de la sélection, Alt+Maj+J retire la dernière, Ctrl+Alt+Maj+J les prend toutes, Alt+Maj+clic ajoute ou retire un curseur. La sélection en colonne se fait en glissant avec Alt, ou après Alt+Maj+Inser. Ctrl+Maj+Haut/Bas déplace l'instruction entière, bloc compris. Ctrl+Alt+T entoure la sélection (accolades, `if`, `try`, guillemets…) et propose vos modèles. Le fichier `templates.json` du dossier de données ajoute des modèles de code à la complétion et à « Entourer de ». L'éditeur peut être partagé en deux (Partager à droite ou en bas, dans le menu des onglets), les lignes qui ouvrent les blocs restent en haut, le fil d'Ariane montre où est le curseur. F11 pose un signet, Maj+F11 les liste, Ctrl+Maj+1…9 en pose un numéroté et Ctrl+1…9 y va. L'historique local garde une copie à chaque enregistrement (« Afficher l'historique local ») et montre en choisissant une version ce que sa restauration changerait, avant de la restaurer. Les fichiers de 4 à 64 Mo s'ouvrent en lecture seule.

**Navigation.** Ctrl+Maj+A cherche une action, Ctrl+Maj+E liste les emplacements récents avec leur ligne, Ctrl+Tab change de fichier, Ctrl+Q affiche la documentation, Ctrl+Maj+I la définition, Ctrl+H et Ctrl+Alt+H les hiérarchies de types et d'appels. Ctrl+P ne sert plus à Rechercher partout : il affiche les paramètres de l'appel.

**Intelligence du code.** Les indications du serveur de langage (types, noms des arguments) s'affichent dans le code. Ctrl+P donne la signature de l'appel, avec le paramètre courant. Ctrl+Alt+Maj+T liste les refactorings du serveur pour la sélection. « Inspecter le code » cherche les erreurs de syntaxe de tous les fichiers du projet et les met dans Problèmes ; la fenêtre Commit prévient quand le code à valider en contient. L'orthographe des commentaires, des chaînes et des fichiers Markdown est vérifiée (anglais et français) : Alt+Entrée propose les mots proches et l'ajout au dictionnaire. Ces réglages sont dans Éditeur › Général.

**Correction.** Rechercher partout (double Maj) ne fige plus l'IDE sur un gros projet : la liste des fichiers se fait en arrière-plan et les recherches sont gardées d'une image à l'autre.

**Modèles.** Les modèles postfixes (`valeur.if`, `.var`, `.for`, `.return`, `.log`… selon le langage) prennent l'expression avant le point. Les modèles de code, postfixes et d'entourage de l'utilisateur se modifient dans Éditeur › Modèles de code. « Entourer de » connaît aussi les blocs de Python. Alt+Entrée, Ctrl+Alt+V/C/N/M : intentions et refactorings de l'IDE (extraire une variable, une constante, une méthode, inliner). « Inspecter le code » ajoute les erreurs des serveurs et de `tsc`.

### Fixes

#### Liens sur plusieurs lignes, icônes, sélection lisible et copie dans le terminal

Un lien qui tient sur plusieurs lignes s'ouvre en entier, qu'il soit coupé par le terminal ou par un programme qui coupe lui-même son texte, comme une IA : il est souligné sur toutes ses lignes.

La sélection est dessinée sous le texte, qui reste lisible.

Les icônes des invites et des outils en ligne de commande s'affichent avec une Nerd Font installée sur la machine, et les symboles manquants avec celle du système (Segoe UI Symbol sous Windows).

Un programme qui copie lui-même du texte (OSC 52), comme une IA en plein écran, le met dans le presse-papiers. Alt et une lettre envoient Échap puis la lettre : Alt+V colle une image dans une IA, Alt+B et Alt+F avancent d'un mot dans le shell.

## 0.1.2 (2026-10-15)

### Features

#### Runtimes du projet et notebooks Jupyter

Le nouveau plugin **Runtimes & Jupyter** installe un Python, des JDK et des Node.js dans le projet (`.atelier/runtimes`), vérifiés par leur SHA-256. Les nouveaux terminaux du projet les ont en tête du `PATH` (avec `JAVA_HOME` et le `.venv` activé). Les versions épinglées par `.python-version`, `.java-version`, `.sdkmanrc`, `.nvmrc` ou `.node-version` sont lues et proposées à l'installation.

Les fichiers `.ipynb` s'ouvrent en notebook : cellules éditées et exécutées sur place (Shift+Entrée) avec le Python du projet, sorties texte, images et Markdown, et ouverture dans JupyterLab.

### Fixes

#### Ctrl+clic vers un autre fichier sans sélection parasite

Un Ctrl+clic qui ouvrait la déclaration dans un autre fichier sélectionnait du texte dans ce fichier si la souris bougeait avant le relâchement du bouton.

#### Renommer (Maj+F6) s'applique à nouveau avec Entrée

Dans le champ de Renommer, Entrée ne faisait rien : le renommage ne s'appliquait jamais.

#### Renommer un nom importé renomme aussi sa déclaration

En JavaScript et TypeScript, Renommer (Maj+F6) sur une fonction importée, depuis un fichier qui l'utilise, ne changeait que ce fichier : l'import ne correspondait plus à rien. Le fichier qui la déclare et les autres fichiers qui l'importent sont maintenant renommés aussi, comme quand on renomme depuis la déclaration.

#### Sélection à la souris, copie et molette dans le terminal

Une sélection à la souris, dans l'éditeur comme dans le terminal, commençait quelques pixels après l'endroit cliqué : le premier caractère manquait, et Ctrl+C copiait parfois une sélection vide dans le terminal. Elle commence maintenant là où le bouton a été enfoncé.

Dans le terminal, la molette fonctionne aussi dans les programmes qui prennent tout l'écran (éditeurs, pagers, IA) : elle leur est envoyée comme des événements de molette s'ils suivent la souris, sinon comme les flèches ↑ et ↓.

## 0.1.1 (2026-10-11)

### Features

#### Installateur Windows, commande atelier, fenêtre de démarrage et nouveau logo

Sous Windows, `atelier-setup-windows-x86_64.exe` installe Atelier sans droits administrateur : raccourci dans le menu Démarrer, désinstalleur, et l'IDE déjà prêt sans téléchargement au premier démarrage. Comme VS Code, il met la commande `atelier` dans le PATH (cmd, PowerShell et Git Bash) : `atelier .` ouvre le dossier courant.

Comme Discord ou VS Code, le lanceur affiche une fenêtre avec le logo pendant qu'il cherche une mise à jour, la télécharge (avec sa progression) et l'installe, puis démarre l'IDE. En cas d'échec, elle explique pourquoi et propose de réessayer.

Aucune fenêtre de console ne s'ouvre plus au démarrage (installation de la commande `atelier`, liste des distributions WSL). Quand aucune release n'est trouvée, le message explique pourquoi (dépôt privé : `ATELIER_GITHUB_TOKEN`, ou pas encore de release) au lieu d'afficher « http status 404 ».

## 0.1.0 (2026-10-11)

### Breaking Changes

#### Première version publiée

Éditeur multilangage à l'interface d'IntelliJ, avec Git, terminal, plugins, serveur MCP et bootstrap de mise à jour pour Windows, Linux et macOS.
