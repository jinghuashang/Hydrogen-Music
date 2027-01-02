import test from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import https from 'node:https'
import { Readable } from 'node:stream'
import checker from '../src/electron/updateChecker.js'

const repo = checker.GITHUB_RELEASES_PAGE
const version = '0.3.0-preview.1'
const tag = `rust-v${version}`
const windows = `hydrogen-music-rust-${version}-windows-x64.exe`
const preview = {
  currentVersion: '0.2.12', channel: 'preview', platform: 'win32', arch: 'x64',
  source: 'github', hosts: ['updates.example.org'], cdk: '',
}
const mirrorUrl = 'https://updates.example.org/update.exe'

function official(version, channel) {
  return {
    [`/api/resources/hydrogen-music/latest?channel=${channel}`]: JSON.stringify({
      code: 0, data: { version_name: version, channel, url: mirrorUrl, sha256: 'cd'.repeat(32) },
    }),
  }
}

function asset(tagName, name) {
  return { name, browser_download_url: `${repo}/download/${tagName}/${name}`, digest: `sha256:${'ab'.repeat(32)}`, size: 1024 }
}

function electron(v) {
  return { tag_name: `v${v}`, assets: [asset(`v${v}`, `Hydrogen.Music.Setup.${v}.exe`)] }
}

const rust = {
  tag_name: tag, prerelease: true,
  assets: [windows, ...['x64', 'arm64'].map(arch => `hydrogen-music-rust-${version}-macos-${arch}.zip`)]
    .map(name => asset(tag, name)),
}

const next = '0.3.0-preview.2'
const nextTag = `rust-v${next}`
const packages = [
  ['win32', 'x64', `Hydrogen.Music.${next}.exe`],
  ['darwin', 'arm64', `Hydrogen.Music-${next}-arm64-mac.zip`],
  ['darwin', 'x64', `Hydrogen.Music-${next}-x64-mac.zip`],
  ['linux', 'x64', `Hydrogen.Music-${next}-linux-x64.AppImage`],
]
const nextRust = {
  tag_name: nextTag, prerelease: true,
  assets: [
    `Hydrogen.Music.Setup.${next}.exe`, `Hydrogen.Music-${next}-win.zip`,
    `Hydrogen.Music-${next}-arm64.dmg`, `Hydrogen.Music-${next}-x64.dmg`,
    `Hydrogen.Music-${next}-linux-x64.deb`, `Hydrogen.Music-${next}-linux-x64.rpm`,
    'SHA256SUMS.txt', ...packages.map(([, , name]) => name),
  ].map(name => asset(nextTag, name)),
}

// 仅替换传输层，按检查器实际访问的路径提供独立的发布清单。
function feed(t, releases, extra = {}) {
  const paths = { '/repos/jinghuashang/Hydrogen-Music/releases?per_page=30': releases && JSON.stringify(releases), ...extra }
  t.mock.method(https, 'request', ({ hostname, path, method }, callback) => {
    if (hostname === 'updates.example.org') {
      const url = new URL(path, mirrorUrl)
      path = `${url.pathname}?channel=${url.searchParams.get('channel')}`
    }
    const req = new EventEmitter()
    req.setTimeout = () => req
    req.end = () => {
      const value = paths[path]
      const res = Readable.from(method === 'HEAD' ? [] : [value ?? ''])
      res.statusCode = value == null ? 403 : value.location ? 302 : 200
      res.headers = value?.location ? value : method === 'HEAD' ? { 'content-length': String(value) } : {}
      callback(res)
    }
    return req
  })
}

function atomFeed(t, releaseTag, checksums, heads) {
  const base = '/jinghuashang/Hydrogen-Music/releases'
  const dir = `${base}/download/${releaseTag}`
  feed(t, null, {
    [`${base}.atom`]: `<feed><entry><link rel="alternate" href="${repo}/tag/${releaseTag}"/></entry></feed>`,
    [`${dir}/SHA256SUMS.txt`]: checksums,
    ...Object.fromEntries(Object.entries(heads).map(([name, size]) => [`${dir}/${name}`, size])),
  })
}

function assertReleasePage(result, releaseTag) {
  assert.equal(result.hasUpdate, true)
  assert.equal(result.pending.action, 'page')
  assert.equal(result.pending.isRust, true)
  assert.equal(result.pending.openUrl, `${repo}/tag/${releaseTag}`)
  assert.equal(result.pending.remoteUrl, undefined)
  assert.equal(result.pending.digest, undefined)
}

