import { afterEach, describe, expect, it } from 'vitest'
import { act, render, screen } from '@testing-library/react'
import { VaultVersionMarker } from './VaultVersionMarker'
import { markServedFresh, markServedFromVault, resetReadCacheForTests } from '@/lib/offline/readCache'

afterEach(() => resetReadCacheForTests())

describe('VaultVersionMarker', () => {
  it('says "version of …" only while the content on screen came from this device', () => {
    render(<VaultVersionMarker blockId="p1" />)
    expect(screen.queryByTestId('vault-version')).toBeNull()
    act(() => markServedFromVault(['p1'], new Date('2026-09-20T08:30:00Z').getTime()))
    expect(screen.getByTestId('vault-version')).toHaveTextContent(/Version of .*2026/)
    act(() => markServedFresh(['p1']))
    expect(screen.queryByTestId('vault-version')).toBeNull()
  })
})
