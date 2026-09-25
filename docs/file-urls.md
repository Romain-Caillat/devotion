# Signed file URLs

`access/sign-file-urls`. Uploads are never served at a guessable address.

## Shape

- Content stores the canonical, unsigned `/api/files/{id}` (image, video,
  audio and file nodes, page covers). Export relies on that form.
- Bytes are served only at `/api/files/{id}?exp={unix}&sig={base64url}`,
  where `sig = HMAC-SHA256(DEVOTION_TOKEN_HMAC_KEY,
  "devotion-file-url:v1:{id}:{exp}")`. Valid for 15 minutes.
- `GET /api/blocks/{id}/file-urls` returns `{ urls: {fileId: signedUrl},
  expiresAt }` for every existing upload the block's properties reference
  (any string value holding `/api/files/{uuid}`). The caller must be able
  to read the block (`Access::read`): an unreadable block is a 404, like a
  missing one. A block never signs a file it does not reference.
- The upload response carries `signedUrl` + `signedUrlExpiresAt`, so the
  uploader sees the file before the page holding it is saved.

## Door

`GET /api/files/{id}` is not on the public allowlist. The auth middleware
lets a request through without identity only when its signature verifies;
the handler verifies it again for every caller, signed in or not — a
session alone never opens a file. Missing, expired, tampered or
wrong-file signature: 401.

## Frontend

`lib/fileUrls.ts`: `useSignedFileUrl(url, blockId?)` resolves an upload
address to its signed form at render time (block from
`FileScopeProvider`, set by the page editor), caches per block, refreshes
a minute before expiry, and retries briefly when a block does not
reference the file yet (a collaborator's insert not saved). A signed
address must never be written back into content. A started audio or video keeps its address (a `src` swap restarts it) until it fails to load, then resumes on a fresh one.

## Known limits

- Bare file ids in database `file` cells are not signed: no view renders
  them as links today.
- A signed address stays usable until it expires, even if access is
  revoked meanwhile (at most 15 minutes).