test('preview discovers the Windows Rust package even when the official preview is stale', async t => {
  feed(t, [electron('0.2.12'), rust, { ...rust, tag_name: 'rust-v0.4.0', draft: true }], official('0.2.9-preview.10057', 'beta'))
  for (const source of ['official', 'github', 'githubMirror']) {
    const update = await checker.checkUpdate({ ...preview, source })
    assert.equal(update.versionDisplay, 'v0.3.0 Preview 00001')
    assert.equal(update.pending.action, 'portable')
    assert.equal(update.pending.remoteUrl, `${repo}/download/${tag}/${windows}`)
    assert.equal(update.pending.useMirror, source !== 'github')
  }
})

test('Preview 00002 selects portable files among all ten published packages and upgrades Preview 00001', async t => {
  feed(t, [rust, nextRust], official('v0.3.0 Preview 00002', 'beta'))
  for (const [platform, arch, name] of packages) {
    const result = await checker.checkUpdate({ ...preview, currentVersion: version, platform, arch })
    assert.equal(result.versionDisplay, 'v0.3.0 Preview 00002')
    assert.equal(result.pending.action, 'portable')
    assert.equal(result.pending.remoteUrl, `${repo}/download/${nextTag}/${name}`)
    assert.equal(result.pending.size, 1024)
    assert.equal(result.pending.openUrl, `${repo}/tag/${nextTag}`)
  }
  for (const source of ['official', 'githubMirror']) {
    const result = await checker.checkUpdate({ ...preview, source, platform: 'linux' })
    assert.equal(result.pending.action, 'portable')
    assert.equal(result.pending.remoteUrl, `${repo}/download/${nextTag}/Hydrogen.Music-${next}-linux-x64.AppImage`)
    assert.equal(result.pending.useMirror, true)
  }
  for (const platform of ['win32', 'linux']) {
    assertReleasePage(await checker.checkUpdate({ ...preview, platform, arch: 'arm64' }), nextTag)
  }
  for (const currentVersion of [next, '0.3.0', '0.3.1-preview.1']) {
    assert.equal((await checker.checkUpdate({ ...preview, currentVersion })).hasUpdate, false)
  }
})

test('Rust preview builds are compared numerically even when listed out of order', async t => {
  const newer = 'rust-v0.3.0-preview.10'
  const file = asset(newer, 'Hydrogen.Music.0.3.0-preview.10.exe')
  feed(t, [{ tag_name: newer, prerelease: true, assets: [file] }, nextRust])
  const result = await checker.checkUpdate({ ...preview, currentVersion: next })
  assert.equal(result.versionDisplay, 'v0.3.0 Preview 00010')
  assert.equal(result.pending.remoteUrl, file.browser_download_url)
})

test('a Rust Setup-only release offers its own page, never the installer, a stale package or a same-version Mirror', async t => {
  const setupOnly = { ...nextRust, assets: [nextRust.assets[0]] }
  feed(t, [rust, setupOnly], official('v0.3.0 Preview 00002', 'beta'))
  for (const source of ['github', 'githubMirror', 'official']) {
    assertReleasePage(await checker.checkUpdate({ ...preview, currentVersion: version, source }), nextTag)
  }
})

test('Rust tags use canonical version numbers and a final supersedes all its previews', async t => {
  const finalTag = 'rust-v0.3.0'
  const final = { tag_name: finalTag, assets: [asset(finalTag, 'Hydrogen.Music.0.3.0.exe')] }
  const malformed = ['0.4.0-preview.00001', '0.4.0-preview.0', '0.5.0+build', '0.6.0-android']
    .map(v => ({ tag_name: `rust-v${v}`, assets: [asset(`rust-v${v}`, `Hydrogen.Music.${v}.exe`)] }))
  feed(t, [nextRust, ...malformed, final, electron('0.2.12')])
  const result = await checker.checkUpdate({ ...preview, currentVersion: next })
  assert.equal(result.pending.action, 'portable')
  assert.equal(result.pending.remoteUrl, `${repo}/download/${finalTag}/Hydrogen.Music.0.3.0.exe`)
  assert.equal((await checker.checkUpdate({ ...preview, channel: 'stable' })).hasUpdate, false)
})

