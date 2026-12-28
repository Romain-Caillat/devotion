# `access/account-menu` · doing

✅ Livré le 27 septembre 2026 : en bas de la barre latérale et du
tiroir sur téléphone, le nom (ou l'e-mail) ouvre le menu du compte ;
Réglages y a rejoint les autres gestes. Se déconnecter recharge la
page sur l'écran de connexion, dans tous les onglets du navigateur :
rien du compte précédent ne reste en mémoire. Changer de compte
demande aussitôt une clé d'accès de l'appareil. Des modifications pas
encore reçues par le serveur sont annoncées avant de partir ; elles
restent sur l'appareil pour la prochaine connexion de ce compte.
Favoris et pages récentes sont désormais propres à chaque compte.
Fusionné dans main le 27 septembre 2026. Vérifié au navigateur, à
largeur d'ordinateur : le menu du bas montre l'e-mail (le compte de
test n'a pas de nom), Réglages ouvre les réglages, Se déconnecter
ramène à l'écran de connexion et une nouvelle connexion repart
normalement ; Changer de compte arrive sur la connexion et lance tout
seul la demande de clé d'accès (elle ne peut pas aboutir en
automatisation), sans casser la page. Dans les réglages, Apparence :
Sombre, Clair puis Comme le système changent bien le thème, et Comme
le système suit le réglage de l'ordinateur.
**Reste** : aller au bout d'un changement de compte avec une vraie clé
d'accès, en particulier dans Safari, qui peut refuser la demande lancée
sans clic (le bouton reste alors là, sans message d'erreur) ; vérifier
à deux comptes que favoris, pages récentes et modifications en attente
ne passent pas de l'un à l'autre (couvert par les tests seulement).

**Pourquoi** — La déconnexion existe côté serveur mais aucun bouton ne
la déclenche, et rien ne permet de changer de compte.

**Périmètre** — En bas de la barre latérale, le nom de la personne
ouvre un menu : e-mail, Réglages, Changer de compte, Se déconnecter.
Se déconnecter ferme la session de cet appareil et revient à la
connexion. Changer de compte déconnecte puis ouvre directement le
choix des clés d'accès de l'appareil. Un seul compte connecté à la fois
par appareil (plusieurs comptes ouverts ensemble : plus tard).

**Fini quand** — On se déconnecte et on passe à un autre compte en deux
gestes, sans retaper d'e-mail.
