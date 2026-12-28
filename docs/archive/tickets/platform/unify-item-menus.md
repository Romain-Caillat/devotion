# `platform/unify-item-menus` · doing

**Pourquoi** — Les actions d'un élément s'ouvrent de cinq façons
différentes selon l'écran : bouton « … », clic droit, survol seul,
appui long maison, ou rien du tout. Sur téléphone, beaucoup sont
inaccessibles. Plusieurs bandeaux débordent (barre de défilement
visible, onglets coupés).

**Périmètre** — Une seule règle : clic droit sur ordinateur, appui long
sur téléphone, Maj+F10 ou touche Menu au clavier. Un menu d'entrée
partagé (Ouvrir, Dupliquer, Supprimer) sur les lignes, cartes,
événements, barres de frise, agenda. Menus sur les en-têtes de
colonne, favoris et récents, corbeille, widgets, commentaires, blocs
de l'éditeur, listes des réglages. Actions de survol visibles sur
écran tactile. Débordements : trait d'onglet dans le modèle commun,
barre d'outils de base mise en commun, bandeaux mobiles, fil d'Ariane,
en-têtes. Le « … » du haut de page reste (le titre est du texte
modifiable).

**Étapes** — Brique commune du menu et correction des onglets · quatre
familles en parallèle (menu d'entrée ; en-têtes, listes et widgets ;
éditeur ; débordements et survol) · intégration, tests, vérification
navigateur ordinateur et téléphone.

**Fini quand** — Aucun menu d'élément ne dépend d'un « … » ni du
survol, chaque menu s'ouvre au clic droit, à l'appui long et au
clavier, et aucun bandeau n'affiche de barre de défilement parasite.

**Risques** — Conflit entre appui long et glisser (Kanban,
arborescence, blocs) ; cellules modifiables ; menu natif du texte
perdu ; bulle iOS de sélection.

✅ Livré le 27 septembre 2026 : menu d'entrée partagé (Ouvrir,
Dupliquer, Supprimer) sur le titre des lignes de tableau, les cartes
téléphone, galerie et Kanban, les événements du calendrier, les barres
de frise et l'agenda mobile ; menus sur les favoris et récents, la
corbeille, les widgets (le bouton « … » disparaît), appareils et clés
d'accès, calendriers externes, en-têtes de colonne du tableau et du
Kanban ; éditeur : menu du bloc et des lignes de tableau par appui long
sur la poignée, menu des signets et des commentaires, actions des
suggestions et des commentaires visibles au toucher ; en-tête de base
commun où seuls les onglets défilent, bandeaux mobiles sans barre de
défilement, fil d'Ariane tronqué, « + » et « Calculer » visibles au
toucher. 870 tests verts ; vérifié au navigateur sur ordinateur et en
largeur téléphone.

✅ Livré le 27 septembre 2026 (lot B du polissage, en branche) :
supprimer une propriété depuis le menu de l'en-tête de colonne ou
depuis l'éditeur de propriété, après une confirmation qui dit que les
valeurs sont perdues. La colonne quitte la base, ses valeurs quittent
toutes les entrées (y compris à la corbeille) et leur historique, et
les vues comme les vues liées oublient les filtres, tris, regroupement
et masquages qui la nommaient ; le titre ne se supprime pas. Une
formule ou un cumul qui lisait la colonne affiche une erreur dans sa
cellule. Masquer une colonne Kanban depuis son en-tête : la vue s'en
souvient, et l'entrée « N colonnes masquées » de la barre d'outils les
réaffiche une à une ou toutes. Vérifié par les tests (serveur et
interface), pas au navigateur.

✅ Livré le 28 septembre 2026 : fusionné dans main. Vérifié au
navigateur sur ordinateur : « Supprimer la propriété » depuis le clic
droit sur l'en-tête, confirmation en français, la colonne disparaît et
les entrées restent affichées ; une colonne Kanban masquée le reste
après rechargement (« 1 colonne masquée »), puis se réaffiche depuis la
barre d'outils. 🔴 NON MESURÉ : largeur téléphone et appui long.

**Reste** — Appui long sur un vrai téléphone iOS et Android, sur chaque
surface (tap parasite après l'appui sur l'agenda, glisser sous le menu
sur calendrier et frise, bulle iOS). Vérifier au navigateur la
suppression d'une propriété et le masquage d'une colonne Kanban
(ordinateur et téléphone). Les widgets de tableau de bord et les étapes
de boutons d'action qui nomment une colonne supprimée ne sont pas
nettoyés. Pas de menu dans la vue « + N de plus » du calendrier, le calendrier global et
le widget calendrier. Poignée de bloc à moitié hors de l'écran sur
téléphone. Décisions : les widgets n'ont plus d'indice visible pour
Configurer et Retirer ; Entrée sur un jour du calendrier qui a déjà des
entrées en crée une nouvelle.
