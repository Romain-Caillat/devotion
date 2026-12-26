# platform/work-offline · Finish offline work in the installed app

**State** : in progress

**Implements** : [Local vault](../../platform/offline/local-vault.md), [Catch-up and walls](../../platform/offline/catch-up.md), [Sign-in from the installed app](../../platform/sign-in/installed-app.md)

**Goal** : The installed app signs in, works offline and says plainly what it cannot show.

**Scope** :

- Decide how the Mac app signs in: passkeys do not work there, so no Secret or YubiKey value and no wall either, only approval by a trusted device.
- Say "unavailable" offline for shares, search and widgets, which load forever. Add "forget this device" and "change server".
- Show the "waiting" dot in calendar, timeline and gallery. Pre-fill an entry created offline in a filtered view.
- Shorten the ten seconds a page takes to show its kept copy. Catch up a plain page edited elsewhere.
- Give Android a lasting vault, and expired versions a trash.

**Done when** : Each item above is delivered or explicitly refused by the owner.

**Start** : The web part is delivered. Full list, design and proof: [original ticket](../../archive/tickets/platform/work-offline.md).
