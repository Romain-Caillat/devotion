# `plugins/connect-services` · doing (written and tested, real trial left)

**Why**: set up, watch and drive the desk knob from a dashboard, without
code about it in Devotion, and let the next service do the same.

**Scope**: covers the first version of `declare-capabilities`,
`validate-permissions` and `register-widget-types`. Settings → Plugins
(add, approve, remove), a `plugin` widget, live panels, declared actions,
journal. Administrators only, in person. A `dial` part, handled like the
real knob: ring, swipes and tap, with a finger, a mouse or the keyboard.

**Left out**: any access to Devotion's data; rights per person (Voir /
Contrôler / Gérer through the permission graph, a ticket of its own);
new block types.

**Verification**: `plugins_test.rs`, `plugins.test.ts`,
`PluginWidgetBody.test.tsx`, `PluginDial.test.tsx`; then the real knob.

**Risks**: a plugin only has the parts Devotion knows how to draw.
