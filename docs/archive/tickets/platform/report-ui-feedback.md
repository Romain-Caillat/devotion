# `platform/report-ui-feedback` · doing

**Pourquoi** — Signaler un défaut ou une idée précisément, en montrant
l'élément de l'écran concerné, pour qu'un agent de développement le
retrouve sans description approximative.

**Périmètre** — Une option des Réglages, retenue dans le navigateur,
affiche un bouton « Debug » dans la barre latérale. Au clic : mode
sélection, l'élément survolé est surligné, un clic le choisit. Une
carte s'ouvre avec l'élément choisi (on peut en ajouter d'autres) et
une zone de texte pour la consigne. L'envoi enregistre, hors des
données de l'utilisateur, l'écran, les éléments (balise, chemin,
composant, texte, position, extrait du code HTML), l'appareil et les
dernières erreurs. Hypothèse retenue : rangé par le serveur dans une
table à part (pas dans les pages), et en développement aussi dans un
fichier du projet que Claude lit directement ; lisible en production
par une commande du serveur.

**Fini quand** — Un signalement envoyé depuis l'écran se retrouve dans
le fichier du projet avec l'élément exact et le texte saisi.

**Où on en est** — Construit et testé : Réglages → Développeur → « Mode
debug » (retenu sur l'appareil) ; bouton Debug en bas de la barre
latérale ; sélection sans déclencher l'application, Échap pour
annuler ; carte déplaçable, placée pour ne pas cacher les éléments
choisis, jusqu'à dix éléments ; envoi rangé par le serveur dans une
table à part (migration 036), secrets masqués, 30 envois par
10 minutes et par personne ; lecture par les administrateurs, par
`devotion-server debug-reports --since 24h`, et en développement un
fichier par signalement dans `debug-reports/` (`docs/debug-reports.md`).
Fusionné dans main le 27 septembre 2026 (migration 036 appliquée ;
`DEVOTION_DEBUG_REPORTS_DIR=./debug-reports` ajouté au `.env` local,
`debug-reports/` ignoré par git). Vérifié au navigateur, à largeur
d'ordinateur : l'option allumée, le bouton Debug apparaît juste
au-dessus du menu du compte ; le survol encadre l'élément, le clic le
choisit ; la carte le liste, un second élément s'ajoute, la consigne se
tape, Envoyer range le signalement et un fichier apparaît aussitôt dans
`debug-reports/` avec les deux éléments et la consigne. Signalement
d'essai supprimé ensuite.
**Reste** : la version de l'application jointe au signalement est celle
du lancement du serveur d'interface, pas forcément la dernière ;
l'essai sur téléphone (appui au lieu du survol) n'a pas été refait au
navigateur ; la lecture par la commande du serveur n'a été vérifiée
que par les tests.
