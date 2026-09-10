# TICKETS — Backlog actif

Tout ce qui reste à construire. Un ticket = une unité livrable qui a
un « fini quand » vérifiable.

**Ce qui appartient ici :** le travail à faire.
**Ce qui n'appartient pas ici :** les décisions durables (→ `MEMORY.md`),
le récit de ce qui a été livré (→ `archive/tickets/`).

## Conventions

- **Épics et tickets sont nommés, jamais numérotés.** Identifiant =
  `epic/verbe-objet`, kebab-case anglais. Un numéro ne dit rien ;
  un nom se cite de mémoire.
- **Statut** : `todo` · `doing` · `blocked` (avec la raison).
  Un ticket fini quitte ce fichier pour `archive/tickets/<epic>.md`.
- **Origine** : d'où vient l'exigence, pour pouvoir y revenir.
- Un ticket marqué **à spécifier** n'est pas implémentable en l'état :
  il faut d'abord écrire ses critères d'acceptation.

## Vue d'ensemble

| Épic | Tickets | Ce que ça apporte |
| --- | --- | --- |
| `databases` | 4 | Corrections sur l’existant : imbrication, vues, calculs |
| `editor` | 5 | Fiabilité de la saisie, mise en page, découverte |
| `dashboards` | 1 | Le tableau de bord devient l'écran d'accueil |
| `access` | 7 | Appareils, chiffrement, audit, fichiers signés |
| `global-query` | 5 | Chercher et voir à travers toutes les bases |
| `calendar-server` | 3 | Devotion vu comme un serveur d'agenda et de contacts |
| `capture` | 5 | Photo, voix, mail : la saisie sans saisie |
| `intelligence` | 5 | Questions en langue naturelle et automatisations |
| `alerts` | 5 | Notifications proactives et briefing quotidien |
| `platform` | 10 | Sauvegarde, installation, reprise, langue, mobile |
| `plugins` | 7 | Extension du produit par des modules métier |

---

## Épic `databases`

Corrections sur du déjà livré. Les vues et les bases existent, mais
s'écartent de ce qu'on attend d'un outil de cette famille.

### `databases/nest-in-pages` · todo

**Pourquoi** — Une base ne peut naître qu'à la racine. Or pouvoir
poser une base à l'intérieur d'une page, au milieu du texte, est l'un
des plus gros apports de ce type d'outil : une page de projet qui
contient sa propre liste de tâches, une page de voyage qui contient
son budget. Aujourd'hui il faut créer la base à part, puis faire un
aller-retour permanent entre les deux.

**Périmètre**
- Le menu d'insertion d'une page propose « Base de données » ; la base
  est créée sur place et s'affiche là où elle a été insérée.
- Une base ainsi créée appartient à sa page : elle hérite de ses
  droits, la suit à la corbeille, et apparaît rangée sous elle dans la
  barre latérale.
- Elle reste une base à part entière, ouvrable en pleine page.
- Hors périmètre : afficher dans une page une base qui vit ailleurs
  (voir `databases/embed-linked-views`).

**Fini quand** — On crée une base depuis une page, on la remplit sans
quitter la page, et elle est rangée sous cette page partout où elle
apparaît.

**Origine** — Revue produit du 10 septembre 2026

### `databases/manage-named-views` · todo

**Pourquoi** — Le sélecteur de vues propose aujourd'hui cinq
présentations figées : tableau, colonnes, calendrier, vignettes,
chronologie. Une seule de chaque, sans nom, sans possibilité d'en
ajouter. Or l'usage réel est d'avoir *plusieurs* vues de la même base,
nommées et réglées différemment : « Cette semaine », « Par client »,
« Archivées ». La présentation n'est qu'un attribut de la vue, pas son
identité.

**Périmètre**
- Créer autant de vues qu'on veut sur une base, dans n'importe quelle
  présentation, y compris plusieurs de la même.
- Chaque vue porte un nom, et garde ses propres filtres, tris,
  regroupements et colonnes visibles.
- Renommer, dupliquer, réordonner et supprimer une vue.
- La vue ouverte est mémorisée d'une visite à l'autre.
- ⚠️ Rupture avec l'existant : le stockage actuel associe une vue à
  une présentation, une seule par base. Il faut prévoir la reprise des
  bases déjà créées, sans perdre leurs réglages.

**Fini quand** — On peut avoir deux tableaux différents sur la même
base, chacun avec son nom et ses filtres, et les retrouver au retour.

**Origine** — Revue produit du 10 septembre 2026

### `databases/embed-linked-views` · todo · à spécifier

**Pourquoi** — Afficher dans une page une base qui vit ailleurs, avec
des filtres propres à cet endroit. C'est ce qui permet à une page de
projet de montrer « mes tâches à moi » d'une base de tâches commune,
sans dupliquer quoi que ce soit.

**Périmètre**
- Insérer dans une page une vue qui pointe vers une base existante.
- Les filtres et la présentation appartiennent à l'endroit où la vue
  est posée, pas à la base d'origine.

**Fini quand** — La même base apparaît dans deux pages avec deux
filtrages différents, et modifier une entrée depuis l'une se voit dans
l'autre.

