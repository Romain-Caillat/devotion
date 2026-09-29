import { readFileSync } from 'node:fs'
import path from 'node:path'
import { describe, expect, it } from 'vitest'
import { appVersion, currentCommit } from './buildInfo'

const FRONT = path.resolve(__dirname, '..')
const REPO = path.resolve(FRONT, '..')

describe('currentCommit', () => {
  it('takes DEVOTION_COMMIT first (the Docker build has no .git)', () => {
    const sha = 'CEDEE60aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
    expect(currentCommit('/nonexistent', { DEVOTION_COMMIT: ` ${sha}\n` })).toBe(sha.toLowerCase())
  })

  it('refuses anything that is not a commit hash', () => {
    expect(currentCommit(FRONT, { DEVOTION_COMMIT: '"><script>' })).toBeUndefined()
  })

  it('falls back to the checkout, and to nothing outside one', () => {
    const fromGit = currentCommit(FRONT, { DEVOTION_COMMIT: '' })
    if (fromGit !== undefined) expect(fromGit).toMatch(/^[0-9a-f]{40}$/)
    expect(currentCommit('/', {})).toBeUndefined()
  })
})

describe('appVersion', () => {
  // Reports carry the front's version next to the server's
  // (`serverVersion`, from back/Cargo.toml): they must not drift apart.
  it('is the version of the server and of the desktop app', () => {
    const cargo = readFileSync(path.join(REPO, 'back/Cargo.toml'), 'utf8')
    const server = /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1]
    const tauri = JSON.parse(readFileSync(path.join(REPO, 'src-tauri/tauri.conf.json'), 'utf8')).version
    expect(appVersion(FRONT)).toBe(server)
    expect(appVersion(FRONT)).toBe(tauri)
  })
})
