# `editor/run-action-buttons` · doing

✅ Livré le 27 septembre 2026 (fusionné dans main) : le bouton de modèle
est devenu « Bouton d'action ». Clic droit (ou appui long) sur le
bouton → « Modifier les étapes… » ouvre une liste de cartes d'étapes,
à ajouter, retirer, monter ou descendre, chacune avec ses réglages :
insérer un contenu (ici sous le bouton, dans le résultat de l'étape
précédente ou dans une page choisie), créer une entrée dans une base
avec des valeurs de départ, créer une page depuis une page modèle
(à côté du modèle ou rangée dans une page choisie, titre au choix),
modifier une propriété de l'entrée qui porte le bouton (ou du résultat
précédent), ouvrir une page ou une adresse web. Variables : `{today}`
ou `{date}`, `{now}`, `{me}` — le jour et l'heure sont ceux de
l'appareil de la personne qui clique, écrits dans sa langue ; dans une
propriété date, `{today}` donne le jour lui-même. Le serveur exécute
les étapes une par une avec les droits de la personne qui clique ;
un bouton d'une page qu'elle ne peut pas lire n'existe pas (404) ;
chaque exécution laisse une ligne dans le journal (réussie, ou arrêtée
à l'étape N). Une base ou une page supprimée (ou devenue invisible)
fait échouer son étape avec « introuvable », sans distinguer les deux
cas, et l'éditeur d'étapes l'affiche « Introuvable ». Les anciens
boutons de modèle marchent tels quels (une étape « insérer ici » avec
leur modèle), et le deviennent pour de bon au premier enregistrement.
Pas de migration de base.

Essayé au navigateur le 27 septembre 2026 : un bouton « Nouvelle
réunion » (créer une entrée « Réunion du {date} » dans Réunions, y
insérer le bloc placé sous le bouton, l'ouvrir) crée l'entrée
« Réunion du 27 septembre 2026 » avec son contenu et l'ouvre ; pointé
vers une base mise à la corbeille, il s'arrête et dit « s'est arrêté à
l'étape 1 : introuvable ».

✅ Livré le 27 septembre 2026 (décisions du propriétaire du même jour,
branche à fusionner) : nouvelle étape « Insérer une page modèle », celle
proposée par défaut pour ajouter une étape. On choisit une page modèle
(liste avec champ de recherche) et l'endroit : sous le bouton, dans la
page ou l'entrée créée par une étape d'avant, ou dans une page choisie.
Au clic, c'est le contenu du modèle tel qu'il est à cet instant qui est
inséré (son document en direct, pas une copie prise au réglage du
bouton), avec `{date}`, `{today}`, `{now}` et `{me}` remplis ; le modèle
lui-même garde ses variables. Il faut pouvoir lire le modèle et
modifier la cible ; un modèle supprimé ou illisible fait échouer
l'étape avec « introuvable », sans rien écrire. L'ancienne étape
(« Insérer le bloc copié sous le bouton ») reste proposée et marche
telle quelle pour les boutons qui l'ont. Les listes de pages de toutes
les étapes ont gagné le même champ de recherche. Corrigé : quand
aucune étape n'a abouti, le message d'échec ne dit plus « Les étapes
d'avant restent faites ». Tests serveur et interface verts ; pas
essayé au navigateur.

**Reste** : lecture du modèle pendant qu'on le tape — les secondes pas
encore enregistrées sont prises en compte par le même chemin que
« Dupliquer », mais ce cas précis n'a pas de test ; une page modèle qui
contient une base est insérée sans ses vues de base (comme l'ancienne
étape), et ne se copie pas en page entière (même refus que
« Dupliquer ») ; les listes ne proposent pas les entrées de base comme
pages.

**Règle d'exécution** — Pas de transaction entre étapes : ce qui a
tourné reste fait, la première étape en échec arrête la suite et le
message dit laquelle ; une exécution en échec n'ouvre rien. Le contenu
« ici » revient du serveur (variables remplies) et c'est l'éditeur de
la page qui l'insère, puisque ses modifications en direct sont la
seule source d'écriture de ce corps de page ; dans une autre page,
le serveur ajoute à la fin en disant de quel corps il part, pour ne
rien écraser de ce qui se tape en même temps. Le contenu copié perd
ses identifiants de nœud et ses vues ou bases intégrées (sinon la
copie partagerait la base de l'original).

**Modèle d'étapes, à réutiliser par `intelligence/automate-workflows`**
— `shared/src/models/action.rs` : `{ version: 1, steps: [...] }`,
chaque étape `{ type, id, ... }` avec une cible
`here | previous | page | url`. Types : `insertTemplate` (le corps
actuel d'une page modèle), `insertContent` (des nœuds figés dans le
bouton), `createEntry`, `duplicatePage`, `setProperty`, `open`. Chaque étape produit un résultat (le
bloc créé, ou celui sur lequel elle a agi) ; `previous` vise le
dernier résultat. Le modèle ne sait rien du clic : un déclencheur
automatique fournira son propre « here » (l'entrée qui vient d'être
créée, par exemple) et appellera le même `action_service::run`. Ajouter
un type d'étape est additif ; l'éditeur garde tel quel un type qu'il
ne connaît pas. Changer le sens d'un type existant demande
`version: 2`.

**Pourquoi** — Le bouton de modèle ne sait qu'insérer un contenu. On
veut un bouton qui enchaîne des étapes, comme l'app Raccourcis
d'Apple.

**Périmètre** — Bloc « Bouton d'action » : un libellé et une liste
d'étapes réglées par clic droit « Modifier les étapes », lancées par
un clic. Étapes : insérer un contenu type (ici ou dans une autre
page), créer une entrée dans une base avec des valeurs d'avance,
créer une page depuis une page modèle, modifier une propriété de
l'entrée qui porte le bouton, ouvrir une page ou une adresse. Une
étape peut viser le résultat de la précédente. Variables remplies au
clic : date, aujourd'hui, moi. Le bouton n'agit qu'avec les droits de
celui qui clique, chaque exécution est journalisée, une étape en
échec arrête la suite et dit laquelle. Les boutons de modèle
existants deviennent des boutons d'action à une étape. Hors
périmètre : déclencheurs automatiques (`intelligence/automate-workflows`
réutilisera ces étapes), notification, IA.

**Fini quand** — Un bouton « Nouvelle réunion » crée l'entrée dans la
base Réunions, y insère l'ordre du jour et l'ouvre, en un clic.

**Risques** — Exécution à moitié faite (pas de transaction entre
étapes), références vers une base ou une page supprimée, droits.
