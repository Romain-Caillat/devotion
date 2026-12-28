# `capture/sync-mailboxes` · doing

**✅ Livré le 2026-10-01** — Réglages › Mails : brancher une boîte
(adresse, serveur deviné pour Gmail, iCloud, Fastmail et OVH, sinon
saisi), tester la connexion, synchroniser, retirer ; chaque boîte montre
son nombre de mails, l'heure de la dernière copie et, en cas d'échec, une
raison lisible qui ne contient jamais le mot de passe. Un écran Mails :
réception et envoyés, par boîte ou toutes ensemble, chaque mail ouvert en
texte seul — ni mise en page HTML ni image distante qui pisterait
l'ouverture — pièces jointes réduites au nom, à la taille et au type.
Lecture seule stricte : rien n'est envoyé, supprimé, déplacé ni marqué lu
dans la vraie boîte. Première copie des douze derniers mois (réception et
envoyés), puis les nouveaux messages toutes les quelques minutes et à la
demande ; une copie coupée reprend là où elle s'est arrêtée, et tant
qu'elle n'a pas fini l'écran continue de suivre. Chaque boîte n'est
lisible que de la personne qui l'a branchée : ni le reste du foyer — le
journal ne montre plus l'adresse des boîtes des autres — ni les appareils
restreints, ni les liens invités. Le mot de passe d'application est scellé
sur le serveur et ne se réaffiche jamais ; un serveur à adresse privée est
refusé sauf réglage explicite. Robustesse : un serveur hostile ne peut
plus faire tomber Devotion (une réponse trop imbriquée ou trop grosse est
refusée), un seul mail illisible est sauté au lieu de figer toute la
boîte, un gros mail affiche le vrai nom et la vraie taille de ses pièces
jointes et signale quand sa fin a été coupée, et un mail à date d'envoi
aberrante se range à sa date d'arrivée.

**Essai réel, 2 oct. 2026** — Le propriétaire a branché sa boîte en
production. Deux défauts remontés, corrigés le jour même : la page Mails
défilait tout entière (les mentions « pièce jointe » pour lecteur d'écran
allongeaient la page : 4 516 px pour un écran de 768, ramenés à la hauteur
de l'écran, ordinateur et téléphone, MESURÉ au navigateur) ; le texte des
newsletters s'ouvrait sur leur code de mise en page, traînait des
caractères invisibles et de grands trous (corrigé, tests sur des
newsletters et un mail Outlook types, et fausse boîte rendue aussi piégeuse
qu'une vraie). Les mails déjà copiés sont recopiés une fois d'eux-mêmes à
la mise en production et réécrits sur place, sans doublon (MESURÉ contre la
fausse boîte). 🔴 NON MESURÉ sur les vrais mails du propriétaire.

**Reste** — Vérifier sur la vraie boîte, après la recopie, qu'aucun mail
ne reste mal présenté ; la première copie d'une
grosse boîte arrive encore des plus anciens aux plus récents, et l'écran
Mails ne recharge pas sa liste de lui-même juste après l'ajout — les deux
restent à trancher.

Vérifié le 1er oct. 2026 : le serveur de production joint Gmail, iCloud,
Fastmail et OVH sur le port 993 (MESURÉ) ; les écrans, au navigateur
contre la fausse boîte, sur ordinateur et en largeur téléphone (ajout,
mauvais mot de passe, copie, liste, lecture en texte seul sans image
distante, pièces jointes, envoyés, retrait). Un mail HTML collait un
titre au paragraphe suivant : corrigé.

**Pourquoi** — Les mails portent une bonne part de la vie
administrative (factures, rendez-vous, échanges). Les avoir dans
Devotion, tenus à jour sans geste, prépare le jour où l'assistant
pourra les lire, les relier aux fiches et y répondre. Complète
`capture/import-from-email` (une adresse de transfert, message par
message) sans le remplacer.

**Périmètre**
- **Réglages › Mails**, pour chaque personne : ajouter une boîte
  (adresse, serveur deviné pour Gmail, iCloud, Fastmail et OVH, sinon
  saisi), tester la connexion, retirer la boîte.
- Connexion par **IMAP avec un mot de passe d'application**. Le mot de
  passe est gardé chiffré sur le serveur, comme les clés des
  fournisseurs d'IA, et ne se réaffiche jamais.
- **Lecture seule** : rien n'est envoyé, supprimé, déplacé ni marqué lu
  dans la vraie boîte.
- Première copie : boîte de réception et messages envoyés des 12
  derniers mois. Ensuite, seuls les nouveaux messages, toutes les
  quelques minutes, et « Synchroniser » à la demande.
- Chaque boîte n'est visible que de la personne qui l'a branchée : ni
  le reste du foyer, ni les appareils restreints, ni les liens invités.
- État par boîte : nombre de mails, heure de la dernière copie, erreur
  lisible (« mot de passe refusé », « serveur injoignable ») qui ne
  contient jamais le mot de passe.
- Un serveur mail à une adresse privée est refusé, sauf réglage
  explicite, comme pour les agendas externes.
- Un écran **Mails** dans la barre latérale : la liste des mails
  récents (réception et envoyés, par boîte), et un mail qui s'ouvre en
  texte seul : pas de mise en page HTML ni d'images distantes, qui
  servent à pister l'ouverture. Des pièces jointes, seuls le nom et la
  taille sont gardés.

**Fini quand**
- Contre une fausse boîte de test : ajout, première copie, arrivée d'un
  nouveau message à la copie suivante, sans doublon ; un mauvais mot de
  passe donne une erreur lisible sans le mot de passe ; le retrait
  efface la boîte et ses mails.
- Une autre personne du foyer ne voit ni la boîte ni ses mails.
- Essai réel : le propriétaire branche sa boîte en tapant lui-même son
  mot de passe d'application, et ses mails récents apparaissent.

**Hors périmètre** — Envoyer, répondre, supprimer ou déplacer ;
l'accès de l'assistant aux mails (ticket suivant) ; faire passer les
pièces jointes par la lecture de documents ; les mails dans la
recherche globale ; les boîtes Free (le propriétaire ne les branche
pas) ; les boîtes Microsoft
(Outlook.com, Microsoft 365), qui demandent la connexion Microsoft et
non un mot de passe d'application (🔴 NON MESURÉ).

**Risques**
- ⚠️ Les mails sont des données ordinaires : lisibles par le serveur,
  protégés par NetBird et les passkeys. Depuis le 1er oct. 2026, le
  disque du serveur est chiffré (`platform/encrypt-server-disk`,
  chiffrer le disque du serveur) : une machine emportée éteinte ne se
  lit pas ; allumée, le volume est ouvert. Quand l'assistant
  lira les mails avec un modèle distant, des extraits partiront chez ce
  fournisseur.
- 🔴 NON MESURÉ : que le serveur de production joigne les serveurs
  mail (port 993 sortant).

**Décisions**
- 1er oct. 2026 — Les mails sont rangés à part, comme les agendas
  externes, et non comme une base ordinaire : une base se partage, une
  boîte mail jamais. L'assistant aura un accès dédié.
- 1er oct. 2026 — Mails lus en texte seul, pièces jointes réduites à
  leur nom et leur taille, écran Mails dans la barre latérale ; Free
  n'est pas branché. *Remplacé le 2 oct. 2026 par
  `capture/read-mails-as-sent` : le mail s'affiche avec sa mise en page,
  le texte seul reste à un clic.*

**Origine** — Demande du propriétaire, 1er octobre 2026.