**Origine** — Revue produit du 10 septembre 2026 · dépend de
`databases/nest-in-pages` et `databases/manage-named-views`

### `databases/compute-columns` · todo

**Pourquoi** — Aucune colonne ne sait calculer. Pas de total, pas de
somme, pas de « combien d'entrées liées », pas de « jours restants ».
Le produit accepte pourtant ces colonnes dans la définition d'une
base, puis les refuse à la création : elles sont désactivées.
Concrètement, un budget ne peut pas afficher son total, et une page de
projet ne peut pas afficher le nombre de tâches qui lui restent. Une
base sans calcul reste une liste : c'est ce qui sépare un tableur
d'une vraie base.

**Périmètre**
- 🔴 Premier arbitrage, avant tout code : prendre une bibliothèque
  existante pour évaluer les expressions et fournir le catalogue de
  fonctions, plutôt que d'en réécrire une. Ne reste alors à notre
  charge que la partie propre à notre modèle : qui dépend de qui,
  quoi recalculer quand une entrée liée bouge, et le refus des
  références circulaires. Critères de choix : licence compatible
  GPL v3, évaluation côté serveur pour que les valeurs calculées
  restent filtrables et triables, et projet vivant.
- Colonnes calculées à partir des autres colonnes de l'entrée :
  arithmétique, dates, texte, conditions.
- Colonnes qui remontent une information des entrées liées : total,
  moyenne, compte, minimum, maximum.
- Totaux en pied de colonne dans la vue tableau.
- Recalcul immédiat à la saisie, et à la modification d'une entrée
  liée.
- ⚠️ À cadrer : ce qui se passe quand une colonne utilisée par un
  calcul est renommée ou supprimée, et comment on empêche un calcul de
  se référencer lui-même.

**Fini quand** — Une base de dépenses affiche son total, et une page
de projet affiche le nombre de tâches ouvertes qui lui sont liées,
sans intervention manuelle.

**Origine** — Bilan du 10 septembre 2026

---

## Épic `editor`

### `editor/restore-page-history` · todo

**Pourquoi** — Rien ne garde l'état antérieur d'une page. Une
suppression de paragraphe, un collage malheureux, une modification
faite par une autre personne du foyer : c'est perdu dès que la
fenêtre est fermée. Annuler ne survit pas à la session. La corbeille
récupère une page entière supprimée, pas une phrase effacée dans une
page vivante. La sérénité mentale promise suppose de pouvoir revenir
en arrière.

**Périmètre**
- Une page garde ses états successifs, regroupés par plage de temps
  plutôt qu'à chaque frappe.
- Consulter un état antérieur, voir ce qui a changé, et le restaurer.
- Qui a modifié quoi, et quand, sur les pages partagées.
- Même chose pour une entrée de base.
- ⚠️ Revers à assumer : conserver l'historique fait grossir la base.
  Prévoir une durée de conservation réglable.

**Fini quand** — On retrouve une page telle qu'elle était hier, et on
la restaure, sans avoir rien exporté à l'avance.

**Origine** — Bilan du 10 septembre 2026

### `editor/never-lose-a-pending-edit` · todo

🔴 **Perte de données silencieuse, reproductible aujourd'hui.**

**Pourquoi** — Ce qu'on écrit n'est envoyé qu'une demi-seconde après
la dernière frappe. Si on change de page, ferme l'onglet ou éteint la
machine pendant cette demi-seconde, la modification est simplement
perdue : rien ne la met de côté, rien n'avertit. Le même trou existe
sur le titre d'une page — renommer puis cliquer aussitôt ailleurs
dans la barre latérale perd le nouveau nom. Et rien n'indique jamais
si le travail est enregistré ou non : l'utilisateur ne peut pas
savoir s'il peut fermer sa fenêtre.

**Périmètre**
- Toute modification en attente est envoyée avant de quitter la page,
  de fermer la fenêtre ou de basculer sur une autre page.
- Un indicateur discret dit l'état : en cours d'enregistrement,
  enregistré, ou échec.
- Une modification qui n'a pas pu partir est conservée localement et
  renvoyée au retour du réseau, au lieu de disparaître.
- Même traitement pour le contenu, le titre et les entrées de base.

**Fini quand** — On tape une phrase, on ferme l'onglet dans la
seconde, on rouvre : la phrase est là.

**Origine** — Revue de l'éditeur du 10 septembre 2026

### `editor/anchor-live-editing-server-side` · todo

**Pourquoi** — L'édition en direct passe par un relais qui ne garde
rien : l'état partagé d'une page ne vit que dans la mémoire du
serveur. Un redémarrage du serveur, et cet état disparaît. Deux
appareils qui se reconnectent séparément après une coupure écrivent
chacun leur version complète de la page : le dernier qui parle
écrase l'autre, sans conflit signalé ni trace de ce qui a été perdu.
La fiabilité passe avant l'automatisme : une édition à deux ne doit
pas pouvoir effacer du texte en silence.

**Périmètre**
- L'état partagé d'une page survit au redémarrage du serveur.
- Deux appareils qui se reconnectent voient leurs modifications
  fusionner, pas s'écraser.
- Une seule source d'écriture pour le contenu d'une page, plutôt que
  deux chemins concurrents.
