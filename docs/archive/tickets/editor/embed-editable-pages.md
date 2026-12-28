# `editor/embed-editable-pages` · doing

**Pourquoi** — Le « bloc synchronisé » n'affiche qu'un aperçu en
lecture d'une autre page, et son nom trompe. On veut poser une page
dans une autre, la lire et la modifier sur place.

**Périmètre** — Bloc « Page intégrée » (menu « / ») : choisir une
page, l'afficher en entier et la modifier sur place, en direct avec la
page d'origine (même document partagé). Droits : modification si on
peut modifier l'origine, lecture sinon, rien du tout sans accès.
Boucles (A dans B dans A) coupées au deuxième niveau par un lien
« Ouvrir ». Hauteur limitée avec défilement, repliable, bouton
« Ouvrir ». Menu du bloc par clic droit / appui long. Les anciens
blocs synchronisés deviennent des pages intégrées.

**Fini quand** — Modifier la page intégrée se voit aussitôt dans la
page d'origine ouverte dans un autre onglet, et inversement.

**Risques** — Deux éditeurs imbriqués (focus, annuler, raccourcis,
menu « / »), boucles, charge de plusieurs documents en direct.

✅ Livré le 27 septembre 2026 (fusionné dans main) : « / Page
intégrée » et son sélecteur de pages (sans la page elle-même) ; le
corps de la page choisie affiché dans un cadre à hauteur limitée qui
défile, modifiable sur place par qui peut modifier cette page (même
document partagé que la page elle-même), en lecture seule sinon (mention
« Lecture seule », rafraîchi quand elle change), rien du tout sans
accès ; barre de titre avec repli, titre et bouton « Ouvrir » ; menu du
bloc par clic droit, appui long, Maj+F10 : Ouvrir, Replier/Déplier,
Changer de page, Retirer (les deux derniers absents d'une page en
lecture seule). Une page déjà affichée autour du bloc, ou une page
intégrée dans une page intégrée, montre une phrase et « Ouvrir » au
lieu du contenu : un seul niveau rendu en direct (hypothèse retenue
pour « coupées au deuxième niveau »). Dans la page intégrée : pas de
glisser-déposer de blocs, pas de vol du curseur à l'ouverture,
annulation propre à chaque page, « / » qui crée sous-page, base et vue
liée dans la page intégrée et non dans la page ouverte. Les anciens
blocs synchronisés s'affichent tels quels en pages intégrées (aucune
réécriture des documents). Rien à changer côté serveur : les droits
existants suffisent (écrire dans le direct demande de pouvoir modifier
la page visée). Tests interface verts.

Vérifié au navigateur le 27 septembre 2026, à largeur de téléphone :
page A intégrant B, frappe dans le cadre, puis B ouverte dans un second
onglet ; ce qui se tape d'un côté apparaît aussitôt de l'autre, dans
les deux sens. B intégrant A à son tour : chaque page montre la phrase
de boucle et « Ouvrir » au lieu de se répéter.

**Décisions** — Un seul niveau de page intégrée rendu en direct suffit
(décision du propriétaire, 27 septembre 2026) : une page intégrée dans
une page intégrée reste une phrase et un bouton « Ouvrir ». Point clos.

**Reste** — Largeur d'ordinateur non revue au navigateur. Une page
intégrée repliée ne se connecte pas ; dépliées, plusieurs pages
intégrées ouvrent chacune leur connexion (pas de chargement différé à
l'affichage).
