import { describe, expect, it } from 'vitest'
import { filterAccounts, initials, reorder, type Account } from '../src/model'

const accounts: Account[] = ['First Name', 'First Name', '三'].map((name, i) =>
  ({ name, id: String(i), email: i ? '' : 'user@corp.example', color: i, status: 'closed', visible: false,
    lastOpened: null, avatarSeed: String(i), setup: 'required', usage: null }))

describe('account cards', () => {
  it('uses Unicode initials and handles whitespace', () => {
    expect(initials('   John   Doe ')).toEqual('JD')
    expect(initials('😀')).toEqual('😀')
    expect(initials('')).toEqual('')
  })
  it('filters locally by name and optional email', () => {
    expect(filterAccounts(accounts, ' first ')).toHaveLength(2)
    expect(filterAccounts(accounts, 'CORP')).toEqual([accounts[0]])
    expect(filterAccounts(accounts, '三')).toEqual([accounts[2]])
  })
  it('keeps duplicate display names distinct when reordering', () => {
    expect(reorder(accounts, '0', '2')).toEqual(['1','2','0'])
    expect(reorder(accounts, '2', '1')).toEqual(['0','2','1'])
    expect(reorder(accounts, '2', '2')).toBeNull()
    expect(reorder(accounts, '3', '0')).toBeNull()
  })
})