- ⚠️ Recoupe `platform/resolve-conflicts` : à traiter ensemble.

**Fini quand** — On coupe le serveur en pleine frappe sur deux
appareils, on le relance, et les deux textes sont là, fusionnés.

**Origine** — Revue de l'éditeur du 10 septembre 2026

### `editor/align-the-page-body-with-its-title` · todo

**Pourquoi** — Le texte de la page ne commence pas au même endroit
que son titre : il est décalé d'une bonne soixantaine de pixels vers
la droite, et sa colonne est plus étroite. L'espace est réservé à la
poignée de déplacement, qui devrait vivre dans la marge, en dehors
du texte. Résultat, la page paraît bancale dès l'ouverture, et sur un
écran étroit la colonne utile se réduit encore. MESURÉ : titre et
corps de texte n'ont pas le même bord gauche.

**Périmètre**
- Titre et texte partagent le même bord gauche et la même largeur.
- La poignée de déplacement et le bouton d'ajout vivent dans la
  marge, sans rogner le texte.
- Choix de la largeur de page, normale ou pleine largeur.

**Fini quand** — Titre, paragraphes, images et tableaux sont alignés
sur un seul bord gauche, à toutes les largeurs de fenêtre.

**Origine** — Revue de l'éditeur du 10 septembre 2026

### `editor/surface-the-insert-menu` · todo

**Pourquoi** — Une page vide invite à « écrire quelque chose », sans
jamais dire que la barre oblique ouvre le menu d'insertion. C'est la
porte d'entrée vers tous les types de blocs, et rien ne l'annonce :
il faut le savoir. Deux types de blocs déjà construits — les blocs
synchronisés et les boutons de modèle — n'apparaissent d'ailleurs pas
dans ce menu : ils sont inaccessibles, donc morts.

**Périmètre**
- Une page vide indique comment ouvrir le menu d'insertion.
- Un bouton d'ajout visible dans la marge, en plus du raccourci.
- Tous les types de blocs construits sont proposés dans le menu, ou
  retirés du produit s'ils ne servent pas.
- Le menu se cherche en français comme en anglais.

**Fini quand** — Quelqu'un qui n'a jamais vu l'outil insère un titre
et une image sans qu'on lui explique rien.

**Origine** — Revue de l'éditeur du 10 septembre 2026

---

## Épic `dashboards`

### `dashboards/set-home-screen` · todo

**Pourquoi** — L'application s'ouvre aujourd'hui sur une page vide.
La promesse du produit est de commencer par une vue d'ensemble.

**Périmètre** — Le tableau de bord devient l'écran d'ouverture.
Une icône maison en haut de la barre latérale y ramène de partout.
Sur mobile, il devient le premier onglet de la navigation basse.

**Fini quand** — L'application s'ouvre sur le tableau de bord, et
depuis n'importe quel écran on y revient en un seul geste.

**Origine** — `epics.md` Story 3.7

---

## Épic `access`

Prolonge le travail déjà livré sur l'authentification, les permissions
et le partage par lien.

### `access/register-devices` · todo

**Pourquoi** — Un écran mural dans la cuisine ne doit pas donner accès
aux mêmes données que le portable de son propriétaire.

**Périmètre** — Enregistrer un appareil, soit de confiance (appairage
par QR code), soit restreint (formulaire qui liste les bases, tableaux
de bord et actions autorisés). Liste des appareils avec nom, type et
dernière activité. La révocation coupe l'accès immédiatement.

**Fini quand** — Un appareil restreint voit ce qui lui est permis,
reçoit un « introuvable » sur le reste, et perd tout accès à la
seconde où on le révoque.

**Origine** — `epics.md` Story 4.5

### `access/enforce-device-scope` · todo

**Pourquoi** — Déclarer une liste d'autorisations ne sert à rien si le
serveur ne la fait pas respecter.

**Périmètre** — Le contrôle d'accès combine trois filtres : ce que
l'utilisateur a le droit de voir, ce que l'appareil a le droit de
voir, et le niveau de chiffrement de la donnée. Une action interdite
sur un appareil en lecture seule est refusée explicitement ; les
écrans d'administration sont invisibles.

**Fini quand** — Depuis un appareil restreint, aucun chemin — page,
recherche, lien direct, requête — ne laisse fuir une donnée hors
périmètre.

**Origine** — `epics.md` Story 4.6 · dépend de `access/register-devices`

### `access/enforce-encryption-tiers` · todo

**Pourquoi** — La colonne qui porte le niveau de chiffrement existe en
base mais n'est lue par personne. Le modèle à quatre niveaux annoncé
n'existe pas encore.

**Périmètre** — Choisir un niveau à la création d'une base, hérité par
son contenu. Niveau normal : rien de particulier. Niveau audité :
cadenas visible et trace de chaque accès. Niveau zéro-connaissance :
seules les métadonnées sont lisibles côté serveur, le contenu est
déchiffré sur l'appareil après validation biométrique, et jamais servi
à un appareil restreint.

**Fini quand** — Une base en zéro-connaissance ne rend que du contenu
illisible côté serveur, et redevient lisible sur un appareil de
confiance après authentification biométrique.

