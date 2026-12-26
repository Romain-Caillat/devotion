# Plugins

A plugin is a service of its own, that Devotion calls. It brings panels to dashboards and the
actions their controls run. The first one is `knob-hub`, which drives a desk knob.

- **Devotion calls the plugin, never the reverse.** A plugin gets no address, token or data of
  Devotion. It learns that someone opened its panel, and which action they ran.
- **No code of a plugin runs in Devotion**, on the server or in a browser. It sends data;
  Devotion draws it with its own components.
- **Administrators only**, in person, on a trusted device (`Access::admin_in_person`). Sharing a
  dashboard does not share a plugin; walls, guest links and agents are refused.
- **Nothing before approval.** The administrator sees the panels and actions a plugin declares.
  If it later declares anything else, it is closed until approved again.

Server: `services/plugin_service.rs`, `api/rest/plugins.rs`. Screen: `lib/plugins.ts`,
`features/plugins/`.

## Adding one

*Settings → Plugins → Add*: its address (`https`; plain `http` only for `127.0.0.1`), its token,
and its certificate if it is not signed by a known authority. With a certificate, that one alone
is accepted. The token is sealed like a model provider's key (`docs/security-model.md`).

## Protocol, version 1

Every request carries `Authorization: Bearer <token>`. Redirects are not followed.

A **text** is a string, or `{"en": "Knob", "fr": "Molette"}` (`en` is required).
An **id** is 1 to 40 characters among `a-z`, `0-9` and `-`.

### `GET /manifest`

```json
{
  "protocol": 1,
  "id": "knob",
  "name": { "en": "Knob", "fr": "Molette" },
  "description": "…",
  "panels": [{ "id": "remote", "title": "…" }],
  "actions": [{ "id": "input", "label": "Turn, tap and swipe the knob" }]
}
```

1 to 32 panels, up to 32 actions. An action's `label` is what the administrator reads before
approving: say what it lets them do. Other fields are ignored.

### `GET /events`

Server-sent events: the whole state at once, then again at each change.

```
data: {"panels": {"remote": [ …parts… ]}}
```

Send a comment line (`: alive`) at least every 45 seconds. A message is at most 512 KB. Devotion
closes a stream after 10 minutes and opens another.

### `POST /action`

`{"action": "set", "key": "brightness", "value": 40}`. `key` and `value` are those of the control.
Check them: Devotion only checks that the action was declared. Answer `200` when done, or `409`
with `{"error": <text>}`, shown to the person.

## Parts

A panel is a list of parts. One that is unknown or incomplete is left out.

| `type` | Fields |
|--------|--------|
| `status` | `tone` (`good`, `bad`, `neutral`, `off`), `text` |
| `image` | `src` (a `data:` URL in base64: SVG, PNG, JPEG or WebP), `alt` |
| `stats` | `items`: `label`, `value` (string) |
| `log` | `label`, `lines` |
| `section` | `title`, `items` (parts; one level) |
| `buttons` | `action`, `key?`, `items`: `label`, `icon?`, `value` |
| `dial` | `action`, `key?`, `label`, `src`, `alt` (as `image`), `level?` and `step?` (0 to 1): a round screen in a ring that turns |
| `slider` | `action`, `key?`, `label`, `min`, `max`, `value` |
| `toggle` | `action`, `key?`, `label`, `value` (boolean) |
| `text` | `action`, `key?`, `label`, `value` |
| `color` | `action`, `key?`, `label`, `value` (`#rrggbb`) |
| `select` | `action`, `key?`, `label`, `value`, `options`: `value`, `label` |
| `order` | `action`, `key?`, `label`, `items`: `id`, `label`, `on`; sends the whole list of `{id, on}` |

Icons: `rotate-left`, `rotate-right`, `tap`, `left`, `right`, `up`, `down`, `download`.

A `dial` sends `{"kind": "turn", "value": n}` (notches, -20 to 20, clockwise is positive),
`{"kind": "swipe", "value": "left" | "right" | "up" | "down"}` (the way the finger went) or
`{"kind": "tap"}`. One message at a time, in order, about six a second at most; turns add up
meanwhile. Its picture should be a disc that fills the square.
With `level` and `step` (what one notch adds), the ring points at the level over 270 degrees, open
at the bottom, and stops at both ends. Without them it turns freely, a notch every 15 degrees.

A control shows what was chosen at once, then what the plugin sends next. After a refusal it goes
back to the last state received.