test('Electron releases never execute a portable EXE or a Setup from another tag as their installer', async t => {
  const release = electron('0.2.13')
  release.assets = [asset(release.tag_name, 'Hydrogen.Music.0.2.13.exe'), asset(nextTag, 'Hydrogen.Music.Setup.0.2.13.exe')]
  feed(t, [release, electron('0.2.12')])
  const result = await checker.checkUpdate({ ...preview, channel: 'stable', currentVersion: '0.2.11' })
  assert.equal(result.pending.remoteUrl, `${repo}/download/v0.2.12/Hydrogen.Music.Setup.0.2.12.exe`)
})

test('stable ignores Rust, Android and unflagged previews and still receives the Electron installer', async t => {
  feed(t, [rust, electron('0.3.0-preview.5'), { tag_name: 'v0.4.0', assets: [asset('v0.4.0', 'android.apk')] }, electron('0.2.12')])
  const stable = { ...preview, channel: 'stable' }
  assert.equal((await checker.checkUpdate(stable)).hasUpdate, false)
  const older = await checker.checkUpdate({ ...stable, currentVersion: '0.2.11' })
  assert.equal(older.version, '0.2.12')
  assert.equal(older.pending.action, 'install')
})

test('preview upgrades to the same-number final and never offers a downgrade', async t => {
  feed(t, [electron('0.3.0-preview.10'), electron('0.3.0'), electron('0.3.0-preview.2')])
  const result = await checker.checkUpdate({ ...preview, currentVersion: '0.3.0-preview.10' })
  assert.equal(result.version, '0.3.0')
  assert.equal(result.pending.action, 'install')
  for (const currentVersion of ['0.3.0', '0.3.1-preview.1']) {
    assert.equal((await checker.checkUpdate({ ...preview, currentVersion })).hasUpdate, false)
  }
})

test('official installer wins ties and newer stable versions beat older previews', async t => {
  feed(t, [rust, electron('0.3.0')], official('0.3.0', 'beta'))
  const update = await checker.checkUpdate({ ...preview, source: 'official' })
  assert.equal(update.sourceUsed, 'official')
  assert.equal(update.pending.remoteUrl, mirrorUrl)
  assert.equal(update.pending.action, 'install')
})

test('a matching Mirror version cannot convert the Rust portable binary into an installer', async t => {
  feed(t, [rust], official('v0.3.0 Preview 00001', 'beta'))
  const result = await checker.checkUpdate({ ...preview, channel: '', currentVersion: '0.2.9-preview.10057', source: 'official' })
  assert.equal(result.pending.action, 'portable')
  assert.equal(result.pending.digest, rust.assets[0].digest)
})

test('macOS still matches Preview 00001 ZIPs by architecture and legacy Linux has no package', async t => {
  feed(t, [rust])
  for (const arch of ['arm64', 'x64']) {
    const result = await checker.checkUpdate({ ...preview, platform: 'darwin', arch })
    assert.equal(result.pending.action, 'portable')
    assert.equal(result.pending.remoteUrl, `${repo}/download/${tag}/hydrogen-music-rust-${version}-macos-${arch}.zip`)
  }
  assertReleasePage(await checker.checkUpdate({ ...preview, platform: 'linux' }), tag)
})

for (const [reason, fields] of [
  ['external URL', { browser_download_url: `https://example.org/${windows}` }],
  ['wrong version', asset(tag, windows.replace(version, next))],
  ['missing digest', { digest: null }],
  ['non-SHA256 digest', { digest: `sha512:${'ab'.repeat(32)}` }],
  ['missing length', { size: undefined }],
  ['zero length', { size: 0 }],
  ['fractional length', { size: 12.5 }],
  ['over 300 MiB', { size: 300 * 1024 * 1024 + 1 }],
]) {
  test(`Rust API asset with ${reason} can only open the release page`, async t => {
    feed(t, [{ ...rust, assets: [{ ...rust.assets[0], ...fields }] }])
    assertReleasePage(await checker.checkUpdate(preview), tag)
  })
}

test('the maximum supported Rust file size and mixed-case SHA-256 are accepted', async t => {
  const file = { ...rust.assets[0], size: 300 * 1024 * 1024, digest: `sha256:${'aB'.repeat(32)}` }
  feed(t, [{ ...rust, assets: [file] }])
  const { pending } = await checker.checkUpdate(preview)
  assert.equal(pending.size, file.size)
  assert.equal(pending.digest, file.digest.toLowerCase())
})