**Origine** — `epics.md` Story 4.7 · `MEMORY.md` (report « niveaux de chiffrement »)

### `access/build-audit-log` · todo

**Pourquoi** — Aujourd'hui les événements sensibles partent dans les
journaux techniques. Rien n'est consultable ni opposable.

**Périmètre** — Un journal d'audit consultable comme une base à part
entière : accès aux données auditées, changements de permission,
événements d'appareil, ouvertures de lien invité. Immuable — ni
modification ni suppression, même par un administrateur. Filtrable,
visible des seuls administrateurs.

**Fini quand** — Une action auditée apparaît dans le journal, les
filtres fonctionnent, et toute tentative de suppression échoue.

**Origine** — `epics.md` Story 4.8 · `MEMORY.md` (report « journal d'audit »)

### `access/sign-file-urls` · todo

**Pourquoi** — Une adresse de fichier devinable est un fichier public.

**Périmètre** — Chaque fichier n'est servi que par une adresse signée,
valable quinze minutes, délivrée après vérification des droits.
Adresse expirée ou modifiée : refusée. Les images et téléchargements
de l'interface passent par ce mécanisme.

**Fini quand** — Une adresse copiée puis réutilisée après expiration ne
donne plus rien.

**Origine** — `epics.md` Story 4.9

### `access/hide-inaccessible-objects` · todo

**Pourquoi** — Répondre « interdit » révèle qu'une chose existe. La
règle du projet est déjà de répondre « introuvable », mais elle n'est
appliquée que sur une partie des chemins.

**Périmètre** — Passer en revue tous les endroits qui peuvent fuiter
une existence : recherche, autocomplétion, relations affichées,
compteurs, contenu des widgets. Un objet inaccessible est absent, pas
grisé.

**Fini quand** — Un utilisateur qui cherche, complète ou compte ne
perçoit jamais l'existence de ce qu'il n'a pas le droit de voir.

**Origine** — `epics.md` Story 4.10 · `MEMORY.md` (invariant « 404 on deny »)

### `access/enforce-write-authorization` · todo

**Pourquoi** — 🔴 Trou de sécurité connu et assumé pour l'instant :
l'extraction d'identité est volontairement permissive (une requête
sans jeton passe), et la plupart des écritures ne vérifient donc
personne. C'était la stratégie de migration ; elle a assez duré.

**Périmètre** — Rendre la vérification obligatoire sur toutes les
routes d'écriture et de lecture de blocs, puis inverser le défaut et
supprimer la plomberie optionnelle. Chantier surtout mécanique côté
tests : chaque objet de test a besoin d'un propriétaire.

**Fini quand** — Une requête sans identité valide ne peut plus rien
lire ni écrire, et le code n'a plus de chemin « facultatif ».

**Origine** — `MEMORY.md` (« Middleware is loose by default ») · dette de la story 4.3

---

## Épic `global-query`

Chercher à travers toutes les bases, et en tirer des vues unifiées.
C'est ici que se trouve la fonctionnalité la plus attendue du produit :
l'agenda global.

### `global-query/maintain-semantic-index` · todo

**Pourquoi** — Interroger toutes les bases en parcourant les blocs ne
passera pas l'échelle. Il faut un index tenu à jour en continu.

**Périmètre** — Un index dérivé, mis à jour dans la même transaction
que l'écriture du bloc, alimenté par les étiquettes sémantiques du
schéma, et nettoyé à la suppression.

**Fini quand** — Une interrogation sur cent mille entrées répond en
moins d'une demi-seconde, et l'index ne diverge jamais du contenu.

**Origine** — `epics.md` Story 5.1

### `global-query/rebuild-index` · todo

**Pourquoi** — Un index dérivé finit toujours par diverger un jour.

**Périmètre** — Une reconstruction complète déclenchée par un
administrateur, avec avancement visible, et un service qui reste
utilisable pendant l'opération.

**Fini quand** — Une reconstruction produit exactement le même index,
et les recherches restent correctes pendant qu'elle tourne.

**Origine** — `epics.md` Story 5.2 · dépend de `global-query/maintain-semantic-index`

### `global-query/query-across-databases` · todo

**Pourquoi** — Retrouver une échéance sans savoir dans quelle base elle
a été rangée.

**Périmètre** — Une interrogation par étiquette sémantique qui balaie
toutes les bases accessibles, filtrée par les droits, avec les
opérateurs de comparaison usuels sur les dates, les nombres et le
texte.

**Fini quand** — Une même question posée sur trois bases différentes
rend un résultat unique et cohérent, amputé de ce que l'utilisateur
n'a pas le droit de voir.

**Origine** — `epics.md` Story 5.3

### `global-query/build-global-calendar` · todo

**Pourquoi** — La vue qui justifie tout le reste : une seule page où
apparaissent toutes les dates de la vie, quelle que soit leur origine.

**Périmètre** — Agrège les échéances et les événements de toutes les
bases accessibles, une couleur par source, clic sur une entrée pour
rejoindre sa page d'origine, clic sur une date vide pour choisir où
créer. Mise à jour en direct.

**Fini quand** — Deux bases contenant des dates apparaissent ensemble
dans l'agenda global, et l'ajout d'une entrée s'y affiche sans
recharger.

**Origine** — `epics.md` Story 5.4

### `global-query/save-global-views` · todo

**Pourquoi** — Une interrogation utile mérite d'être retrouvée sans la
reformuler.

**Périmètre** — Enregistrer une interrogation transversale comme une
vue, qui apparaît dans la barre latérale. Choix entre un calcul à
chaque ouverture ou un résultat maintenu en continu.

**Fini quand** — Une vue enregistrée rouverte plus tard rend le même
résultat, et se met à jour quand une entrée concernée change.

**Origine** — `epics.md` Story 5.5

---

## Épic `calendar-server`

### `calendar-server/serve-caldav` · todo

**Pourquoi** — Voir son agenda Devotion dans l'application calendrier
native du téléphone, sans passer par le navigateur.

**Périmètre** — Un service d'agenda standard, avec des identifiants
dédiés par application ; toute base porteuse de dates y est exposée.
Fuseaux horaires gérés correctement.

**Fini quand** — L'agenda du système d'exploitation s'y connecte et
affiche les entrées, sans configuration exotique.

**Origine** — `epics.md` Story 6.1

### `calendar-server/serve-carddav` · todo

**Pourquoi** — Même logique pour le carnet d'adresses.

**Périmètre** — Les bases de personnes exposées comme des contacts
standard.

**Fini quand** — Le carnet d'adresses du système synchronise les
contacts.

**Origine** — `epics.md` Story 6.2

### `calendar-server/ingest-external-calendars` · todo

**Pourquoi** — Un agenda global amputé des agendas extérieurs n'est pas
global.

**Périmètre** — Abonnement en lecture seule à des agendas externes,
relevés périodiquement, dont les événements deviennent des entrées
identifiées comme extérieures. Événements récurrents gérés.

**Fini quand** — Un agenda externe ajouté apparaît dans l'agenda
global, marqué comme non modifiable.

**Origine** — `epics.md` Story 6.3

---

## Épic `capture`

La promesse « tu vis ta vie, l'outil suit ». Tout cet épic est **à
spécifier avant implémentation** : les critères d'acceptation
existants tiennent en une phrase.

### `capture/photograph-documents` · todo · à spécifier

**Pourquoi** — Saisir une facture à la main est exactement ce que le
produit promet de supprimer.

**Périmètre**
- Photo ou fichier, lecture automatique du texte, catégorisation, et
  écran de validation pré-rempli.
- Moins d'une minute entre la photo et l'entrée confirmée.
- Le document d'origine est conservé tel quel, sans modification
  possible.

**Fini quand** — Une facture photographiée devient une entrée correcte
en une confirmation.

**Origine** — `epics.md` Story 7.1

### `capture/dictate-entries` · todo · à spécifier

**Pourquoi** — Les mains occupées, la voiture, la cuisine.

**Périmètre**
- Dictée transcrite puis structurée en entrée pré-remplie.
- Retour visuel pendant l'enregistrement.

**Fini quand** — Une phrase dictée devient une entrée à confirmer.

**Origine** — `epics.md` Story 7.2

### `capture/score-confidence` · todo · à spécifier

**Pourquoi** — Valeur cardinale du projet : l'outil range tout seul
quand il est sûr, et demande quand il ne l'est pas. Jamais l'inverse.

**Périmètre**
- Seuil de confiance : au-dessus, création automatique ; en dessous,
  notification proposant de confirmer, recatégoriser ou ignorer.
- Les corrections nourrissent les décisions suivantes.

**Fini quand** — Un document ambigu déclenche une question, et une
correction rend le cas suivant plus sûr.

**Origine** — `epics.md` Story 7.3

### `capture/deduplicate-events` · todo · à spécifier

**Pourquoi** — La même facture arrive par photo, par mail et par
synchronisation bancaire. Elle doit rester un seul événement.

**Périmètre**
- Règles déterministes de rapprochement (émetteur, montant, plage de
  dates).
- Fusion automatique quand c'est net, confirmation demandée sinon.
- Une source fait autorité par propriété ; les entités liées deviennent
  des relations, pas des doublons.

**Fini quand** — Le même document capté deux fois donne un seul
événement portant ses deux sources.

**Origine** — `epics.md` Story 7.4

### `capture/import-from-email` · todo · à spécifier

**Pourquoi** — Le canal d'entrée le plus naturel pour tout ce qui
arrive déjà par écrit.

**Périmètre**
- Adresse de transfert : le message et ses pièces jointes entrent dans
  la chaîne de traitement.
- Import en masse avec avancement, où un fichier en échec n'arrête pas
  les autres.

**Fini quand** — Trois fichiers importés dont un corrompu produisent
deux entrées et une erreur lisible.

**Origine** — `epics.md` Story 7.5

---

## Épic `intelligence`

**À spécifier avant implémentation.** Dépend de l'index sémantique
(`global-query/maintain-semantic-index`).

### `intelligence/answer-questions-locally` · todo · à spécifier

**Pourquoi** — Poser une question à ses propres données sans les
envoyer nulle part.

**Périmètre**
- Modèle exécuté localement, réponses sourcées et cliquables.
- Hérite strictement des droits de la personne qui pose la question,
  et ne voit jamais le contenu chiffré de bout en bout.
- Réponse affichée au fil de l'eau : le premier mot doit arriver vite,
  même si la réponse complète prend plusieurs secondes.

**Fini quand** — Une question sur des factures en retard rend une
réponse avec des liens qui mènent aux bonnes pages.

**Origine** — `epics.md` Story 8.1

### `intelligence/correlate-across-databases` · todo · à spécifier

**Pourquoi** — La valeur n'est pas dans une base, elle est entre les
bases.

**Périmètre**
- Réponses qui croisent plusieurs domaines de vie, toujours filtrées
  par les droits.

**Fini quand** — Une question de recoupement cite les trois bases
concernées.

**Origine** — `epics.md` Story 8.2

### `intelligence/automate-workflows` · todo · à spécifier

**Pourquoi** — Ne plus jamais rater une échéance parce qu'on a oublié
d'aller la regarder.

**Périmètre**
- Automatisations déclaratives : déclencheur, condition, action.
- Créées par l'utilisateur, donc de confiance ; toute exécution est
  tracée.

**Fini quand** — Une automatisation « échéance dépassée → notification »
se déclenche seule.

**Origine** — `epics.md` Story 8.3

### `intelligence/validate-by-risk` · todo · à spécifier

**Pourquoi** — Une automatisation qui envoie un mail et une qui vire de
l'argent ne méritent pas la même confiance.

**Périmètre**
- Classement par risque, avec une validation dont la durée dépend du
  niveau : permanente, à renouveler, ou demandée à chaque exécution.
- Exécution à blanc, et révocation possible à tout moment.

**Fini quand** — Une automatisation critique redemande l'accord à
chaque exécution, et la révocation l'arrête net.

**Origine** — `epics.md` Story 8.4

### `intelligence/propose-workflows` · todo · à spécifier

**Pourquoi** — L'outil peut remarquer une routine avant son
utilisateur.

**Périmètre**
- Automatisations suggérées, inactives tant qu'elles ne sont pas
  acceptées.
- Ouverture ponctuelle et explicite d'une donnée protégée à un modèle
  distant, avec avertissement et trace.

**Fini quand** — Une suggestion acceptée devient active, et une
ouverture ponctuelle laisse une trace consultable.

**Origine** — `epics.md` Story 8.5

---

## Épic `alerts`

**À spécifier avant implémentation.**

### `alerts/send-push-notifications` · todo · à spécifier

**Pourquoi** — Une alerte qui n'arrive pas sur le téléphone n'existe
pas.

**Périmètre**
- Notifications natives vers les appareils de confiance, avec lien
  direct vers l'élément concerné.
- Filtrées par les droits de l'appareil destinataire.

**Fini quand** — Une échéance dépassée fait apparaître une notification
qui ouvre la bonne page.

**Origine** — `epics.md` Story 9.1

### `alerts/configure-preferences` · todo · à spécifier

**Pourquoi** — Une notification de trop et tout est désactivé pour
toujours.

**Périmètre**
- Réglage par base : immédiat, résumé quotidien, hebdomadaire, ou rien.
- Heures de silence, propres à chaque personne.

**Fini quand** — Une base réglée en résumé ne déclenche plus rien
d'immédiat, et son contenu apparaît bien dans le résumé.

**Origine** — `epics.md` Story 9.2

### `alerts/deliver-multi-channel` · todo · à spécifier

**Pourquoi** — Chacun a son canal.

**Périmètre**
- Notification, courriel, messagerie instantanée, et widget sur le
  tableau de bord.

**Fini quand** — Le même événement arrive sur les canaux choisis, et
seulement ceux-là.

**Origine** — `epics.md` Story 9.3

### `alerts/generate-daily-briefing` · todo · à spécifier

**Pourquoi** — Une seule lecture le matin qui remplace le tour de tous
les outils.

**Périmètre**
- Résumé automatique : agenda du jour, en attente, en retard.
- Distribué sur les canaux choisis et affiché sur le tableau de bord.

**Fini quand** — Le résumé du matin arrive et reflète bien la journée.

**Origine** — `epics.md` Story 9.4

### `alerts/ship-life-templates` · todo · à spécifier

**Pourquoi** — Une base vide ne donne pas envie. Des modèles prêts
raccourcissent le premier pas.

**Périmètre**
- Modèles prêts à l'emploi : carnet de relations, journal personnel
  (protégé par défaut), inventaire lié aux factures.

**Fini quand** — Une base créée depuis un modèle est immédiatement
utilisable, sans réglage.

**Origine** — `epics.md` Story 9.5

---

## Épic `platform`

### `platform/back-up-and-restore` · todo

🔴 **Le manque le plus grave du produit aujourd'hui.**

**Pourquoi** — Il n'existe aucune sauvegarde, et aucun moyen de
restaurer. Ce n'est pas une hypothèse : le 10 septembre 2026, un
disque plein a corrompu la base et tout le contenu a été perdu, sans
recours. Le produit promet la souveraineté des données et de ne rien
oublier ; héberger soi-même, sans sauvegarde, c'est prendre le risque
de tout perdre sans même le filet d'un service en ligne. Tant que ce
ticket n'est pas fait, on ne peut demander à personne d'y mettre ses
vraies données.

**Périmètre**
- Sauvegarde automatique et régulière, sans intervention, fichiers
  joints compris.
- Restauration vérifiée : une procédure testée qui remonte une
  sauvegarde sur une installation vierge.
- Sauvegardes chiffrées, et déposables ailleurs que sur la machine
  qui héberge — une sauvegarde sur le disque qui meurt ne sert à rien.
- Rotation et durée de conservation réglables.
- L'utilisateur voit quand la dernière sauvegarde a réussi, et est
  averti quand elles s'arrêtent.
- Vérification de l'espace disque avant écriture, et refus propre
  plutôt que corruption quand il manque de la place.

**Fini quand** — On efface volontairement l'installation, on restaure
la dernière sauvegarde, et on retrouve tout : pages, bases, fichiers,
droits.

**Origine** — Bilan du 10 septembre 2026, après perte réelle de données

### `platform/deploy-self-hosted` · todo

**Pourquoi** — Le produit s'installe aujourd'hui comme un projet de
développement, pas comme un logiciel qu'on héberge chez soi. Pas de
connexion sécurisée, pas de mise en route guidée, aucun mot de passe
imposé au premier démarrage, et le serveur ne sait pas dire s'il est
en bonne santé. « Si c'est compliqué, ça meurt » : c'est le premier
mur devant quiconque voudrait s'en servir, soi-même compris sur une
nouvelle machine.

**Périmètre**
- Une installation en une commande, avec connexion chiffrée et
  certificat automatique.
- Mise en route guidée au premier démarrage : création du compte
  administrateur, mot de passe imposé, aucun accès par défaut.
- Le serveur répond à une vérification de santé, et redémarre seul
  s'il tombe.
- Mise à jour vers une nouvelle version sans perte de données, avec
  retour arrière possible.
- Documentation d'installation destinée à quelqu'un qui n'a pas écrit
  le code.
- ⚠️ Aujourd'hui les identifiants de la base ont une valeur par défaut
  faible et le port de la base est exposé : à fermer.

**Fini quand** — Une machine neuve, une commande, et un produit
accessible en HTTPS avec un compte protégé.

**Origine** — Bilan du 10 septembre 2026

### `platform/import-existing-data` · todo

**Pourquoi** — Rien ne permet de faire entrer des données. Il y a un
ticket pour exporter, aucun pour importer. Personne ne recommence sa
vie de zéro dans un nouvel outil : sans reprise de l'existant, le
produit reste un deuxième endroit à tenir à jour en plus de l'ancien,
et c'est exactement la fragmentation qu'il prétend supprimer.

**Périmètre**
- Reprise d'un export Notion : pages, hiérarchie, bases, colonnes et
  types, fichiers joints.
- Reprise de fichiers tabulaires simples vers une base, avec choix des
  colonnes et de leur type.
- Aperçu avant validation, et rapport de ce qui n'a pas pu être
  repris.
- Import rejouable sans créer de doublons.

**Fini quand** — Un espace Notion existant se retrouve dans Devotion,
navigable, avec ses bases exploitables.

**Origine** — Bilan du 10 septembre 2026


### `platform/translate-the-interface` · todo

**Pourquoi** — Toute l'interface est en anglais, alors que l'outil est
fait pour un usage personnel et familial francophone. Menus, corbeille,
noms de blocs, messages d'erreur : tout est à traduire mentalement, y
compris par les personnes du foyer avec qui les pages sont partagées.
« Si c'est compliqué, ça meurt » — la langue est la première marche.
MESURÉ : aucun dispositif de traduction dans le produit, les textes
sont écrits en dur.

**Périmètre**
- Interface en français, avec l'anglais conservé en second.
- Textes sortis du code, traduisibles sans y toucher.
- Dates, heures, nombres et monnaies au format local.
- La recherche dans les menus fonctionne dans la langue affichée.

**Fini quand** — Le produit s'utilise de bout en bout en français,
sans un mot d'anglais résiduel dans les écrans courants.

**Origine** — Revue de l'éditeur du 10 septembre 2026

### `platform/work-offline` · todo · à spécifier

**Pourquoi** — Le train, l'avion, la cave. Une application qui exige le
réseau n'est pas un outil de vie.

**Périmètre**
- Bandeau hors-ligne, consultation de ce qui est déjà chargé,
  modifications mises en file et envoyées au retour du réseau.
- Compteur de modifications en attente.
- Persistance locale du document collaboratif pour retrouver son
  travail après un redémarrage sans réseau.

**Fini quand** — Trois modifications faites hors-ligne se retrouvent
intactes après reconnexion.

**Origine** — `epics.md` Story 10.1

### `platform/resolve-conflicts` · todo · à spécifier

**Pourquoi** — Deux appareils modifient la même chose. Perdre l'un des
deux est inacceptable.

**Périmètre**
- Fusion automatique du texte au caractère près ; règles explicites
  pour les listes et les propriétés.
- Ce qui ne peut pas fusionner devient une version conservée, avec
  notification.

**Fini quand** — Des modifications concurrentes fusionnent sans perte,
et les cas non fusionnables sont signalés.

**Origine** — `epics.md` Story 10.2

### `platform/replicate-selectively` · todo · à spécifier

**Pourquoi** — Tout répliquer sur le téléphone est inutile et
dangereux.

**Périmètre**
- Trois politiques par base : toujours disponible hors-ligne, mise en
  cache à la visite, jamais stockée localement.
- Cache local chiffré.

**Fini quand** — Une base marquée « jamais stockée » est indisponible
hors-ligne, et une base « toujours disponible » l'est.

**Origine** — `epics.md` Story 10.3

### `platform/integrate-with-os` · todo · à spécifier

**Pourquoi** — Un outil quotidien doit être là au démarrage, pas à
chercher.

**Périmètre**
- Lancement automatique, icône dans la barre système avec les gestes
  courants, liens profonds qui ouvrent directement le bon écran.

**Fini quand** — L'application démarre avec la machine et un lien
profond ouvre la bonne page.

**Origine** — `epics.md` Story 10.4

### `platform/adapt-mobile-layout` · todo

**Pourquoi** — La moitié des usages de capture sont mobiles, et
l'interface est aujourd'hui pensée pour un grand écran.

**Périmètre** — Navigation basse, bouton de capture flottant,
présentation en cartes plutôt qu'en tableaux, barre d'outils d'édition
en bas, appui long pour déplacer, panneaux qui remontent du bas,
cibles tactiles confortables.

**Fini quand** — Sur un écran de téléphone, aucune action courante ne
demande de viser ni de zoomer.

**Origine** — `epics.md` Story 10.5 · `MEMORY.md` (report « pagination » et
barre latérale paresseuse à traiter en même temps)

### `platform/export-data` · todo

**Pourquoi** — Souveraineté : si on ne peut pas partir avec ses
données, on ne les possède pas.

**Périmètre** — Export dans les formats standard du domaine, réservé au
propriétaire, tracé dans le journal d'audit, avec un avertissement
explicite quand l'export déchiffre du contenu protégé.

**Fini quand** — Un export produit un fichier que d'autres outils lisent
sans conversion.

**Origine** — `epics.md` Story 10.6

---

## Épic `plugins`

Extension du produit par des modules métier (finances, administratif,
maison, santé…). **Épic entièrement à spécifier** : il n'existe
aujourd'hui qu'une liste d'intentions. À reconsidérer une fois les
épics précédents avancés — c'est un choix d'architecture lourd et
irréversible.

### `plugins/declare-capabilities` · todo · à spécifier

**Pourquoi** — Un module doit annoncer ce qu'il apporte et ce qu'il
exige, avant d'être installé.

**Périmètre** — Manifeste déclaratif : ce qu'il fournit, ce qu'il
consomme, les permissions demandées.

**Origine** — `epics.md` Épic 11 (FR70)

### `plugins/validate-permissions` · todo · à spécifier

**Pourquoi** — Personne n'active un module sans savoir ce qu'il va
lire.

**Périmètre** — Écran de validation des permissions avant activation.

**Origine** — `epics.md` Épic 11 (FR71)

### `plugins/sandbox-execution` · todo · à spécifier

**Pourquoi** — Un module qui plante ne doit pas emporter
l'application.

**Périmètre** — Exécution isolée, plantage contenu.

**Origine** — `epics.md` Épic 11 (FR72)

### `plugins/build-event-bus` · todo · à spécifier

**Pourquoi** — Des modules qui s'appellent directement finissent en
plat de nouilles.

**Périmètre** — Communication par événements et par bases partagées
uniquement ; aucun appel direct entre modules.

**Origine** — `epics.md` Épic 11 (FR73)

### `plugins/register-block-types` · todo · à spécifier

**Pourquoi** — Un module métier a besoin de ses propres briques de
contenu.

**Périmètre** — Des blocs apportés par un module apparaissent au même
niveau que les blocs natifs.

**Origine** — `epics.md` Épic 11 (FR5)

### `plugins/register-widget-types` · todo · à spécifier

**Pourquoi** — Même besoin côté tableau de bord.

**Périmètre** — Des widgets apportés par un module s'ajoutent au
choix existant.

**Origine** — `epics.md` Épic 11 (FR48)

### `plugins/detect-conflicts` · todo · à spécifier

**Pourquoi** — Deux modules qui revendiquent la même chose, ou un
module dont la dépendance manque, doivent être détectés à
l'installation, pas à l'usage.

**Périmètre** — Détection et signalement des conflits et des
dépendances cassées. Un module peut ajouter des étiquettes ; ajouter un
type de donnée reste une évolution du cœur.

**Origine** — `epics.md` Épic 11 (FR74, FR75)

---

## Dette et chantiers transverses

Non triés à ce jour : environ trois cents éléments reportés répartis
dans `docs/deferred-work.md` et
`archive/bmad/implementation-artifacts/deferred-work.md`. Le tri est un
chantier à part entière et n'a pas encore été fait.

Les reports **assumés** (limitation de débit, pagination, journal
d'audit, niveaux de chiffrement, internationalisation, audit
d'accessibilité) sont documentés dans `MEMORY.md` avec leur raison —
ce ne sont pas des oublis.
