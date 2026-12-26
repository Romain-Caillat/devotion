# `capture/read-mails-as-sent` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Un mail s'ouvre avec sa mise en page dans un
cadre où rien ne s'exécute ; « Texte seul » reste à un clic. Les images
intégrées (logo, signature) s'affichent d'office et ne comptent plus
comme pièces jointes ; les images distantes attendent « Afficher les
images » ou « Toujours pour cet expéditeur », et passent par le serveur.
Une pièce jointe PDF ou image s'ouvre, toute autre se télécharge, lue
dans la boîte au clic. Sur téléphone, un mail plus large que l'écran est
réduit pour tenir. Les mails déjà copiés sont recopiés une fois d'eux-mêmes.
Vérifié au navigateur contre la fausse boîte, ordinateur et téléphone
(MESURÉ) : aucune requête vers les images distantes avant le clic, puis
les images s'affichent ; logo Outlook visible et absent des pièces
jointes ; PDF servi en pièce jointe ; mail hostile (script, `onerror`,
lien `javascript:`, formulaire, redirection, cadre, SVG) affiché sans
rien exécuter ; la page ne défile pas en entier. Test de bout en bout
`scripts/mail-e2e.sh` et 16 tests d'intégration au vert.

**Reste** — Essai sur les vrais mails du propriétaire après la recopie
(🔴 NON MESURÉ) ; l'application de bureau (cadre, ouverture d'un PDF) n'a
été essayée qu'au navigateur ; les images distantes sont redemandées à
chaque lecture (pas de cache).

**Pourquoi** — Après le premier essai réel, le propriétaire n'est pas
convaincu : réduit au texte, un mail perd sa mise en page, ses images et
ses pièces jointes. L'écran Mails sert à retrouver un mail, pas à le
lire. Lire un mail tel qu'il a été envoyé, sans perdre la prudence du
texte seul (pas de pistage, pas de code qui s'exécute).

**Périmètre**
- Un mail s'ouvre **avec sa mise en page** (couleurs, colonnes, polices)
  dans un cadre étanche : aucun script ne s'y exécute, aucun formulaire,
  un lien s'ouvre dans un nouvel onglet. **Texte seul** reste à un clic.
- Le serveur garde, à la copie, la mise en page **nettoyée** de tout
  script, gestionnaire d'événement, formulaire, cadre et objet ; seuls
  les liens web, `mailto:` et les images intégrées au mail restent.
- **Images intégrées** au mail (logos, signatures) : visibles d'office,
  lues dans la boîte au moment de l'ouverture, en une seule connexion.
  Une image intégrée n'est pas une pièce jointe : ni trombone dans la
  liste, ni ligne dans les pièces jointes.
- **Images distantes** : bloquées par défaut ; un bandeau propose
  « Afficher » et « Toujours pour cet expéditeur ». Elles passent par le
  serveur Devotion : l'expéditeur ne voit ni l'appareil ni son adresse.
  Le serveur ne va chercher que les images citées dans ce mail.
- **Pièces jointes** : « Ouvrir » (aperçu des PDF et des images) et
  « Télécharger », lues dans la boîte au moment du clic. Tout autre type
  se télécharge, rien ne s'ouvre dans l'application.
- Ordinateur et téléphone : sur un écran étroit, un mail plus large que
  l'écran est réduit pour tenir en largeur.
- Les mails déjà copiés sont recopiés une fois d'eux-mêmes pour gagner
  leur mise en page.
- Toujours en lecture seule : rien n'est envoyé, supprimé, déplacé ni
  marqué lu dans la vraie boîte.

**Fini quand**
- Contre la fausse boîte, au navigateur, ordinateur et téléphone : une
  newsletter s'ouvre avec sa mise en page et **aucune** requête vers un
  serveur distant tant que « Afficher » n'est pas cliqué ; après,
  ses images s'affichent ; « Toujours pour cet expéditeur » vaut pour
  les mails suivants de la même adresse.
- Une signature Outlook montre son logo, qui n'apparaît pas en pièce
  jointe ; un PDF joint s'ouvre et se télécharge.
- Un mail hostile (script, `onerror`, lien `javascript:`, formulaire,
  redirection automatique, SVG avec script) s'affiche sans rien exécuter.
- La page ne défile toujours pas en entier.

**Hors périmètre** — Les images de fond (CSS) ; ranger une pièce jointe
dans Devotion ; l'application de bureau (🔴 NON MESURÉ, essayée au
navigateur seulement).

**Risques**
- ⚠️ La mise en page d'un mail est la porte d'entrée du hameçonnage :
  nettoyage côté serveur, cadre sans script, rien de distant sans
  accord. Le cadre partage l'origine de l'application pour mesurer sa
  hauteur : sa sûreté repose entièrement sur l'interdiction des scripts.
- ⚠️ Cliquer « Afficher » apprend à l'expéditeur que le mail a été
  ouvert, et quand, mais ni l'appareil ni l'adresse de la personne.
- ⚠️ Ouvrir une pièce jointe ou une image intégrée demande que la boîte
  réponde à ce moment-là : pas d'ouverture hors ligne.
- 🔴 NON MESURÉ : la place disque en plus (la mise en page pèse bien plus
  lourd que le texte).

**Décisions**
- 2 oct. 2026 — Le texte seul n'est plus la seule lecture : la mise en
  page s'affiche, nettoyée, dans un cadre sans script ; images distantes
  sur accord, par le serveur.

**Origine** — Demande du propriétaire, 2 octobre 2026.