for (const [releaseTag, file] of [[tag, windows], ['rust-v0.3.0', 'Hydrogen.Music.0.3.0.exe']]) {
  test(`Atom selects the exact portable checksum for ${releaseTag} when the API is rate limited`, async t => {
    const hash = 'dc'.repeat(32)
    atomFeed(t, releaseTag, `${'12'.repeat(32)}  ${file}.zip\n${hash}  ${file}\n`, { [file]: 1024 })
    const result = await checker.checkUpdate(preview)
    assert.equal(result.pending.action, 'portable')
    assert.equal(result.pending.remoteUrl, `${repo}/download/${releaseTag}/${file}`)
    assert.equal(result.pending.digest, `sha256:${hash}`)
  })
}

test('Atom uses SHA256SUMS and HEAD from the matching Preview 00002 package for each platform', async t => {
  const files = nextRust.assets.filter(a => a.name !== 'SHA256SUMS.txt')
  const hash = name => createHash('sha256').update(name).digest('hex')
  const checksums = files.map(({ name }) => `${hash(name)}  ${name}`).join('\r\n')
  const heads = Object.fromEntries(files.map(({ name }, index) => [name, index + 1]))
  atomFeed(t, nextTag, checksums, heads)
  for (const [platform, arch, name] of packages) {
    const { pending } = await checker.checkUpdate({ ...preview, platform, arch })
    assert.equal(pending.action, 'portable')
    assert.equal(pending.remoteUrl, `${repo}/download/${nextTag}/${name}`)
    assert.equal(pending.digest, `sha256:${hash(name)}`)
    assert.equal(pending.size, heads[name])
  }
})

test('Atom never downloads an unchecked file or trusts an invalid HEAD length', async t => {
  const file = `Hydrogen.Music.${next}.exe`
  atomFeed(t, nextTag, `${'ab'.repeat(32)}  ${file}\n`, { [file]: 0 })
  assertReleasePage(await checker.checkUpdate(preview), nextTag)
  assertReleasePage(await checker.checkUpdate({ ...preview, platform: 'darwin' }), nextTag)
})

test('Atom rejects a redirected Rust archive outside GitHub even when the target supplies a size', async t => {
  const file = `Hydrogen.Music.${next}.exe`
  atomFeed(t, nextTag, `${'ab'.repeat(32)}  ${file}\n`, {
    [file]: { location: `${repo.replace('github.com', 'example.org')}/download/${nextTag}/other.exe` },
    'other.exe': 1024,
  })
  assertReleasePage(await checker.checkUpdate(preview), nextTag)
})

test('stable Atom fallback still uses the Electron installer checksum, not a Rust package', async t => {
  const base = '/jinghuashang/Hydrogen-Music/releases'
  const dir = `${base}/download/v0.2.12`
  const file = 'Hydrogen.Music.Setup.0.2.12.exe'
  const hash = Buffer.alloc(64, 0xab).toString('base64')
  feed(t, null, {
    [`${base}.atom`]: [nextTag, 'v0.2.12'].map(tag => `<entry><link href="${repo}/tag/${tag}"/></entry>`).join(''),
    [`${dir}/latest.yml`]: `version: 0.2.12\nsha512: ${hash}\n`,
    [`${dir}/${file}`]: 2048,
  })
  const { pending } = await checker.checkUpdate({ ...preview, currentVersion: '0.2.11', channel: 'stable' })
  assert.equal(pending.action, 'install')
  assert.equal(pending.remoteUrl, `${repo}/download/v0.2.12/${file}`)
  assert.equal(pending.digest, `sha512:${hash}`)
})

test('disk verification rejects both an incorrect file length and an equal-length digest mismatch', async () => {
  const path = new URL('../img/icon.png', import.meta.url)
  const data = await readFile(path)
  const digest = `sha256:${createHash('sha256').update(data).digest('hex')}`
  assert.equal(await checker.verifyFileDigest(path, digest, data.length), true)
  assert.equal(await checker.verifyFileDigest(path, digest, data.length + 1), false)
  assert.equal(await checker.verifyFileDigest(path, `sha256:${'00'.repeat(32)}`, data.length), false)
})
